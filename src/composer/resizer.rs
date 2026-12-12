use image::{ConvertColorOptions, DynamicImage, GenericImageView, ImageBuffer, ImageReader, Rgb32FImage};
use image::imageops::FilterType;
use image::metadata::Cicp;
use crate::composer::ComposeJob;

/// Loads and linearizes all images of the job and resizes / crops them to the same dimensions.
///
/// The target dimensions are those of the largest image, limited to max_resolution pixels.
pub fn load_equalize_images(job: &ComposeJob, max_resolution: u32) -> Result<Vec<DynamicImage>, image::ImageError>{
    let mut images = Vec::new();

    // Load, Decode, Linearize all images
    for image in &job.images{
        let path = &image.path;
        let image = ImageReader::open(path.clone())?.decode()?;
        log::debug!("Decoded {} ({}x{}, {:?})", path.display(), image.width(), image.height(), image.color());
        // Convert to f32
        let mut image = DynamicImage::from(image.to_rgb32f());
        // Convert into linear color space
        image.apply_color_space(Cicp::SRGB_LINEAR, ConvertColorOptions::default())?;
        images.push(image);
    }

    // Resize / Crop images to same width & height

    // Find largest image
    let mut res = 0;
    let mut nwidth = 0;
    let mut nheight = 0;

    for image in images.iter(){
        let (w,h) = image.dimensions();
        let curr_res = w*h;
        if curr_res > res{
            res = curr_res;
            nwidth = w;
            nheight = h;
        }
    }

    // Downsize the target, so every image is resampled only once
    let (largest_width, largest_height) = (nwidth, nheight);
    let (nwidth, nheight) = limit_resolution(nwidth, nheight, max_resolution);
    log::debug!("Resizing {} images to {}x{} (largest image {}x{}, limit {} pixels)",
        images.len(), nwidth, nheight, largest_width, largest_height, max_resolution);

    // Resize all images to the new dimensions
    for image in images.iter_mut(){
        *image = image.resize_to_fill(nwidth, nheight, FilterType::CatmullRom);
    }
    Ok(images)
}

/// Scales the dimensions down so that width * height <= max_resolution, keeping the aspect ratio.
///
/// Dimensions that are already small enough are returned unchanged (never upscaled).
pub fn limit_resolution(width: u32, height: u32, max_resolution: u32) -> (u32, u32){
    let resolution = u64::from(width) * u64::from(height);
    if resolution <= u64::from(max_resolution){
        return (width, height);
    }

    let scale = (f64::from(max_resolution) / resolution as f64).sqrt();
    // floor so that the result never exceeds max_resolution
    let nwidth = ((f64::from(width) * scale).floor() as u32).max(1);
    let nheight = ((f64::from(height) * scale).floor() as u32).max(1);

    (nwidth, nheight)
}
