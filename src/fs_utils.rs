use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A single entry returned by the listing and search endpoints.
#[derive(Debug, Serialize)]
pub struct Entry {
    pub name: String,
    /// Path relative to the served root, using forward slashes.
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
    /// Last modified time as seconds since the Unix epoch.
    pub modified: i64,
    /// A coarse classification used by the UI to pick an icon or preview.
    pub kind: String,
    /// Whether a thumbnail can be generated for this entry.
    pub has_thumb: bool,
}

/// Resolve a client supplied relative path against the served root and make
/// sure the result stays inside the root. Returns None when the path tries
/// to escape the root through parent components or absolute segments.
pub fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = PathBuf::from(root);

    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            // Reject any attempt to walk above the served root.
            return None;
        }
        out.push(part);
    }

    // Defend against symlink based traversal by canonicalizing when possible.
    match std::fs::canonicalize(&out) {
        Ok(canon) => {
            if canon.starts_with(root) {
                Some(canon)
            } else {
                None
            }
        }
        // The target may not exist yet (for example an upload destination).
        // In that case verify the lexical path does not contain parent jumps.
        Err(_) => {
            if out.components().any(|c| matches!(c, Component::ParentDir)) {
                None
            } else {
                Some(out)
            }
        }
    }
}

/// Convert an absolute path inside the root into a forward slash relative path.
pub fn relative_string(root: &Path, full: &Path) -> String {
    match full.strip_prefix(root) {
        Ok(rel) => rel
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => String::new(),
    }
}

/// Classify a file by extension into a coarse kind used by the UI.
pub fn classify(path: &Path, is_dir: bool) -> String {
    if is_dir {
        return "dir".to_string();
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tiff" | "tif" | "svg" | "ico" => {
            "image".to_string()
        }
        "mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "ogv" => "video".to_string(),
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" | "opus" => "audio".to_string(),
        "pdf" => "pdf".to_string(),
        "txt" | "md" | "log" | "csv" | "json" | "yaml" | "yml" | "toml" | "ini" | "xml" => {
            "text".to_string()
        }
        "rs" | "js" | "ts" | "py" | "go" | "c" | "cpp" | "h" | "java" | "rb" | "php" | "sh"
        | "html" | "css" | "sql" => "code".to_string(),
        "zip" | "tar" | "gz" | "bz2" | "7z" | "rar" | "xz" => "archive".to_string(),
        "doc" | "docx" | "odt" | "rtf" => "doc".to_string(),
        "xls" | "xlsx" | "ods" => "sheet".to_string(),
        "ppt" | "pptx" | "odp" => "slides".to_string(),
        _ => "other".to_string(),
    }
}

/// Recursively copy a file or directory tree to a new location.
pub fn copy_entry(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for item in std::fs::read_dir(src)? {
            let item = item?;
            copy_entry(&item.path(), &dst.join(item.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
    }
    Ok(())
}

/// Return true when a thumbnail can be produced for the given kind.
/// Only raster image formats are supported by the bundled decoder.
pub fn supports_thumb(kind: &str, path: &Path) -> bool {
    if kind != "image" {
        return false;
    }
    // The svg and ico formats are not raster decoded, so skip them.
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    !matches!(ext.as_str(), "svg" | "ico")
}

/// Read the metadata for a single path and build an Entry for it.
fn build_entry(root: &Path, full: &Path) -> Option<Entry> {
    let meta = std::fs::metadata(full).ok()?;
    let is_dir = meta.is_dir();
    let name = full.file_name()?.to_string_lossy().to_string();

    let modified = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let kind = classify(full, is_dir);
    let has_thumb = supports_thumb(&kind, full);

    Some(Entry {
        name,
        rel_path: relative_string(root, full),
        is_dir,
        size: if is_dir { 0 } else { meta.len() },
        modified,
        kind,
        has_thumb,
    })
}

/// List the direct children of a directory. Directories are sorted before
/// files and both groups are sorted case insensitively by name.
pub fn list_dir(root: &Path, dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();

    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let full = item.path();

        // Skip hidden dot files to keep the listing clean.
        if let Some(name) = full.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('.') {
                continue;
            }
        }

        if let Some(entry) = build_entry(root, &full) {
            entries.push(entry);
        }
    }

    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    Ok(entries)
}

/// Recursively search for entries whose name contains the query, case
/// insensitively. The walk is bounded in both depth and number of results
/// so a search on a huge tree stays responsive.
pub fn search(root: &Path, start: &Path, query: &str) -> Vec<Entry> {
    let needle = query.to_lowercase();
    let mut results = Vec::new();
    let max_results = 500usize;
    let max_depth = 12usize;

    let mut stack: Vec<(PathBuf, usize)> = vec![(start.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        if results.len() >= max_results || depth > max_depth {
            continue;
        }

        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };

        for item in read.flatten() {
            let full = item.path();

            if let Some(name) = full.file_name().and_then(|n| n.to_str()) {
                if name.starts_with('.') {
                    continue;
                }
                if name.to_lowercase().contains(&needle) {
                    if let Some(entry) = build_entry(root, &full) {
                        results.push(entry);
                    }
                }
            }

            if full.is_dir() {
                stack.push((full, depth + 1));
            }

            if results.len() >= max_results {
                break;
            }
        }
    }

    results.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    results
}
