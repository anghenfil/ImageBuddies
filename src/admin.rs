use rocket::form::{Errors, Form};
use rocket::response::Redirect;
use rocket::serde::Serialize;
use rocket::State;
use rocket_dyn_templates::{Template, context};
use crate::i18n::Lang;
use crate::composer::{is_valid_upload_url, ComposeMode, Settings, Worker, MAX_IMAGES_TO_BLEND, MAX_UPLOAD_URL_LENGTH, MIN_COMPOSE_TASKS,
                      MIN_IMAGES_TO_BLEND};

// No authentication here, /admin is protected by the webserver (HTTP basic auth)

#[derive(FromForm)]
pub struct AdminSettings{
    // rocket's range validator only takes isize bounds
    #[field(validate = range(MIN_IMAGES_TO_BLEND as isize..=MAX_IMAGES_TO_BLEND as isize))]
    images_to_blend: usize,
    compose_mode: ComposeMode,
    #[field(validate = range(MIN_COMPOSE_TASKS as isize..))]
    compose_tasks: usize,
    /// Validated in the handler after trimming, empty means not configured
    upload_url: String,
}

#[derive(Serialize)]
#[serde(crate = "rocket::serde")]
struct ModeOption{
    name: String,
    formula: &'static str,
    selected: bool,
}

#[get("/admin?<status>")]
pub fn admin_page(status: Option<&str>, worker: &State<Worker>) -> Template{
    let (message_kind, message) = match status{
        Some("ok") => ("success", "Einstellungen gespeichert."),
        Some("invalid") => ("error", "Ungültige Einstellungen, nichts geändert."),
        Some("invalid_url") => ("error", "Ungültige Upload-URL, nichts geändert. Sie muss mit http:// oder https:// beginnen."),
        Some("save_failed") => ("error", "Einstellungen übernommen, konnten aber nicht gespeichert werden. Nach einem Neustart gelten wieder die alten Werte."),
        _ => ("", ""),
    };
    let settings = worker.settings();
    let modes: Vec<ModeOption> = ComposeMode::ALL.iter()
        .map(|mode| ModeOption{
            name: mode.name(),
            formula: mode.formula(),
            selected: *mode == settings.compose_mode,
        })
        .collect();

    // Not translated, but the layout needs the texts
    Template::render("admin.html", context!{
        lang: Lang::De.code(),
        t: Lang::De.texts(),
        message_kind,
        message,
        queue_length: worker.queue_length(),
        running_jobs: worker.running_jobs(),
        images_to_blend: settings.images_to_blend,
        min_images_to_blend: MIN_IMAGES_TO_BLEND,
        max_images_to_blend: MAX_IMAGES_TO_BLEND,
        modes,
        compose_tasks: settings.compose_tasks,
        min_compose_tasks: MIN_COMPOSE_TASKS,
        upload_url: settings.upload_url,
        max_upload_url_length: MAX_UPLOAD_URL_LENGTH,
    })
}

#[post("/admin", data = "<form>")]
pub fn update_settings(form: Result<Form<AdminSettings>, Errors<'_>>, worker: &State<Worker>) -> Redirect{
    let form = match form{
        Ok(form) => form,
        Err(errors) => {
            log::warn!("Invalid admin settings form: {}", errors);
            return Redirect::to(uri!(admin_page(Some("invalid"))));
        }
    };

    let upload_url = form.upload_url.trim();
    if !is_valid_upload_url(upload_url){
        log::warn!("Invalid upload url in admin settings form: {:?}", upload_url);
        return Redirect::to(uri!(admin_page(Some("invalid_url"))));
    }

    let saved = worker.update_settings(Settings{
        images_to_blend: form.images_to_blend,
        compose_mode: form.compose_mode,
        compose_tasks: form.compose_tasks,
        upload_url: upload_url.to_string(),
    });
    match saved{
        Ok(()) => Redirect::to(uri!(admin_page(Some("ok")))),
        Err(e) => {
            log::error!("Failed to save settings: {}", e);
            Redirect::to(uri!(admin_page(Some("save_failed"))))
        }
    }
}
