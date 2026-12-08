//! Storage for pasted and dropped images.
//!
//! Images live under the data root's `assets/` directory, named by a hash of
//! their bytes so identical images are stored once and re-pasting the same
//! picture never duplicates the file. A note references an asset by a path
//! relative to the data root (`assets/<name>`), which the preview resolves back
//! to the file. Keeping the reference relative means the same Markdown works
//! whether the note is opened by this app or read as plain text.

use std::path::PathBuf;

use shared::{AppPaths, Result};

/// Image formats the app will store, with the extension it writes.
///
/// Limited to formats GPUI can render and that a pasted clipboard image, a
/// dropped file, or a browser download realistically produce.
const IMAGE_FORMATS: &[(&str, ImageKind)] = &[
    ("png", ImageKind::Png),
    ("jpg", ImageKind::Jpeg),
    ("jpeg", ImageKind::Jpeg),
    ("gif", ImageKind::Gif),
    ("webp", ImageKind::WebP),
    ("bmp", ImageKind::Bmp),
    ("svg", ImageKind::Svg),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageKind {
    Png,
    Jpeg,
    Gif,
    WebP,
    Bmp,
    Svg,
}

/// A stored image and the Markdown path that points at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAsset {
    /// Absolute path on disk, for diagnostics.
    pub path: PathBuf,
    /// Path written into the note, e.g. `assets/1a2b3c.png`.
    pub markdown_path: String,
}

/// Saves image `bytes` under `assets/`, returning the reference to write.
///
/// The file name is a hex hash of the bytes, so saving the same image twice is
/// idempotent. `ext_hint` picks the extension when the bytes do not identify
/// their own format (a clipboard image often arrives as bare PNG/JPEG bytes);
/// unknown formats are rejected rather than written as `.bin`.
pub fn save_image(paths: &AppPaths, bytes: &[u8], ext_hint: Option<&str>) -> Result<StoredAsset> {
    let kind = detect_format(bytes)
        .or_else(|| ext_hint.and_then(kind_from_extension))
        .ok_or(shared::Error::UnsupportedImage)?;

    let ext = extension_for(kind);
    let hash = fnv1a_hex(bytes);
    let name = format!("{hash}.{ext}");
    let path = paths.assets_dir().join(&name);

    // Only write when absent so repeated pastes are cheap and do not touch mtime.
    if !path.exists() {
        use shared::error::IoContext as _;
        std::fs::create_dir_all(paths.assets_dir()).at(paths.assets_dir())?;
        std::fs::write(&path, bytes).at(&path)?;
    }

    Ok(StoredAsset {
        path,
        markdown_path: format!("assets/{name}"),
    })
}

/// Copies a dropped file into `assets/`, returning the reference to write.
///
/// Reads the file, then stores it exactly like a pasted image so drops and
/// pastes share deduplication and naming. A file whose bytes are not a
/// supported image is rejected.
pub fn save_image_file(paths: &AppPaths, source: &std::path::Path) -> Result<StoredAsset> {
    use shared::error::IoContext as _;
    let bytes = std::fs::read(source).at(source)?;
    let ext_hint = source.extension().and_then(|e| e.to_str());
    save_image(paths, &bytes, ext_hint)
}

/// Resolves a note's `assets/<name>` reference back to an absolute path.
///
/// Returns `None` for references that are not under `assets/` (remote URLs, data
/// URLs, or arbitrary relative paths), so the caller falls back to the default
/// image handling.
pub fn resolve_asset(paths: &AppPaths, reference: &str) -> Option<PathBuf> {
    resolve_asset_at(&paths.root, reference)
}

/// Same as [`resolve_asset`] but rooted at a bare data directory, for callers
/// that only carry the root (the renderer plugin).
pub fn resolve_asset_at(root: &std::path::Path, reference: &str) -> Option<PathBuf> {
    let rest = reference.strip_prefix("assets/")?;
    // A nested or escaping path is not one we wrote; refuse it.
    if rest.is_empty() || rest.contains('/') || rest.contains("..") {
        return None;
    }
    Some(root.join("assets").join(rest))
}

/// Detects an image format from its magic bytes.
fn detect_format(bytes: &[u8]) -> Option<ImageKind> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageKind::Png);
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Some(ImageKind::Jpeg);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageKind::Gif);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageKind::WebP);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageKind::Bmp);
    }
    // SVG is text; look at the leading bytes for an XML/SVG signature.
    let head = &bytes[..bytes.len().min(256)];
    if let Ok(text) = std::str::from_utf8(head) {
        let text = text.trim_start();
        if text.starts_with("<svg") || text.starts_with("<?xml") {
            return Some(ImageKind::Svg);
        }
    }
    None
}

fn kind_from_extension(ext: &str) -> Option<ImageKind> {
    IMAGE_FORMATS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(ext))
        .map(|(_, kind)| *kind)
}

fn extension_for(kind: ImageKind) -> &'static str {
    match kind {
        ImageKind::Png => "png",
        ImageKind::Jpeg => "jpg",
        ImageKind::Gif => "gif",
        ImageKind::WebP => "webp",
        ImageKind::Bmp => "bmp",
        ImageKind::Svg => "svg",
    }
}

/// A stable 64-bit FNV-1a hash as 16 hex digits.
///
/// Small and dependency-free; collision odds in a personal note library are
/// negligible, and a collision would at worst reuse an identical-looking name.
fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000000000";
    const GIF: &[u8] = b"GIF89a000000";

    #[test]
    fn saves_by_content_hash_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path());

        let a = save_image(&paths, PNG, None).unwrap();
        assert_eq!(a.markdown_path, format!("assets/{}.png", fnv1a_hex(PNG)));
        assert!(a.path.exists());

        // Same bytes, same path, no second file.
        let b = save_image(&paths, PNG, None).unwrap();
        assert_eq!(a.markdown_path, b.markdown_path);

        let count = std::fs::read_dir(paths.assets_dir()).unwrap().count();
        assert_eq!(count, 1);
    }

    #[test]
    fn detects_format_from_magic_bytes_over_hint() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path());
        // A wrong hint still stores as GIF because the bytes are authoritative.
        let stored = save_image(&paths, GIF, Some("png")).unwrap();
        assert!(stored.markdown_path.ends_with(".gif"));
    }

    #[test]
    fn falls_back_to_extension_when_bytes_are_opaque() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path());
        // Simulated clipboard bytes with no recognizable signature.
        let stored = save_image(&paths, b"not a real image", Some("png")).unwrap();
        assert!(stored.markdown_path.ends_with(".png"));
    }

    #[test]
    fn rejects_unknown_formats() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path());
        assert!(save_image(&paths, b"junk", None).is_err());
        assert!(save_image(&paths, b"junk", Some("txt")).is_err());
    }

    #[test]
    fn resolves_only_plain_asset_references() {
        let paths = AppPaths::at("/data");
        assert_eq!(
            resolve_asset(&paths, "assets/abc.png"),
            Some(PathBuf::from("/data/assets/abc.png"))
        );
        assert_eq!(resolve_asset(&paths, "https://example.com/a.png"), None);
        assert_eq!(resolve_asset(&paths, "assets/../secret"), None);
        assert_eq!(resolve_asset(&paths, "assets/nested/a.png"), None);
        assert_eq!(resolve_asset(&paths, "other/a.png"), None);
    }

    #[test]
    fn save_image_file_reads_and_stores() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path());
        let src = dir.path().join("photo.png");
        std::fs::write(&src, PNG).unwrap();

        let stored = save_image_file(&paths, &src).unwrap();
        assert!(stored.markdown_path.ends_with(".png"));
        assert!(stored.path.exists());
    }
}
