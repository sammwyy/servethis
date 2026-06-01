use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The longest edge of a generated thumbnail in pixels.
const THUMB_MAX_EDGE: u32 = 320;

/// Build a stable cache key for a file based on its absolute path together
/// with its size and modification time. The size and time make the key
/// change when the underlying file changes, so stale thumbnails are avoided.
fn cache_key(full: &Path) -> Option<String> {
    let meta = std::fs::metadata(full).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut hasher = Sha256::new();
    hasher.update(full.to_string_lossy().as_bytes());
    hasher.update(meta.len().to_le_bytes());
    hasher.update(modified.to_le_bytes());
    let digest = hasher.finalize();

    Some(hex_encode(&digest))
}

/// Encode bytes as a lowercase hexadecimal string without extra dependencies.
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// Return the cached thumbnail bytes for a file, generating and storing them
/// on the first request. Returns None when no thumbnail can be produced.
pub fn get_or_create(cache_dir: &Path, full: &Path) -> Option<Vec<u8>> {
    let key = cache_key(full)?;
    let thumb_path: PathBuf = cache_dir.join(format!("{key}.jpg"));

    // Serve the cached file when it already exists.
    if let Ok(bytes) = std::fs::read(&thumb_path) {
        return Some(bytes);
    }

    // Otherwise decode the source image and scale it down.
    let image = image::open(full).ok()?;
    let thumb = image.thumbnail(THUMB_MAX_EDGE, THUMB_MAX_EDGE);

    // Drop any alpha channel since JPEG cannot store transparency, then
    // encode to JPEG in memory so we can both cache and return the bytes.
    let rgb = image::DynamicImage::ImageRgb8(thumb.to_rgb8());
    let mut buffer = std::io::Cursor::new(Vec::new());
    rgb.write_to(&mut buffer, image::ImageFormat::Jpeg).ok()?;
    let bytes = buffer.into_inner();

    // Best effort write to the cache. A failure here is not fatal.
    let _ = std::fs::create_dir_all(cache_dir);
    let _ = std::fs::write(&thumb_path, &bytes);

    Some(bytes)
}
