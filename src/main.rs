#[macro_use]
extern crate rocket;

mod upload;
mod composer;

use rocket::Request;
use rocket::data::{Limits, ToByteUnit};
use rocket::fs::FileServer;
use rocket_dyn_templates::{Template, Templating, context};

const ASSETS_DIR: &str = "assets";

#[get("/")]
fn index() -> Template {
    Template::render("index.html", context! {})
}

#[catch(404)]
fn not_found(req: &Request<'_>) -> Template {
    log::warn!("404: {}", req.uri());
    Template::render("404.html", context! { path: req.uri().path().as_str() })
}

#[launch]
fn rocket() -> _ {
    std::fs::create_dir_all(upload::UPLOAD_DIR).expect("Failed to create upload directory");

    let limits = Limits::default()
        .limit("file", 50.mebibytes())
        .limit("data-form", 51.mebibytes());
    let figment = rocket::Config::figment().merge(("limits", limits));

    rocket::custom(figment)
        .attach(Templating::new())
        .mount("/", routes![index, upload::upload_page, upload::upload])
        .mount("/assets", FileServer::from(ASSETS_DIR))
        .register("/", catchers![not_found])
}
