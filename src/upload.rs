use std::io::Cursor;
use std::path::{Path, PathBuf};
use image::ImageReader;
use rocket::form::{Errors, Form};
use rocket::fs::TempFile;
use rocket::http::ContentType;
use rocket::response::Redirect;
use rocket_dyn_templates::{Template, context};
use uuid::Uuid;

pub const UPLOAD_DIR: &str = "data/uploads";

#[derive(FromForm)]
pub struct Upload<'r> {
    photo: TempFile<'r>,
}

#[get("/upload?<status>")]
pub fn upload_page(status: Option<&str>) -> Template {
    let (message_kind, message) = match status {
        Some("ok") => ("success", "Foto erfolgreich hochgeladen!"),
        Some("invalid") => ("error", "Bitte wähle ein gültiges Bild aus."),
        Some("error") => ("error", "Upload fehlgeschlagen. Ist das Bild evtl. zu groß?"),
        _ => ("", ""),
    };
    Template::render("upload.html", context! { message_kind, message })
}

#[post("/upload", data = "<form>")]
pub async fn upload(form: Result<Form<Upload<'_>>, Errors<'_>>) -> Redirect {
    let mut form = match form {
        Ok(form) => form,
        Err(errors) => {
            log::warn!("Invalid upload form: {}", errors);
            return Redirect::to(uri!(upload_page(Some("error"))));
        }
    };

    let Some(extension) = form.photo.content_type().and_then(image_extension) else {
        log::warn!("Rejected upload with content type {:?}", form.photo.content_type());
        return Redirect::to(uri!(upload_page(Some("invalid"))));
    };
    if form.photo.len() == 0 {
        return Redirect::to(uri!(upload_page(Some("invalid"))));
    }

    let (width, height) = match get_image_metadata(&form.photo).await {
        Ok(dims) => dims,
        Err(e) => {
            log::warn!("Could not read image dimensions: {}", e);
            return Redirect::to(uri!(upload_page(Some("invalid"))));
        }
    };
    log::debug!("Upload has dimensions {}x{}", width, height);

    let path: PathBuf = Path::new(UPLOAD_DIR).join(format!("{}.{}", Uuid::new_v4(), extension));
    // move_copy_to falls back to copying if the temp dir is on another filesystem
    match form.photo.move_copy_to(&path).await {
        Ok(()) => {
            log::info!("Saved upload to {}", path.display());
            Redirect::to(uri!(upload_page(Some("ok"))))
        }
        Err(e) => {
            log::error!("Failed to save upload to {}: {}", path.display(), e);
            Redirect::to(uri!(upload_page(Some("error"))))
        }
    }
}

/// Reads width and height from the image header without decoding the whole image.
async fn get_image_metadata(file: &TempFile<'_>) -> std::io::Result<(u32, u32)> {
    // small uploads are kept in memory and have no path on disk
    if let TempFile::Buffered { content } = file {
        return ImageReader::new(Cursor::new(*content))
            .with_guessed_format()?
            .into_dimensions()
            .map_err(std::io::Error::other);
    }
    let path = file.path()
        .ok_or_else(|| std::io::Error::other("temp file has no path"))?
        .to_path_buf();
    // ImageReader uses blocking I/O, so keep it off the async executor
    rocket::tokio::task::spawn_blocking(move || {
        ImageReader::open(path)?
            .with_guessed_format()?
            .into_dimensions()
            .map_err(std::io::Error::other)
    })
    .await
    .map_err(std::io::Error::other)?
}

/// Maps allowed image content types to the file extension used on disk.
fn image_extension(content_type: &ContentType) -> Option<&'static str> {
    if !content_type.top().eq("image") {
        return None;
    }
    let sub = content_type.sub().as_str().to_ascii_lowercase();
    match sub.as_str() {
        "jpeg" | "jpg" | "pjpeg" => Some("jpg"),
        "png" => Some("png"),
        "webp" => Some("webp"),
        "gif" => Some("gif"),
        "heic" => Some("heic"),
        "heif" => Some("heif"),
        "avif" => Some("avif"),
        _ => None,
    }
}
