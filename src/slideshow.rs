use qrcode::QrCode;
use qrcode::render::svg;
use rocket::State;
use rocket_dyn_templates::{Template, context};
use crate::composer::Worker;
use crate::i18n::Lang;

// Meant to run unattended on a projector: shows the latest composed images (see slideshow.ts)
// and a QR code linking to the upload page

#[get("/slideshow")]
pub fn slideshow_page(worker: &State<Worker>, lang: Lang) -> Template{
    let upload_url = worker.settings().upload_url;
    let qr_svg = if upload_url.is_empty(){ None } else { qr_svg(&upload_url) };
    Template::render("slideshow.html", context!{
        lang: lang.code(),
        t: lang.texts(),
        upload_url,
        qr_svg,
    })
}

/// Renders the url as inline SVG QR code, dark on light with quiet zone as many phones fail to scan inverted codes
fn qr_svg(url: &str) -> Option<String>{
    let code = match QrCode::new(url.as_bytes()){
        Ok(code) => code,
        Err(e) => {
            log::error!("Failed to create QR code for {:?}: {}", url, e);
            return None;
        }
    };
    let svg = code.render::<svg::Color>()
        .dark_color(svg::Color("#031202"))
        .light_color(svg::Color("#ffffff"))
        .quiet_zone(true)
        .build();
    // The XML declaration is not allowed in inline SVG
    let start = svg.find("<svg")?;
    Some(svg[start..].to_string())
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn qr_svg_is_inline_svg(){
        let svg = qr_svg("https://example.org/upload").unwrap();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("viewBox"));
    }
}
