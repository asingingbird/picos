//! Listing the images in a folder in the order a person expects.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::{ImageFormat, Result};

/// The image files directly inside `dir`, in natural order ("2.jpg" before
/// "10.jpg"), ignoring case. Hidden files (names starting with `.`) and
/// directories are skipped. Files are matched by extension here; their
/// contents are checked when they are opened.
pub fn list_images(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut images: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_type()
                .is_ok_and(|kind| kind.is_file() || (kind.is_symlink() && entry.path().is_file()))
        })
        .map(|entry| entry.path())
        .filter(|path| is_listed(path))
        .collect();
    images.sort_by(|a, b| compare_names(a, b));
    Ok(images)
}

/// The images in the folder containing `file`, and the position of `file`
/// among them (`None` when `file` itself is not a listed image).
pub fn siblings(file: &Path) -> Result<(Vec<PathBuf>, Option<usize>)> {
    let dir = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let images = list_images(dir)?;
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
}
