use std::io;
use std::path::Path;
use rocket::serde::{Deserialize, Serialize};
use rocket::serde::json;
use crate::composer::ComposeMode;

/// File the admin settings are persisted in, so they survive a restart
pub const SETTINGS_FILE: &str = "data/settings.json";

pub const DEFAULT_IMAGES_TO_BLEND: usize = 3;
pub const MIN_IMAGES_TO_BLEND: usize = 2;
/// Every image is held as f32 RGB while composing (~100 MB at MAX_RESOLUTION), so keep this bounded
pub const MAX_IMAGES_TO_BLEND: usize = 10;
pub const DEFAULT_COMPOSE_MODE : ComposeMode = ComposeMode::Average;
pub const DEFAULT_COMPOSE_TASKS: usize = 2;
pub const MIN_COMPOSE_TASKS: usize = 1;
/// Long URLs give dense QR codes that are hard to scan from across the room
pub const MAX_UPLOAD_URL_LENGTH: usize = 200;

/// Settings that can be changed at runtime via the admin interface
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(crate = "rocket::serde", default)]
pub struct Settings{
    pub images_to_blend: usize,
    pub compose_mode: ComposeMode,
    /// Number of compose jobs running in parallel
    pub compose_tasks: usize,
    /// URL of the upload page shown as QR code on the slideshow, empty if not configured
    pub upload_url: String,
}

impl Default for Settings{
    fn default() -> Self{
        Settings{
            images_to_blend: DEFAULT_IMAGES_TO_BLEND,
            compose_mode: DEFAULT_COMPOSE_MODE,
            compose_tasks: DEFAULT_COMPOSE_TASKS,
            upload_url: String::new(),
        }
    }
}

impl Settings{
    /// Loads the settings from the given file, falls back to the defaults if it is missing or invalid
    pub fn load(path: &Path) -> Settings{
        let content = match std::fs::read_to_string(path){
            Ok(content) => content,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                log::info!("No settings file {} found, using default settings", path.display());
                return Settings::default();
            }
            Err(e) => {
                log::warn!("Failed to read settings file {}, using default settings: {}", path.display(), e);
                return Settings::default();
            }
        };
        match json::from_str::<Settings>(&content){
            Ok(settings) => settings.clamped(),
            Err(e) => {
                log::warn!("Invalid settings file {}, using default settings: {}", path.display(), e);
                Settings::default()
            }
        }
    }

    /// Writes the settings to the given file. Writes to a temporary file first, so a crash never leaves a half written file
    pub fn save(&self, path: &Path) -> io::Result<()>{
        let content = json::to_pretty_string(self).map_err(io::Error::other)?;
        let tmp_path = path.with_extension("json.tmp");
        std::fs::write(&tmp_path, content)?;
        std::fs::rename(&tmp_path, path)
    }

    /// Settings files may be edited by hand, so keep all values in their allowed range
    fn clamped(self) -> Settings{
        Settings{
            images_to_blend: self.images_to_blend.clamp(MIN_IMAGES_TO_BLEND, MAX_IMAGES_TO_BLEND),
            compose_mode: self.compose_mode,
            compose_tasks: self.compose_tasks.max(MIN_COMPOSE_TASKS),
            upload_url: if is_valid_upload_url(&self.upload_url) { self.upload_url } else { String::new() },
        }
    }
}

/// Empty (not configured) or an absolute http(s) URL
pub fn is_valid_upload_url(url: &str) -> bool{
    url.is_empty() || (url.len() <= MAX_UPLOAD_URL_LENGTH
        && (url.starts_with("http://") || url.starts_with("https://"))
        && !url.chars().any(char::is_whitespace))
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::path::PathBuf;

    fn temp_path() -> PathBuf{
        std::env::temp_dir().join(format!("{}.json", uuid::Uuid::new_v4()))
    }

    #[test]
    fn save_load_roundtrip(){
        let path = temp_path();
        let settings = Settings{
            images_to_blend: 5,
            compose_mode: ComposeMode::Screen,
            compose_tasks: 4,
            upload_url: "https://example.org/upload".into(),
        };
        settings.save(&path).unwrap();
        let loaded = Settings::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn missing_file_gives_defaults(){
        assert_eq!(Settings::load(&temp_path()), Settings::default());
    }

    #[test]
    fn invalid_file_gives_defaults(){
        let path = temp_path();
        std::fs::write(&path, r#"{"compose_mode": "NoSuchMode"}"#).unwrap();
        let loaded = Settings::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Settings::default());
    }

    #[test]
    fn out_of_range_values_are_clamped_and_missing_ones_defaulted(){
        let path = temp_path();
        std::fs::write(&path, r#"{"images_to_blend": 100, "compose_tasks": 0}"#).unwrap();
        let loaded = Settings::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Settings{
            images_to_blend: MAX_IMAGES_TO_BLEND,
            compose_mode: DEFAULT_COMPOSE_MODE,
            compose_tasks: MIN_COMPOSE_TASKS,
            upload_url: String::new(),
        });
    }

    #[test]
    fn old_file_without_upload_url_keeps_other_values(){
        let path = temp_path();
        std::fs::write(&path, r#"{"images_to_blend": 4, "compose_mode": "Screen", "compose_tasks": 3}"#).unwrap();
        let loaded = Settings::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Settings{
            images_to_blend: 4,
            compose_mode: ComposeMode::Screen,
            compose_tasks: 3,
            upload_url: String::new(),
        });
    }

    #[test]
    fn invalid_upload_url_is_dropped(){
        let path = temp_path();
        std::fs::write(&path, r#"{"upload_url": "javascript:alert(1)"}"#).unwrap();
        let loaded = Settings::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.upload_url, "");
    }

    #[test]
    fn upload_url_validation(){
        assert!(is_valid_upload_url(""));
        assert!(is_valid_upload_url("https://example.org/upload"));
        assert!(is_valid_upload_url("http://10.0.0.1:8000/upload"));
        assert!(!is_valid_upload_url("example.org/upload"));
        assert!(!is_valid_upload_url("ftp://example.org"));
        assert!(!is_valid_upload_url("https://example.org/a b"));
        assert!(!is_valid_upload_url(&format!("https://{}", "a".repeat(MAX_UPLOAD_URL_LENGTH))));
    }

    #[test]
    fn compose_tasks_has_no_upper_limit(){
        let path = temp_path();
        std::fs::write(&path, r#"{"compose_tasks": 64}"#).unwrap();
        let loaded = Settings::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.compose_tasks, 64);
    }
}
