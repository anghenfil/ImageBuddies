use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use rocket::serde::{Deserialize, Serialize};

mod worker;
mod resizer;
mod settings;

pub use worker::Worker;
pub use settings::{is_valid_upload_url, Settings, MAX_IMAGES_TO_BLEND, MAX_UPLOAD_URL_LENGTH, MIN_COMPOSE_TASKS, MIN_IMAGES_TO_BLEND};

pub const COMPOSED_DIR: &str = "data/composed";
/// Smaller previews of the composed images for the gallery
pub const THUMBNAIL_DIR: &str = "data/composed/thumbs";

/// Ratio-Abstand (im Log-Raum), ab dem zwei Bilder als komplett gegensätzlich gelten.
/// ln(4) = 2:1 vs. 1:2
const MAX_LOG_RATIO_DIFF: f32 = std::f32::consts::LN_2 * 2.0;
/// Nach dieser Wartezeit ist die Hälfte der fehlenden Ähnlichkeit "geschenkt"
const SIMILARITY_HALF_LIFE_SECS: f32 = 60.0;

/// Composition Methods
/// inspired by image magick
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromFormField, Serialize, Deserialize)]
#[serde(crate = "rocket::serde")]
pub enum ComposeMode{
    /// Π imgᵢ
    Multiply,
    ///  1 − Π(1 − imgᵢ)
    Screen,
    /// Σ imgᵢ
    Add,
    /// Σ imgᵢ / N
    Average,
    /// max(imgᵢ)
    Lighten,
    /// min(imgᵢ)
    Darken,
    /// |a-b|
    Difference,
    /// bitwise xor
    XOr
}

impl ComposeMode{
    pub const ALL: [ComposeMode; 8] = [
        ComposeMode::Multiply,
        ComposeMode::Screen,
        ComposeMode::Add,
        ComposeMode::Average,
        ComposeMode::Lighten,
        ComposeMode::Darken,
        ComposeMode::Difference,
        ComposeMode::XOr,
    ];

    /// Name as used in forms (parsed case-insensitively by FromFormField)
    pub fn name(&self) -> String{
        format!("{:?}", self)
    }

    pub fn formula(&self) -> &'static str{
        match self{
            ComposeMode::Multiply => "Π imgᵢ",
            ComposeMode::Screen => "1 − Π(1 − imgᵢ)",
            ComposeMode::Add => "Σ imgᵢ",
            ComposeMode::Average => "Σ imgᵢ / N",
            ComposeMode::Lighten => "max(imgᵢ)",
            ComposeMode::Darken => "min(imgᵢ)",
            ComposeMode::Difference => "|a − b|",
            ComposeMode::XOr => "a ⊕ b",
        }
    }
}

/// Image waiting for composing partners
pub struct QueuedImage{
    path: PathBuf,
    // TODO: auto set submitter id for users via cookie or similar
    submitter_id: uuid::Uuid,
    submitter_name: Option<String>,
    timestamp: Instant,
    width: usize,
    height: usize,
    ratio: f32,
}


impl QueuedImage{
    pub fn new(path: PathBuf, width: usize, height: usize) -> QueuedImage{
        QueuedImage{
            path,
            submitter_id: Default::default(),
            submitter_name: None,
            timestamp: Instant::now(),
            width,
            height,
            ratio: (width as f32/height as f32),
        }
    }

    pub fn with_submitter_name(mut self, submitter_name: Option<String>) -> QueuedImage{
        self.submitter_name = submitter_name;
        self
    }

    pub fn path(&self) -> &Path{
        &self.path
    }

    /// Matches the ratio of two images with each other but allowing more unequal ratios if image is in the queue for a while
    ///
    /// Returns a number between 0 (horrible match) and 100 (perfect match)
    pub fn calc_similarity(&self, other: &QueuedImage) -> u8{
        let diff = (self.ratio.ln() - other.ratio.ln()).abs();
        let base = 1.0 - (diff / MAX_LOG_RATIO_DIFF).min(1.0);

        // Das länger wartende Bild bestimmt den Bonus
        let age = self.timestamp.min(other.timestamp).elapsed().as_secs_f32();
        let relax = 1.0 - 0.5f32.powf(age / SIMILARITY_HALF_LIFE_SECS);

        let score = base + (1.0 - base) * relax;
        log::trace!("Similarity {} <-> {}: log ratio diff {:.3}, base {:.3}, age {:.1}s, relax {:.3}, score {:.3}",
            self.path.display(), other.path.display(), diff, base, age, relax, score);
        (score * 100.0).round() as u8
    }
}

pub struct ComposeJob{
    images: Vec<QueuedImage>,
    mode: ComposeMode
}

/// Metadata of a composed image, stored as <id>.json next to <id>.jpg
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(crate = "rocket::serde")]
pub struct ComposedMeta{
    /// Names of the people who uploaded the single images, None for anonymous uploads
    pub submitters: Vec<Option<String>>,
    pub width: u32,
    pub height: u32,
}

impl ComposedMeta{
    /// Path of the metadata file belonging to the composed image at image_path
    pub fn path_for(image_path: &Path) -> PathBuf{
        image_path.with_extension("json")
    }

    /// Returns None if the file is missing or invalid, e.g. for images composed before metadata was stored
    pub fn load(image_path: &Path) -> Option<ComposedMeta>{
        let content = std::fs::read_to_string(Self::path_for(image_path)).ok()?;
        match rocket::serde::json::from_str(&content){
            Ok(meta) => Some(meta),
            Err(e) => {
                log::warn!("Invalid metadata for {}: {}", image_path.display(), e);
                None
            }
        }
    }

    pub fn save(&self, image_path: &Path) -> std::io::Result<()>{
        let content = rocket::serde::json::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(Self::path_for(image_path), content)
    }
}
