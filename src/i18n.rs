use rocket::http::{Cookie, CookieJar, SameSite};
use rocket::http::uri::Absolute;
use rocket::request::{FromRequest, Outcome};
use rocket::response::Redirect;
use rocket::serde::Serialize;
use rocket::time::Duration;
use rocket::Request;

// Only the public pages are translated, /admin stays German

const COOKIE_NAME: &str = "lang";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang{
    De,
    En,
}

impl Lang{
    pub fn code(self) -> &'static str{
        match self{
            Lang::De => "de",
            Lang::En => "en",
        }
    }

    fn from_code(code: &str) -> Option<Lang>{
        match code.trim().to_ascii_lowercase().as_str(){
            "de" => Some(Lang::De),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn texts(self) -> &'static Texts{
        match self{
            Lang::De => &DE,
            Lang::En => &EN,
        }
    }

    /// The language chosen with the switch in the header, otherwise the preferred one of the browser
    pub fn detect(req: &Request<'_>) -> Lang{
        req.cookies().get(COOKIE_NAME)
            .and_then(|cookie| Lang::from_code(cookie.value()))
            .or_else(|| req.headers().get_one("Accept-Language").and_then(from_accept_language))
            .unwrap_or(Lang::De)
    }
}

/// Picks the first supported language, ignoring quality values: browsers list languages by preference anyway
fn from_accept_language(header: &str) -> Option<Lang>{
    header.split(',')
        .filter_map(|entry| {
            let tag = entry.split(';').next()?;
            Lang::from_code(tag.split('-').next()?)
        })
        .next()
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for Lang{
    type Error = std::convert::Infallible;

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, Self::Error>{
        Outcome::Success(Lang::detect(req))
    }
}

/// Stores the chosen language and goes back to the page the switch was clicked on
#[get("/lang/<code>")]
pub fn switch_lang(code: &str, cookies: &CookieJar<'_>, referer: Referer) -> Redirect{
    if let Some(lang) = Lang::from_code(code){
        cookies.add(Cookie::build((COOKIE_NAME, lang.code()))
            .path("/")
            .same_site(SameSite::Lax)
            .max_age(Duration::days(365)));
    }
    Redirect::to(referer.0.unwrap_or_else(|| "/".to_string()))
}

/// Path of the referring page, only used for redirects so it never leaves the site
pub struct Referer(Option<String>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for Referer{
    type Error = std::convert::Infallible;

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, Self::Error>{
        Outcome::Success(Referer(req.headers().get_one("Referer").and_then(local_path)))
    }
}

fn local_path(referer: &str) -> Option<String>{
    let uri = Absolute::parse(referer).ok()?;
    let path = uri.path().as_str();
    // "//host" would be a protocol relative url to another site
    (path.starts_with('/') && !path.starts_with("//") && !path.contains('\\')).then(|| path.to_string())
}

/// All texts of the public pages, used as `t` in the templates
#[derive(Serialize)]
#[serde(crate = "rocket::serde")]
pub struct Texts{
    pub language: &'static str,
    pub home: &'static str,

    pub gallery_label: &'static str,
    pub loading_images: &'static str,

    pub upload_title: &'static str,
    pub take_photo: &'static str,
    pub from_gallery: &'static str,
    pub choose_image: &'static str,
    pub your_name: &'static str,
    pub optional: &'static str,
    pub name_placeholder: &'static str,
    pub upload: &'static str,
    pub max_size: &'static str,
    pub preview: &'static str,
    pub no_image_selected: &'static str,
    pub drop_hint: &'static str,
    pub upload_ok: &'static str,
    pub upload_invalid: &'static str,
    pub upload_error: &'static str,

    pub not_found: &'static str,
    /// Text around the path that wasn't found
    pub not_found_before: &'static str,
    pub not_found_after: &'static str,
    pub back_home: &'static str,

    pub slideshow_label: &'static str,
    pub qr_label: &'static str,
    pub no_upload_url: &'static str,
    pub description: &'static str,
}

static DE: Texts = Texts{
    language: "Sprache",
    home: "Startseite",

    gallery_label: "Verblendete Bilder",
    loading_images: "Lade Bilder…",

    upload_title: "Foto hochladen",
    take_photo: "Foto aufnehmen",
    from_gallery: "Aus Galerie",
    choose_image: "Bild wählen",
    your_name: "Dein Name",
    optional: "(optional)",
    name_placeholder: "Wird unter dem Bild angezeigt",
    upload: "Hochladen",
    max_size: "Maximal 50 MB pro Bild.",
    preview: "Vorschau",
    no_image_selected: "Noch kein Bild ausgewählt.",
    drop_hint: "Du kannst ein Bild auch hierher ziehen.",
    upload_ok: "Foto erfolgreich hochgeladen!",
    upload_invalid: "Bitte wähle ein gültiges Bild aus.",
    upload_error: "Upload fehlgeschlagen. Ist das Bild evtl. zu groß?",

    not_found: "Nicht gefunden",
    not_found_before: "Unter ",
    not_found_after: " gibt es nichts zu sehen.",
    back_home: "Zur Startseite",

    slideshow_label: "Neueste verblendete Bilder",
    qr_label: "QR-Code zum Hochladen",
    no_upload_url: "Keine Upload-URL eingestellt. Bitte unter /admin festlegen.",
    description: "Lade ein Bild hoch, dein Bild wird dann mit Bildern anderer Menschen verblendet! Erschafft zusammen Kunst."
};

static EN: Texts = Texts{
    language: "Language",
    home: "Home",

    gallery_label: "Blended images",
    loading_images: "Loading images…",

    upload_title: "Upload photo",
    take_photo: "Take photo",
    from_gallery: "From gallery",
    choose_image: "Choose image",
    your_name: "Your name",
    optional: "(optional)",
    name_placeholder: "Shown below the image",
    upload: "Upload",
    max_size: "Up to 50 MB per image.",
    preview: "Preview",
    no_image_selected: "No image selected yet.",
    drop_hint: "You can also drop an image here.",
    upload_ok: "Photo uploaded successfully!",
    upload_invalid: "Please choose a valid image.",
    upload_error: "Upload failed. Is the image too large?",

    not_found: "Not found",
    not_found_before: "There is nothing to see at ",
    not_found_after: ".",
    back_home: "Back to home",

    slideshow_label: "Latest blended images",
    qr_label: "QR code for uploading",
    no_upload_url: "No upload URL set. Please set one under /admin.",

    description: "Upload an image and your image will be blended with images from other Creatures! Make Art Together."
};

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn accept_language_picks_first_supported(){
        assert_eq!(from_accept_language("en-US,en;q=0.9,de;q=0.8"), Some(Lang::En));
        assert_eq!(from_accept_language("fr-FR, de-AT;q=0.7, en;q=0.5"), Some(Lang::De));
        assert_eq!(from_accept_language("fr, es"), None);
        assert_eq!(from_accept_language(""), None);
    }

    #[test]
    fn referer_redirects_stay_local(){
        assert_eq!(local_path("https://example.org/upload?status=ok"), Some("/upload".to_string()));
        assert_eq!(local_path("https://example.org"), None);
        assert_eq!(local_path("/upload"), None);
        assert_eq!(local_path("https://example.org//evil.org"), None);
    }
}
