use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use rocket::serde::Serialize;
use rocket::serde::json::Json;
use rocket::tokio::task::spawn_blocking;
use uuid::Uuid;
use crate::composer::{ComposedMeta, COMPOSED_DIR, THUMBNAIL_DIR};

pub const DEFAULT_PAGE_SIZE: usize = 24;
pub const MAX_PAGE_SIZE: usize = 100;

#[derive(Serialize)]
#[serde(crate = "rocket::serde")]
pub struct GalleryPage{
    images: Vec<GalleryImage>,
    /// Cursor for the next page, None if this is the last one
    next: Option<String>,
}

#[derive(Serialize)]
#[serde(crate = "rocket::serde")]
struct GalleryImage{
    url: String,
    thumbnail_url: String,
    width: u32,
    height: u32,
    /// Names of the people who uploaded the single images
    names: Vec<String>,
    /// Number of single images uploaded without a name
    anonymous: usize,
}

/// Position of a composed image in the gallery, newest first.
///
/// The cursor is the position of the last image of the previous page, so new images
/// don't shift the following pages like an offset would
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Position{
    modified_millis: u128,
    id: Uuid,
}

impl Position{
    fn to_cursor(self) -> String{
        format!("{}_{}", self.modified_millis, self.id)
    }

    fn from_cursor(cursor: &str) -> Option<Position>{
        let (millis, id) = cursor.split_once('_')?;
        Some(Position{ modified_millis: millis.parse().ok()?, id: id.parse().ok()? })
    }
}

/// Returns a page of composed images, newest first. Pass the returned next cursor as before to get the following page
#[get("/api/gallery?<before>&<limit>")]
pub async fn gallery_page(before: Option<&str>, limit: Option<usize>) -> Json<GalleryPage>{
    let before = before.and_then(Position::from_cursor);
    let limit = limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    // Directory listing and reading metadata is blocking I/O
    let page = spawn_blocking(move || load_page(Path::new(COMPOSED_DIR), before, limit))
        .await
        .unwrap_or_else(|e| {
            log::error!("Gallery task panicked: {}", e);
            GalleryPage{ images: Vec::new(), next: None }
        });
    Json(page)
}

fn load_page(dir: &Path, before: Option<Position>, limit: usize) -> GalleryPage{
    let mut positions = list_composed(dir);
    positions.retain(|position| before.is_none_or(|before| *position < before));
    // Newest first
    positions.sort_unstable_by(|a, b| b.cmp(a));

    let next = (positions.len() > limit).then(|| positions[limit - 1].to_cursor());
    let images = positions.into_iter()
        .take(limit)
        .filter_map(|position| gallery_image(dir, position.id))
        .collect();
    GalleryPage{ images, next }
}

/// Lists all composed images. Only finished images are listed, they are written to a temporary file first
fn list_composed(dir: &Path) -> Vec<Position>{
    let entries = match std::fs::read_dir(dir){
        Ok(entries) => entries,
        Err(e) => {
            log::error!("Failed to list composed images in {}: {}", dir.display(), e);
            return Vec::new();
        }
    };

    entries.filter_map(|entry| {
        let entry = entry.ok()?;
        let path = entry.path();
        if path.extension()? != "jpg"{
            return None;
        }
        // Only uuids, so ids from the cursor can be safely used in paths
        let id: Uuid = path.file_stem()?.to_str()?.parse().ok()?;
        let metadata = entry.metadata().ok()?;
        if !metadata.is_file(){
            return None;
        }
        let modified_millis = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
        Some(Position{ modified_millis, id })
    }).collect()
}

fn gallery_image(dir: &Path, id: Uuid) -> Option<GalleryImage>{
    let file_name = format!("{}.jpg", id);
    let path = dir.join(&file_name);

    // Images composed before metadata was stored have no submitters and their size has to be read from the file
    let (submitters, width, height) = match ComposedMeta::load(&path){
        Some(meta) => (meta.submitters, meta.width, meta.height),
        None => match image::image_dimensions(&path){
            Ok((width, height)) => (Vec::new(), width, height),
            Err(e) => {
                log::warn!("Skipping unreadable composed image {}: {}", path.display(), e);
                return None;
            }
        },
    };

    let url = format!("/composed/{}", file_name);
    let thumbnail_path: PathBuf = Path::new(THUMBNAIL_DIR).join(&file_name);
    let thumbnail_url = if thumbnail_path.is_file(){
        format!("/composed/thumbs/{}", file_name)
    } else {
        url.clone()
    };

    let anonymous = submitters.iter().filter(|name| name.is_none()).count();
    Some(GalleryImage{
        url,
        thumbnail_url,
        width,
        height,
        names: submitters.into_iter().flatten().collect(),
        anonymous,
    })
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn cursor_roundtrip(){
        let position = Position{ modified_millis: 1_765_000_000_123, id: Uuid::new_v4() };
        assert_eq!(Position::from_cursor(&position.to_cursor()), Some(position));
        assert_eq!(Position::from_cursor("garbage"), None);
        assert_eq!(Position::from_cursor("12_../../etc"), None);
    }

    #[test]
    fn pages_cover_all_images_newest_first(){
        let dir = std::env::temp_dir().join(format!("gallery-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        for _ in 0..5{
            let path = dir.join(format!("{}.jpg", Uuid::new_v4()));
            image::RgbImage::new(4, 2).save(&path).unwrap();
        }
        // Not listed: unfinished, not an uuid, metadata
        std::fs::write(dir.join(format!("{}.jpg.tmp", Uuid::new_v4())), b"").unwrap();
        std::fs::write(dir.join("other.jpg"), b"").unwrap();
        let named = dir.join(format!("{}.jpg", Uuid::new_v4()));
        image::RgbImage::new(4, 2).save(&named).unwrap();
        ComposedMeta{ submitters: vec![Some("Ada".into()), None, Some("Bob".into())], width: 4, height: 2 }
            .save(&named).unwrap();

        let mut urls = Vec::new();
        let mut before = None;
        loop{
            let page = load_page(&dir, before, 4);
            urls.extend(page.images.iter().map(|image| image.url.clone()));
            for image in &page.images{
                assert_eq!((image.width, image.height), (4, 2));
                if image.url.ends_with(named.file_name().unwrap().to_str().unwrap()){
                    assert_eq!(image.names, vec!["Ada".to_string(), "Bob".to_string()]);
                    assert_eq!(image.anonymous, 1);
                }
            }
            match page.next{
                Some(next) => before = Position::from_cursor(&next),
                None => break,
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(urls.len(), 6);
        urls.sort();
        urls.dedup();
        assert_eq!(urls.len(), 6, "pages must not overlap");
    }
}
