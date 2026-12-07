use std::path::{Path, PathBuf};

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
