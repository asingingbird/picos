//! Listing the images in a folder in the order a person expects.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{ImageFormat, Result, VideoFormat, motion};

/// The image and video files directly inside `dir`, in natural order
/// ("2.jpg" before "10.jpg"), ignoring case. Hidden files (names starting
/// with `.`) and directories are skipped. Live Photo companion `.mov` files
/// paired with a same-stem JPEG/HEIF sibling are excluded so they are not
/// listed twice. Files are matched by extension here; their contents are
/// checked when they are opened.
pub fn list_images(dir: &Path) -> Result<Vec<PathBuf>> {
    list_images_with_filter(dir, |_| true)
}

/// Like [`list_images`], consulting `allow_sidecar` before probing any
/// companion `.mov` file so callers can enforce access boundaries (e.g.
/// `PathGrants`). Unallowed `.mov` files are neither read nor hidden.
pub fn list_images_with_filter(
    dir: &Path,
    allow_sidecar: impl Fn(&Path) -> bool,
) -> Result<Vec<PathBuf>> {
    let candidates: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_type()
                .is_ok_and(|kind| kind.is_file() || (kind.is_symlink() && entry.path().is_file()))
        })
        .map(|entry| entry.path())
        .filter(|path| is_listed(path))
        .collect();

    // Map lowercase stems to all matching JPEG/HEIF stills for deterministic Live Photo suppression.
    let mut stills: HashMap<String, Vec<(PathBuf, ImageFormat)>> = HashMap::new();
    for path in &candidates {
        if let Some(fmt @ (ImageFormat::Jpeg | ImageFormat::Heif)) = ImageFormat::from_path(path)
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            stills
                .entry(stem.to_ascii_lowercase())
                .or_default()
                .push((path.clone(), fmt));
        }
    }
    for group in stills.values_mut() {
        group.sort_by(|a, b| compare_names(&a.0, &b.0));
    }

    let mut images: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|path| {
            if ImageFormat::from_path(path) == Some(ImageFormat::Video(VideoFormat::Mov))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && let Some(group) = stills.get(&stem.to_ascii_lowercase())
                && allow_sidecar(path)
                && group.iter().any(|(still_path, still_fmt)| {
                    motion::is_paired_sidecar(path, still_path, *still_fmt)
                })
            {
                return false;
            }
            true
        })
        .collect();
    images.sort_by(|a, b| compare_names(a, b));
    Ok(images)
}

/// The images in the folder containing `file`, and the position of `file`
/// among them (`None` when `file` itself is not a listed image).
pub fn siblings(file: &Path) -> Result<(Vec<PathBuf>, Option<usize>)> {
    siblings_with_filter(file, |_| true)
}

/// Like [`siblings`], consulting `allow_sidecar` before probing companion `.mov` files.
pub fn siblings_with_filter(
    file: &Path,
    allow_sidecar: impl Fn(&Path) -> bool,
) -> Result<(Vec<PathBuf>, Option<usize>)> {
    let dir = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let images = list_images_with_filter(dir, allow_sidecar)?;
    let index = images.iter().position(|path| {
        path == file || (file.file_name().is_some() && path.file_name() == file.file_name())
    });
    Ok((images, index))
}

/// The file to show when the user opens `path` from outside the app: `path`
/// itself, or the first image of a folder. `None` means the folder has no
/// image picos can open.
pub fn open_target(path: &Path) -> Result<Option<PathBuf>> {
    if path.is_dir() {
        Ok(list_images(path)?.into_iter().next())
    } else {
        Ok(Some(path.to_owned()))
    }
}

fn is_listed(path: &Path) -> bool {
    let hidden = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_none_or(|name| name.starts_with('.'));
    !hidden && ImageFormat::from_path(path).is_some()
}

fn compare_names(a: &Path, b: &Path) -> Ordering {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let (a, b) = (name(a), name(b));
    natord::compare_ignore_case(&a, &b).then_with(|| a.cmp(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn lists_images_in_natural_order_and_skips_others() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "IMG_10.jpg",
            "img_2.PNG",
            "IMG_1.jpeg",
            ".hidden.png",
            "notes.txt",
            "scan.tiff",
        ] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        std::fs::create_dir(dir.path().join("folder.png")).unwrap();

        let listed = list_images(dir.path()).unwrap();
        assert_eq!(
            names(&listed),
            ["IMG_1.jpeg", "img_2.PNG", "IMG_10.jpg", "scan.tiff"]
        );
    }

    #[test]
    fn siblings_reports_the_files_position() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.png", "b.png", "c.png"] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        let (images, index) = siblings(&dir.path().join("b.png")).unwrap();
        assert_eq!(images.len(), 3);
        assert_eq!(index, Some(1));

        let (_, index) = siblings(&dir.path().join("missing.png")).unwrap();
        assert_eq!(index, None);
    }

    #[test]
    fn open_target_picks_the_first_image_of_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b10.png", "b2.png", "notes.txt"] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        assert_eq!(
            open_target(dir.path()).unwrap(),
            Some(dir.path().join("b2.png"))
        );

        let file = dir.path().join("b10.png");
        assert_eq!(open_target(&file).unwrap(), Some(file));

        let empty = tempfile::tempdir().unwrap();
        assert_eq!(open_target(empty.path()).unwrap(), None);
    }

    #[test]
    fn lists_standalone_videos_and_hides_live_photo_sidecars() {
        fn make_mov(duration_secs: u32) -> Vec<u8> {
            fn box_bytes(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
                let mut out = Vec::with_capacity(8 + body.len());
                out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
                out.extend_from_slice(kind);
                out.extend_from_slice(body);
                out
            }
            let ftyp = box_bytes(b"ftyp", b"qt  \0\0\0\0qt  ");
            let mut mvhd = vec![0u8; 96];
            mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
            mvhd[16..20].copy_from_slice(&(duration_secs * 1000).to_be_bytes());
            let moov = box_bytes(b"moov", &box_bytes(b"mvhd", &mvhd));
            [ftyp, moov].concat()
        }

        let dir = tempfile::tempdir().unwrap();
        // Standalone videos must be listed.
        std::fs::write(dir.path().join("clip.mp4"), b"").unwrap();
        std::fs::write(dir.path().join("movie.mov"), make_mov(3)).unwrap();
        std::fs::write(dir.path().join("web.webm"), b"").unwrap();
        // Live Photo pair: short .MOV should be hidden.
        std::fs::write(dir.path().join("IMG_1001.jpg"), b"").unwrap();
        std::fs::write(dir.path().join("IMG_1001.MOV"), make_mov(2)).unwrap();
        // Unrelated long .MOV with same stem must stay listed.
        std::fs::write(dir.path().join("IMG_2002.jpg"), b"").unwrap();
        std::fs::write(dir.path().join("IMG_2002.MOV"), make_mov(60)).unwrap();

        let listed = list_images(dir.path()).unwrap();
        assert_eq!(
            names(&listed),
            [
                "clip.mp4",
                "IMG_1001.jpg",
                "IMG_2002.jpg",
                "IMG_2002.MOV",
                "movie.mov",
                "web.webm"
            ]
        );

        // Sidecar filter prevents hiding (and probing) disallowed `.MOV` files.
        let filtered = list_images_with_filter(dir.path(), |p| {
            p.file_name().and_then(|n| n.to_str()) != Some("IMG_1001.MOV")
        })
        .unwrap();
        assert_eq!(
            names(&filtered),
            [
                "clip.mp4",
                "IMG_1001.jpg",
                "IMG_1001.MOV",
                "IMG_2002.jpg",
                "IMG_2002.MOV",
                "movie.mov",
                "web.webm"
            ]
        );
    }
}
