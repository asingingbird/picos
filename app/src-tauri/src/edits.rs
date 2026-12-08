//! Edit mode (DESIGN.md §6.2): each opened image has a document of
//! operations, and each state of that document is shown through a
//! registered ID of its own, so the viewer, its renditions, and its tiles
//! work on edited images unchanged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use picos_core::edit::{self, Area, Document, Op};
use picos_core::render::{self, Decoded};
use serde::Serialize;
use tauri::State;

use crate::commands::{CommandError, OpenedImage};
use crate::registry::{Entry, Registry};

#[derive(Default)]
pub struct Edits {
    documents: Mutex<HashMap<u64, Edited>>,
    /// The file last decoded for an edited image, by source ID. Every
    /// change to a document renders from it instead of decoding again.
    source: Mutex<Option<(u64, Arc<Decoded>)>>,
}

/// One file's document, and the ID showing the operations in effect.
struct Edited {
    document: Document,
    shown: Option<u64>,
}

/// What the UI shows while editing: the image to display, and what undo
/// and redo can do.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditState {
    /// The file itself when no operation is in effect, else its edited
    /// version.
    pub image: OpenedImage,
    /// The operations in effect, oldest first.
    pub ops: Vec<Op>,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl Edits {
    /// The pixels `entry` shows: the file decoded, with its edits applied.
    pub fn decode(&self, entry: &Entry) -> picos_core::Result<Decoded> {
        if entry.ops.is_empty() {
            return render::decode_file(&entry.path);
        }
        let source = self.decoded_source(entry)?;
        Ok(Decoded {
            image: edit::apply(source.image.clone(), &entry.ops)?,
            icc_profile: source.icc_profile.clone(),
        })
    }

    fn decoded_source(&self, entry: &Entry) -> picos_core::Result<Arc<Decoded>> {
        // Held while decoding, so requests for the same file share one decode.
        let mut slot = lock(&self.source);
        if let Some((id, decoded)) = slot.as_ref()
            && *id == entry.source
        {
            return Ok(Arc::clone(decoded));
        }
        let decoded = Arc::new(render::decode_file(&entry.path)?);
        *slot = Some((entry.source, Arc::clone(&decoded)));
        Ok(decoded)
    }

    /// Runs `change` on the document of the file behind `id`, then reports
    /// its state. A change that fails leaves the document as it was.
    fn change(
        &self,
        id: u64,
        registry: &Registry,
        change: impl FnOnce(&mut Document) -> Result<bool, CommandError>,
    ) -> Result<EditState, CommandError> {
        let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
        let source = registry
            .get(entry.source)
            .ok_or(CommandError::UnknownImage(entry.source))?;
        let mut documents = lock(&self.documents);
        let edited = documents.entry(entry.source).or_insert_with(|| Edited {
            document: Document::new(source.info.width, source.info.height),
            shown: None,
        });
        if change(&mut edited.document)? {
            edited.shown = None;
        }

        let document = &edited.document;
        let image = if document.ops().is_empty() {
            OpenedImage::new(entry.source, &source)
        } else {
            let shown = *edited.shown.get_or_insert_with(|| {
                registry.register_edit(&source, Arc::from(document.ops()), document.size())
            });
            let shown_entry = registry
                .get(shown)
                .ok_or(CommandError::UnknownImage(shown))?;
            OpenedImage::new(shown, &shown_entry)
        };
        Ok(EditState {
            image,
            ops: document.ops().to_vec(),
            can_undo: document.can_undo(),
            can_redo: document.can_redo(),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The edit state of the image `id`, which may be the file or any of its
/// edited versions.
#[tauri::command]
pub fn edit_state(
    id: u64,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<EditState, CommandError> {
    edits.change(id, &registry, |_| Ok(false))
}

/// Adds `op` after the operations in effect.
#[tauri::command]
pub fn edit_push(
    id: u64,
    op: Op,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<EditState, CommandError> {
    edits.change(id, &registry, |document| {
        document.push(op)?;
        Ok(true)
    })
}

/// Applies the crop tool: straightens by `tenths` tenths of a degree, then
/// keeps `area` (fractions of the straightened image), held to `aspect`
/// when one is chosen. Both steps go in at once, or neither does; a step
/// that changes nothing is left out.
#[tauri::command]
pub fn edit_crop(
    id: u64,
    tenths: i16,
    area: Area,
    aspect: Option<(u32, u32)>,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<EditState, CommandError> {
    edits.change(id, &registry, |document| {
        crop(document, tenths, area, aspect)
    })
}

fn crop(
    document: &mut Document,
    tenths: i16,
    area: Area,
    aspect: Option<(u32, u32)>,
) -> Result<bool, CommandError> {
    let mut cropped = document.clone();
    if tenths != 0 {
        cropped.push(Op::Straighten { tenths })?;
    }
    let (width, height) = cropped.size();
    let crop = area.crop((width, height), aspect);
    if crop
        != (Op::Crop {
            x: 0,
            y: 0,
            width,
            height,
        })
    {
        cropped.push(crop)?;
    }
    let changed = cropped != *document;
    *document = cropped;
    Ok(changed)
}

#[tauri::command]
pub fn edit_undo(
    id: u64,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<EditState, CommandError> {
    edits.change(id, &registry, |document| Ok(document.undo()))
}

#[tauri::command]
pub fn edit_redo(
    id: u64,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<EditState, CommandError> {
    edits.change(id, &registry, |document| Ok(document.redo()))
}

/// Drops every operation, undone ones included.
#[tauri::command]
pub fn edit_revert(
    id: u64,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<EditState, CommandError> {
    edits.change(id, &registry, |document| {
        let changed = document.can_undo() || document.can_redo();
        document.clear();
        Ok(changed)
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use image::{Rgb, RgbImage};

    use super::*;

    const TURN: Op = Op::Rotate90 { turns: 1 };

    /// A registry holding a 4 × 2 PNG written to `dir`, and its ID.
    fn opened(dir: &Path) -> (Registry, u64) {
        let path = dir.join("wide.png");
        RgbImage::from_fn(4, 2, |x, y| Rgb([x as u8 * 60, y as u8 * 100, 0]))
            .save(&path)
            .unwrap();
        let registry = Registry::default();
        let id = registry.register(&path, picos_core::probe_file(&path).unwrap(), None);
        (registry, id)
    }

    fn push(op: Op) -> impl FnOnce(&mut Document) -> Result<bool, CommandError> {
        move |document| {
            document.push(op)?;
            Ok(true)
        }
    }

    #[test]
    fn each_state_of_a_document_shows_through_its_own_image() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let edits = Edits::default();
        let start = edits.change(id, &registry, |_| Ok(false)).unwrap();
        assert_eq!((start.image.id, start.ops.len()), (id, 0));
        assert!(start.image.webview_native && !start.can_undo);

        let turned = edits.change(id, &registry, push(TURN)).unwrap();
        assert_ne!(turned.image.id, id);
        assert_eq!((turned.image.info.width, turned.image.info.height), (2, 4));
        assert!(!turned.image.webview_native && turned.can_undo);
        // Asking again, also through the edited ID, shows the same image.
        let again = edits
            .change(turned.image.id, &registry, |_| Ok(false))
            .unwrap();
        assert_eq!(again.image.id, turned.image.id);

        let undone = edits
            .change(id, &registry, |document| Ok(document.undo()))
            .unwrap();
        assert_eq!((undone.image.id, undone.can_redo), (id, true));
        let redone = edits
            .change(id, &registry, |document| Ok(document.redo()))
            .unwrap();
        assert_eq!(redone.ops, [TURN]);
        assert_eq!((redone.image.info.width, redone.image.info.height), (2, 4));
    }

    #[test]
    fn edited_images_decode_with_their_edits() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let edits = Edits::default();
        let turned = edits.change(id, &registry, push(TURN)).unwrap();

        let pixels = edits
            .decode(&registry.get(turned.image.id).unwrap())
            .unwrap()
            .image
            .to_rgb8();
        assert_eq!(pixels.dimensions(), (2, 4));
        // Turned clockwise: the top-left pixel is now at the top right.
        assert_eq!(pixels.get_pixel(1, 0), &Rgb([0, 0, 0]));
        assert_eq!(pixels.get_pixel(0, 0), &Rgb([0, 100, 0]));
        let file = edits.decode(&registry.get(id).unwrap()).unwrap().image;
        assert_eq!((file.width(), file.height()), (4, 2));
    }

    #[test]
    fn refused_edits_and_unknown_images_change_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let edits = Edits::default();
        edits.change(id, &registry, push(TURN)).unwrap();

        // Turned, the image is 2 wide.
        let crop = Op::Crop {
            x: 0,
            y: 0,
            width: 3,
            height: 1,
        };
        let refused = edits.change(id, &registry, push(crop));
        assert!(
            matches!(
                refused,
                Err(CommandError::Core(picos_core::Error::InvalidEdit(_)))
            ),
            "{refused:?}"
        );
        let state = edits.change(id, &registry, |_| Ok(false)).unwrap();
        assert_eq!(state.ops, [TURN]);
        let unknown = edits.change(99, &registry, |_| Ok(false));
        assert!(
            matches!(unknown, Err(CommandError::UnknownImage(99))),
            "{unknown:?}"
        );
    }

    #[test]
    fn the_crop_tool_adds_its_steps_together_and_only_when_they_change_something() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let edits = Edits::default();
        let whole = Area {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        let left = Area {
            width: 0.5,
            ..whole
        };

        let unchanged = edits
            .change(id, &registry, |document| crop(document, 0, whole, None))
            .unwrap();
        assert!(unchanged.ops.is_empty() && !unchanged.can_undo);

        // Straightened 1°, the 4 × 2 image keeps 3 × 1; then its left half.
        let both = edits
            .change(id, &registry, |document| crop(document, 10, left, None))
            .unwrap();
        let left_half = Op::Crop {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
        };
        assert_eq!(both.ops, [Op::Straighten { tenths: 10 }, left_half]);
        assert_eq!((both.image.info.width, both.image.info.height), (2, 1));

        // Only a crop: no straightening goes in.
        let cropped = edits
            .change(id, &registry, |document| crop(document, 0, left, None))
            .unwrap();
        assert_eq!(cropped.ops.len(), 3);
        assert_eq!(
            cropped.ops[2],
            Op::Crop {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        );

        // Out of range: nothing goes in, not even the crop.
        let refused = edits.change(id, &registry, |document| crop(document, 900, left, None));
        assert!(refused.is_err(), "{refused:?}");
        let state = edits.change(id, &registry, |_| Ok(false)).unwrap();
        assert_eq!(state.ops, cropped.ops);
    }
}
