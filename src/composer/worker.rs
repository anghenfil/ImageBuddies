use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use image::{ConvertColorOptions, DynamicImage, ImageError, Pixel, Rgb32FImage, RgbImage};
use image::codecs::jpeg::JpegEncoder;
use image::metadata::Cicp;
use rocket::tokio;
use rocket::tokio::sync::{mpsc, watch};
use rocket::tokio::task::JoinSet;
use uuid::Uuid;
use crate::composer::{ComposeJob, ComposeMode, ComposedMeta, QueuedImage, COMPOSED_DIR, THUMBNAIL_DIR};
use crate::composer::resizer::load_equalize_images;
use crate::composer::settings::{Settings, MIN_COMPOSE_TASKS, SETTINGS_FILE};

pub struct Worker{
    job_sender: mpsc::Sender<ComposeJob>,
    image_sender: mpsc::Sender<QueuedImage>,
    settings: watch::Sender<Settings>,
    /// Serializes writes of the settings file, concurrent admin requests would otherwise share its temporary file
    settings_file_lock: Mutex<()>,
    /// Number of images waiting in the matcher queue for composing partners
    queue_length: Arc<AtomicUsize>,
    /// Number of compose jobs currently running
    running_jobs: Arc<AtomicUsize>,
}

pub const REQUIRED_SIMILARITY : u8 = 80;
/// How often queued images are re-matched when no new images arrive
pub const REMATCH_INTERVAL : Duration = Duration::from_secs(10);
/// Maximum number of pixels (width * height) of a composed image, larger uploads are downsized before composing
pub const MAX_RESOLUTION : u32 = 3840 * 2160;
/// JPEG quality (1-100) of the composed images
pub const OUTPUT_JPEG_QUALITY : u8 = 90;
/// Longest side of the gallery thumbnails in pixels
pub const THUMBNAIL_SIZE : u32 = 960;

impl Worker{
    pub fn start() -> Worker{
        let (image_sender, image_receiver) = mpsc::channel(100);
        let (job_sender, job_receiver) = mpsc::channel(100);
        let settings = Settings::load(Path::new(SETTINGS_FILE));
        let (settings_sender, settings_receiver) = watch::channel(settings.clone());
        let queue_length = Arc::new(AtomicUsize::new(0));
        let running_jobs = Arc::new(AtomicUsize::new(0));

        Self::start_image_matcher(job_sender.clone(), image_receiver, settings_receiver, queue_length.clone());
        Self::start_composer(job_receiver, settings_sender.subscribe(), running_jobs.clone());
        log::debug!("Compose worker started (images to blend: {}, mode: {:?}, parallel compose tasks: {}, required similarity: {})",
            settings.images_to_blend, settings.compose_mode, settings.compose_tasks, REQUIRED_SIMILARITY);

        Worker{
            job_sender,
            image_sender,
            settings: settings_sender,
            settings_file_lock: Mutex::new(()),
            queue_length,
            running_jobs,
        }
    }

    pub fn settings(&self) -> Settings{
        self.settings.borrow().clone()
    }

    /// Applies new settings and persists them, the matcher re-matches the queue with them right away.
    ///
    /// The settings are applied even if saving them fails, they are just lost on restart then.
    pub fn update_settings(&self, settings: Settings) -> std::io::Result<()>{
        log::info!("Updating settings: images to blend {}, mode {:?}, parallel compose tasks {}, upload url {:?}",
            settings.images_to_blend, settings.compose_mode, settings.compose_tasks, settings.upload_url);
        // Hold the lock while applying too, so concurrent updates can't leave other settings on disk than in memory
        let _guard = self.settings_file_lock.lock().unwrap_or_else(|e| e.into_inner());
        let saved = settings.save(Path::new(SETTINGS_FILE));
        self.settings.send_replace(settings);
        saved
    }

    pub fn queue_length(&self) -> usize{
        self.queue_length.load(Ordering::Relaxed)
    }

    pub fn running_jobs(&self) -> usize{
        self.running_jobs.load(Ordering::Relaxed)
    }

    /// Hands an uploaded image to the matcher, which composes it as soon as enough matching partners are queued
    pub async fn queue_image(&self, image: QueuedImage) -> Result<(), mpsc::error::SendError<QueuedImage>>{
        self.image_sender.send(image).await
    }

    fn start_image_matcher(job_sender: mpsc::Sender<ComposeJob>, mut image_receiver: mpsc::Receiver<QueuedImage>,
                           mut settings_receiver: watch::Receiver<Settings>, queue_length: Arc<AtomicUsize>){
        tokio::task::spawn(async move{
            let mut image_queue : VecDeque<crate::composer::QueuedImage > = VecDeque::new();
            // Similarity grows with waiting time, so queued images may match later even without new uploads
            let mut rematch_interval = tokio::time::interval(REMATCH_INTERVAL);
            rematch_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            loop{
                tokio::select! {
                    received = image_receiver.recv() => match received{
                        None => {
                            log::debug!("image_receiver mpsc channel dropped. Stopping image_matcher");
                            break;
                        }
                        Some(image) => {
                            log::debug!("Image matcher received {} ({}x{}, ratio {:.3}), queue length now {}",
                                image.path.display(), image.width, image.height, image.ratio, image_queue.len() + 1);
                            image_queue.push_back(image);
                        }
                    },
                    _ = rematch_interval.tick() => {
                        log::trace!("Rematch tick, queue length {}", image_queue.len());
                    }
                    changed = settings_receiver.changed() => {
                        if changed.is_err(){
                            log::debug!("Settings channel dropped. Stopping image_matcher");
                            break;
                        }
                        log::debug!("Image matcher received new settings {:?}", *settings_receiver.borrow());
                    }
                }
                // Cloned, the borrow must not be held across the await below
                let settings = settings_receiver.borrow_and_update().clone();
                // Search x matching images and remove them from the queue.
                // Repeat as long as jobs are found, e.g. after images_to_blend was lowered
                while Self::match_images(&mut image_queue, &job_sender, &settings).await {}
                queue_length.store(image_queue.len(), Ordering::Relaxed);
            }
        });
    }

    /// Returns true if a compose job was sent
    async fn match_images(image_queue: &mut VecDeque<QueuedImage>, job_sender: &mpsc::Sender<ComposeJob>, settings: &Settings) -> bool{
        let images_to_blend = settings.images_to_blend;
        if image_queue.len() < images_to_blend{
            return false;
        }
        let base_image = image_queue.get(0).unwrap();
        log::debug!("Matching base image {} (ratio {:.3}, waiting {:.1}s) against {} queued images",
            base_image.path.display(), base_image.ratio, base_image.timestamp.elapsed().as_secs_f32(), image_queue.len() - 1);

        let mut candidates: Vec<usize> = Vec::new();
        let mut i = 1;

        while candidates.len() < images_to_blend-1 {
            match image_queue.get(i){
                None => break,
                Some(other_image) => {
                    let similarity = base_image.calc_similarity(other_image);
                    let accepted = similarity >= REQUIRED_SIMILARITY;
                    log::debug!("Candidate {} (ratio {:.3}): similarity {} -> {}",
                        other_image.path.display(), other_image.ratio, similarity,
                        if accepted { "accepted" } else { "rejected" });
                    if accepted{
                        candidates.push(i);
                    }
                    i = i+1
                }
            }
        }

        // Check if we found enough images
        if candidates.len() == images_to_blend-1{
            let mut buddies = Vec::new();
            buddies.push(image_queue.pop_front().unwrap());

            // Every removal (pop_front + previous candidates) shifts the remaining indices one to the left
            for (removed, candidate) in candidates.into_iter().enumerate(){
                buddies.push(image_queue.remove(candidate - 1 - removed).unwrap());
            }

            log::info!("Matched {} images, sending compose job: {}", buddies.len(),
                buddies.iter().map(|b| b.path.display().to_string()).collect::<Vec<_>>().join(", "));
            log::debug!("{} images left in queue", image_queue.len());

            job_sender.send(ComposeJob {
                images: buddies,
                mode: settings.compose_mode,
            }).await.expect("Couldn't send job to composer!");
            true
        } else {
            log::debug!("Only {}/{} matching images for base image, waiting for more", candidates.len(), images_to_blend - 1);
            false
        }
    }

    /// Runs up to compose_tasks compose jobs in parallel, further jobs wait in the job channel.
    ///
    /// Lowering the limit doesn't cancel running jobs, new jobs are just started once enough of them finished.
    fn start_composer(mut job_receiver: mpsc::Receiver<ComposeJob>, mut settings_receiver: watch::Receiver<Settings>,
                      running_jobs: Arc<AtomicUsize>){
        tokio::task::spawn(async move{
            let mut running = JoinSet::new();

            loop{
                let max_running = settings_receiver.borrow_and_update().compose_tasks.max(MIN_COMPOSE_TASKS);
                tokio::select! {
                    Some(result) = running.join_next(), if !running.is_empty() => {
                        Self::log_compose_result(result);
                    }
                    received = job_receiver.recv(), if running.len() < max_running => match received{
                        None => {
                            log::debug!("job_receiver mpsc channel dropped. Stopping composer");
                            break;
                        }
                        Some(job) => {
                            log::debug!("Composer received job with {} images (mode {:?}), {} jobs already running (max {})",
                                job.images.len(), job.mode, running.len(), max_running);
                            // Composing is CPU-bound, so keep it off the async runtime
                            running.spawn_blocking(move || Self::compose(job));
                        }
                    },
                    changed = settings_receiver.changed() => {
                        if changed.is_err(){
                            log::debug!("Settings channel dropped. Stopping composer");
                            break;
                        }
                    }
                }
                running_jobs.store(running.len(), Ordering::Relaxed);
            }

            // Blocking tasks can't be aborted, so let them finish instead of losing their results silently
            while let Some(result) = running.join_next().await{
                Self::log_compose_result(result);
                running_jobs.store(running.len(), Ordering::Relaxed);
            }
        });
    }

    fn log_compose_result(result: Result<Result<PathBuf, ImageError>, tokio::task::JoinError>){
        match result{
            Ok(Ok(path)) => log::info!("Saved composed image to {}", path.display()),
            Ok(Err(e)) => log::error!("Compose job failed: {}", e),
            Err(e) => log::error!("Compose task panicked: {}", e),
        }
    }

    /// Composes the images of the job and saves the result, returns the path of the saved image
    fn compose(job: ComposeJob) -> Result<PathBuf, ImageError>{
        let start = Instant::now();
        let images: Vec<Rgb32FImage> = load_equalize_images(&job, MAX_RESOLUTION)?
            .into_iter()
            .map(|image| image.into_rgb32f())
            .collect();
        log::debug!("Loaded and equalized {} images in {:.2?}", images.len(), start.elapsed());

        let blend_start = Instant::now();
        let composed = match job.mode{
            ComposeMode::Multiply => compose_multiply(images),
            ComposeMode::Screen => compose_screen(images),
            ComposeMode::Add => compose_add(images),
            ComposeMode::Average => compose_average(images),
            ComposeMode::Lighten => compose_lighten(images),
            ComposeMode::Darken => compose_darken(images),
            ComposeMode::Difference => compose_difference(images),
            ComposeMode::XOr => compose_xor(images)?,
        };
        log::debug!("Blended images ({:?}) in {:.2?}", job.mode, blend_start.elapsed());

        let composed = to_srgb8(composed)?;
        let id = Uuid::new_v4();
        let path = Path::new(COMPOSED_DIR).join(format!("{}.jpg", id));

        // The gallery lists the composed .jpg files, so write metadata and thumbnail first.
        // Both are optional for the gallery, so failing to write them doesn't fail the job
        let meta = ComposedMeta{
            submitters: job.images.iter().map(|image| image.submitter_name.clone()).collect(),
            width: composed.width(),
            height: composed.height(),
        };
        if let Err(e) = meta.save(&path){
            log::warn!("Failed to save metadata for {}: {}", path.display(), e);
        }
        let thumbnail_path = Path::new(THUMBNAIL_DIR).join(format!("{}.jpg", id));
        if let Err(e) = save_jpeg(&thumbnail(&composed, THUMBNAIL_SIZE), &thumbnail_path){
            log::warn!("Failed to save thumbnail {}: {}", thumbnail_path.display(), e);
        }

        save_jpeg(&composed, &path)?;
        log::debug!("Wrote {}, total compose time {:.2?}", path.display(), start.elapsed());

        // Uploads are only kept until they are part of a composed image
        for image in &job.images{
            if let Err(e) = std::fs::remove_file(&image.path){
                log::warn!("Failed to delete composed upload {}: {}", image.path.display(), e);
            } else {
                log::debug!("Deleted composed upload {}", image.path.display());
            }
        }

        Ok(path)
    }
}

/// Converts the linear composed image back to 8 bit sRGB
fn to_srgb8(mut image: DynamicImage) -> Result<RgbImage, ImageError>{
    image.apply_color_space(Cicp::SRGB, ConvertColorOptions::default())?;
    // JPEG has no alpha and no float samples
    Ok(image.into_rgb8())
}

/// Scales the image down so that its longest side is at most max_size, never upscales
fn thumbnail(image: &RgbImage, max_size: u32) -> RgbImage{
    let (width, height) = image.dimensions();
    let scale = (f64::from(max_size) / f64::from(width.max(height))).min(1.0);
    let nwidth = ((f64::from(width) * scale).round() as u32).max(1);
    let nheight = ((f64::from(height) * scale).round() as u32).max(1);
    image::imageops::thumbnail(image, nwidth, nheight)
}

/// Saves the image as JPEG. Writes to a temporary file first, so readers never see a half written image
fn save_jpeg(image: &RgbImage, path: &Path) -> Result<(), ImageError>{
    let tmp_path = path.with_extension("jpg.tmp");
    let mut file = BufWriter::new(File::create(&tmp_path)?);
    image.write_with_encoder(JpegEncoder::new_with_quality(&mut file, OUTPUT_JPEG_QUALITY))?;
    file.into_inner().map_err(|e| e.into_error())?;
    std::fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Combines all images channel by channel: res = f(f(img₀, img₁), img₂) ...
///
/// All images must have the same dimensions.
fn fold_pixels(mut images: Vec<Rgb32FImage>, f: impl Fn(f32, f32) -> f32) -> Rgb32FImage{
    // Use the base image as accumulator: keeps its dimensions and the linear color space
    let mut res = images.remove(0);

    for image in images.iter(){
        for (a, b) in res.pixels_mut().zip(image.pixels()){
            a.apply2(b, &f);
        }
    }

    res
}

fn compose_multiply(images: Vec<Rgb32FImage>) -> DynamicImage{
    DynamicImage::ImageRgb32F(fold_pixels(images, |x, y| x * y))
}

fn compose_screen(images: Vec<Rgb32FImage>) -> DynamicImage{
    // 1 − (1 − a)(1 − b) folded over all images equals 1 − Π(1 − imgᵢ)
    DynamicImage::ImageRgb32F(fold_pixels(images, |x, y| 1.0 - (1.0 - x) * (1.0 - y)))
}

fn compose_add(images: Vec<Rgb32FImage>) -> DynamicImage{
    // Values are non-negative, so clamping in every step equals clamping the total sum
    DynamicImage::ImageRgb32F(fold_pixels(images, |x, y| (x + y).min(1.0)))
}

fn compose_average(images: Vec<Rgb32FImage>) -> DynamicImage{
    let count = images.len() as f32;
    let mut res = fold_pixels(images, |x, y| x + y);

    for pixel in res.pixels_mut(){
        pixel.apply(|x| x / count);
    }

    DynamicImage::ImageRgb32F(res)
}

fn compose_lighten(images: Vec<Rgb32FImage>) -> DynamicImage{
    DynamicImage::ImageRgb32F(fold_pixels(images, f32::max))
}

fn compose_darken(images: Vec<Rgb32FImage>) -> DynamicImage{
    DynamicImage::ImageRgb32F(fold_pixels(images, f32::min))
}

fn compose_difference(images: Vec<Rgb32FImage>) -> DynamicImage{
    // For more than two images: ||a − b| − c| ...
    DynamicImage::ImageRgb32F(fold_pixels(images, |x, y| (x - y).abs()))
}

/// Bitwise xor on floats is meaningless, so the images are quantized to 8 bit sRGB
/// (the representation of the uploaded files) before xor-ing them.
fn compose_xor(images: Vec<Rgb32FImage>) -> Result<DynamicImage, ImageError>{
    let mut quantized = Vec::with_capacity(images.len());
    for mut image in images{
        image.apply_color_space(Cicp::SRGB, ConvertColorOptions::default())?;
        quantized.push(DynamicImage::ImageRgb32F(image).into_rgb8());
    }

    let mut res = quantized.remove(0);
    for image in quantized.iter(){
        for (a, b) in res.pixels_mut().zip(image.pixels()){
            a.apply2(b, |x, y| x ^ y);
        }
    }

    // Back to linear f32 like all other compose modes
    let mut res = DynamicImage::ImageRgb8(res).into_rgb32f();
    res.apply_color_space(Cicp::SRGB_LINEAR, ConvertColorOptions::default())?;
    Ok(DynamicImage::ImageRgb32F(res))
}

#[cfg(test)]
mod tests{
    use super::*;
    use image::Rgb;
    use crate::composer::resizer::limit_resolution;

    fn linear_image(value: [f32; 3]) -> Rgb32FImage{
        let mut image = Rgb32FImage::from_pixel(2, 2, Rgb(value));
        image.set_color_space(Cicp::SRGB_LINEAR).unwrap();
        image
    }

    fn first_pixel(image: DynamicImage) -> [f32; 3]{
        image.into_rgb32f().get_pixel(0, 0).0
    }

    fn assert_close(actual: [f32; 3], expected: [f32; 3]){
        for (a, e) in actual.iter().zip(expected.iter()){
            assert!((a - e).abs() < 1e-5, "{:?} != {:?}", actual, expected);
        }
    }

    fn inputs() -> Vec<Rgb32FImage>{
        vec![linear_image([0.5, 0.2, 1.0]), linear_image([0.5, 0.4, 0.0]), linear_image([0.8, 0.1, 0.5])]
    }

    #[test]
    fn pixelwise_modes(){
        assert_close(first_pixel(compose_multiply(inputs())), [0.2, 0.008, 0.0]);
        assert_close(first_pixel(compose_screen(inputs())), [0.95, 0.568, 1.0]);
        assert_close(first_pixel(compose_add(inputs())), [1.0, 0.7, 1.0]);
        assert_close(first_pixel(compose_average(inputs())), [0.6, 0.7 / 3.0, 0.5]);
        assert_close(first_pixel(compose_lighten(inputs())), [0.8, 0.4, 1.0]);
        assert_close(first_pixel(compose_darken(inputs())), [0.5, 0.1, 0.0]);
        assert_close(first_pixel(compose_difference(inputs())), [0.8, 0.1, 0.5]);
    }

    #[test]
    fn result_stays_linear(){
        assert_eq!(compose_multiply(inputs()).color_space(), Cicp::SRGB_LINEAR);
        assert_eq!(compose_xor(inputs()).unwrap().color_space(), Cicp::SRGB_LINEAR);
    }

    #[test]
    fn xor_with_itself_is_black(){
        let images = vec![linear_image([0.3, 0.6, 0.9]), linear_image([0.3, 0.6, 0.9])];
        assert_close(first_pixel(compose_xor(images).unwrap()), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn limit_resolution_downsizes_keeping_aspect_ratio(){
        let (w, h) = limit_resolution(4000, 3000, 1_000_000);
        assert!(w * h <= 1_000_000, "{}x{}", w, h);
        assert!(w * h > 990_000, "{}x{}", w, h);
        assert!((w as f32 / h as f32 - 4.0 / 3.0).abs() < 0.01, "{}x{}", w, h);
    }

    #[test]
    fn limit_resolution_never_upscales(){
        assert_eq!(limit_resolution(2, 2, 1_000_000), (2, 2));
    }

    #[test]
    fn load_equalize_images_limits_resolution(){
        let dir = std::env::temp_dir();
        let mut queued = Vec::new();
        for (w, h) in [(400, 300), (300, 300)]{
            let path = dir.join(format!("{}.png", Uuid::new_v4()));
            image::RgbImage::new(w, h).save(&path).unwrap();
            queued.push(QueuedImage::new(path, w as usize, h as usize));
        }
        let job = ComposeJob{ images: queued, mode: ComposeMode::Average };

        let images = load_equalize_images(&job, 10_000).unwrap();
        for image in &job.images{
            std::fs::remove_file(&image.path).unwrap();
        }

        // Largest image 400x300 limited to 10 000 pixels: 115x86
        for image in images{
            assert_eq!((image.width(), image.height()), (115, 86));
            assert_eq!(image.color_space(), Cicp::SRGB_LINEAR);
        }
    }

    #[test]
    fn saved_jpeg_is_srgb(){
        // linear 0.214 is sRGB 0.5 (~128 in 8 bit)
        let mut image = Rgb32FImage::from_pixel(64, 64, Rgb([0.214, 0.214, 0.214]));
        image.set_color_space(Cicp::SRGB_LINEAR).unwrap();
        let path = std::env::temp_dir().join(format!("{}.jpg", Uuid::new_v4()));

        save_jpeg(&to_srgb8(DynamicImage::ImageRgb32F(image)).unwrap(), &path).unwrap();
        let saved = image::open(&path).unwrap().into_rgb8();
        std::fs::remove_file(&path).unwrap();

        assert_eq!(saved.dimensions(), (64, 64));
        for channel in saved.get_pixel(32, 32).0{
            assert!((i16::from(channel) - 128).abs() <= 2, "{}", channel);
        }
    }

    #[test]
    fn thumbnail_limits_longest_side(){
        assert_eq!(thumbnail(&RgbImage::new(3840, 2160), 960).dimensions(), (960, 540));
        assert_eq!(thumbnail(&RgbImage::new(1000, 2000), 960).dimensions(), (480, 960));
        assert_eq!(thumbnail(&RgbImage::new(100, 50), 960).dimensions(), (100, 50));
    }

    #[test]
    fn xor_with_black_is_identity(){
        let images = vec![linear_image([0.3, 0.6, 0.9]), linear_image([0.0, 0.0, 0.0])];
        let res = first_pixel(compose_xor(images).unwrap());
        for (a, e) in res.iter().zip([0.3, 0.6, 0.9].iter()){
            // 8 bit quantization error
            assert!((a - e).abs() < 0.01, "{:?}", res);
        }
    }
}

