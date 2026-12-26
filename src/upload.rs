use std::io::Cursor;
use std::path::{Path, PathBuf};
use image::ImageReader;
use rocket::form::{Errors, Form};
use rocket::fs::TempFile;
use rocket::http::ContentType;
use rocket::response::Redirect;
use rocket::State;
use rocket_dyn_templates::{Template, context};
use uuid::Uuid;
use crate::composer::{QueuedImage, Worker};
use crate::i18n::Lang;

pub const UPLOAD_DIR: &str = "data/uploads";
/// Longer names are cut off, they are shown below the composed images
pub const MAX_NAME_LENGTH: usize = 40;

#[derive(FromForm)]
pub struct Upload<'r> {
    photo: TempFile<'r>,
    name: Option<String>,
}

#[get("/upload?<status>")]
pub fn upload_page(status: Option<&str>, lang: Lang) -> Template {
    let t = lang.texts();
    let (message_kind, message) = match status {
        Some("ok") => ("success", t.upload_ok),
        Some("invalid") => ("error", t.upload_invalid),
        Some("error") => ("error", t.upload_error),
        _ => ("", ""),
    };
    Template::render("upload.html", context! { lang: lang.code(), t, lang_switch: true, message_kind, message })
}

#[post("/upload", data = "<form>")]
pub async fn upload(form: Result<Form<Upload<'_>>, Errors<'_>>, worker: &State<Worker>) -> Redirect {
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
        log::warn!("Rejected empty upload");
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
        Ok(()) => log::info!("Saved upload to {}", path.display()),
        Err(e) => {
            log::error!("Failed to save upload to {}: {}", path.display(), e);
            return Redirect::to(uri!(upload_page(Some("error"))));
        }
    }

    let queued = QueuedImage::new(path, width as usize, height as usize)
        .with_submitter_name(form.name.as_deref().and_then(clean_name));
    if let Err(e) = worker.queue_image(queued).await {
        log::error!("Failed to hand upload {} to the compose worker: {}", e.0.path().display(), e);
        return Redirect::to(uri!(upload_page(Some("error"))));
    }
    log::debug!("Handed upload to the compose worker");
    Redirect::to(uri!(upload_page(Some("ok"))))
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

/// Trims the name and limits its length, returns None for empty names
fn clean_name(name: &str) -> Option<String>{
    let name: String = name.trim().chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_LENGTH)
        .collect();
    let name = name.trim_end();
    if name.is_empty() { None } else { Some(name.to_string()) }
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

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn clean_name_trims_and_drops_empty(){
        assert_eq!(clean_name("  Ada  "), Some("Ada".to_string()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(""), None);
        assert_eq!(clean_name("A\nda"), Some("Ada".to_string()));
    }

    #[test]
    fn clean_name_limits_length_in_chars(){
        let name = clean_name(&"ä".repeat(100)).unwrap();
        assert_eq!(name.chars().count(), MAX_NAME_LENGTH);
    }
}
