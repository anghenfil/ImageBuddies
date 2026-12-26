#[macro_use]
extern crate rocket;

mod upload;
mod composer;
mod admin;
mod gallery;
mod slideshow;
mod i18n;

use rocket::Request;
use rocket::data::{Limits, ToByteUnit};
use rocket::fairing::AdHoc;
use rocket::fs::FileServer;
use rocket_dyn_templates::{Template, Templating, context};
use i18n::Lang;

const ASSETS_DIR: &str = "assets";

#[get("/")]
fn index(lang: Lang) -> Template {
    Template::render("index.html", context! { lang: lang.code(), t: lang.texts(), lang_switch: true })
}

#[catch(404)]
fn not_found(req: &Request<'_>) -> Template {
    log::warn!("404: {}", req.uri());
    let lang = Lang::detect(req);
    Template::render("404.html", context! {
        lang: lang.code(),
        t: lang.texts(),
        lang_switch: true,
        path: req.uri().path().as_str(),
    })
}

#[launch]
fn rocket() -> _ {
    std::fs::create_dir_all(upload::UPLOAD_DIR).expect("Failed to create upload directory");
    std::fs::create_dir_all(composer::COMPOSED_DIR).expect("Failed to create composed directory");
    std::fs::create_dir_all(composer::THUMBNAIL_DIR).expect("Failed to create thumbnail directory");

    let limits = Limits::default()
        .limit("file", 50.mebibytes())
        .limit("data-form", 51.mebibytes());
    let figment = rocket::Config::figment().merge(("limits", limits));

    rocket::custom(figment)
        .attach(Templating::new())
        // The worker spawns tokio tasks, so it has to be started inside the runtime (not in this sync fn)
        .attach(AdHoc::on_ignite("Compose worker", |rocket| async {
            rocket.manage(composer::Worker::start())
        }))
        .mount("/", routes![index, upload::upload_page, upload::upload, admin::admin_page, admin::update_settings,
                         gallery::gallery_page, slideshow::slideshow_page, i18n::switch_lang])
        .mount("/assets", FileServer::from(ASSETS_DIR))
        .mount("/composed", FileServer::from(composer::COMPOSED_DIR))
        .register("/", catchers![not_found])
}
