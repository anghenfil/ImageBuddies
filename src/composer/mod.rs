use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

mod worker;

/// Ratio-Abstand (im Log-Raum), ab dem zwei Bilder als komplett gegensätzlich gelten.
/// ln(4) = 2:1 vs. 1:2
const MAX_LOG_RATIO_DIFF: f32 = std::f32::consts::LN_2 * 2.0;
/// Nach dieser Wartezeit ist die Hälfte der fehlenden Ähnlichkeit "geschenkt"
const SIMILARITY_HALF_LIFE_SECS: f32 = 60.0;

/// Composition Methods
/// inspired by image magick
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

/// Image waiting for composing partners
pub struct QueuedImage{
    path: PathBuf,
    // TODO: auto set submitter id for users via cookie or similar
    submitter_id: uuid::Uuid,
    // TODO: allow submitter to enter name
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
        (score * 100.0).round() as u8
    }
}

pub struct ComposeJob{
    images: Vec<QueuedImage>,
    mode: ComposeMode
}