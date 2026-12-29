//! Edit mode (DESIGN.md §6.2): each opened image has a document of
//! operations, and each state of that document is shown through a
//! registered ID of its own, so the viewer, its renditions, and its tiles
//! work on edited images unchanged.
//!
//! Tools that change pixels over the whole image (the light adjustments,
//! DESIGN.md §6.10) preview their operation through `edit_preview`, on a
//! copy of the state fitted to the screen.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use picos_core::edit::{self, Area, Document, Filter, Op};
use picos_core::render::{self, Decoded};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::commands::{CommandError, OpenedImage};
use crate::registry::{Entry, Registry};

#[derive(Default)]
pub struct Edits {
    documents: Mutex<HashMap<u64, Edited>>,
    /// The file last decoded for an edited image, by source ID. Every
    /// change to a document renders from it instead of decoding again.
    source: Mutex<Option<(u64, Arc<Decoded>)>>,
    /// What the open tool previews on (`edit_preview`).
    preview: Mutex<Option<Preview>>,
}

/// One file's document, and the ID showing the operations in effect.
struct Edited {
    document: Document,
    shown: Option<u64>,
}

/// Maximum transient preview IDs retained in [`Registry`] at once so rapid
/// slider drags never leak unbounded entries while leaving in-flight frames valid.
const MAX_PREVIEW_IDS: usize = 4;

/// An edit state fitted to the screen, the proxy a tool's previews apply
/// their operation to, and the last of those previews. It stays until a
/// preview of another state replaces it, as the decoded source does.
struct Preview {
    source: u64,
    /// The proxy's operations: the state's, then the fit to the screen.
    ops: Arc<[Op]>,
    proxy: Arc<Decoded>,
    /// The operations of the last preview, as registered, and its pixels.
    latest: Option<(Arc<[Op]>, Arc<Decoded>)>,
    /// Recently minted transient preview IDs, oldest first, for eviction.
    ids: VecDeque<u64>,
}

impl Preview {
    /// Whether `entry`'s operations are the proxy's and then more: a
    /// preview made from it, whose pixels the proxy gives cheaply.
    fn continued_by(&self, entry: &Entry) -> bool {
        entry.source == self.source
            && entry.ops.len() > self.ops.len()
            && entry.ops.starts_with(&self.ops)
    }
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
        if let Some(previewed) = self.previewed(entry) {
            return previewed;
        }
        let source = self.decoded_source(entry)?;
        Ok(Decoded {
            image: edit::apply(source.image.clone(), &entry.ops)?,
            icc_profile: source.icc_profile.clone(),
        })
    }

    /// Whether `entry` is a preview of the open tool. Each is shown once,
    /// so the protocol does not cache its renditions, which would only
    /// push out ones shown again.
    pub fn is_preview(&self, entry: &Entry) -> bool {
        entry.is_preview
    }

    /// `entry`'s pixels made from the preview proxy, when it is a preview:
    /// the last one as it was made, an earlier one by applying its
    /// operation to the proxy again. These are exactly what decoding the
    /// file and applying every operation would give, only sooner.
    fn previewed(&self, entry: &Entry) -> Option<picos_core::Result<Decoded>> {
        let (proxy, start) = {
            let slot = lock(&self.preview);
            let preview = slot
                .as_ref()
                .filter(|preview| preview.continued_by(entry))?;
            if let Some((ops, decoded)) = &preview.latest
                && Arc::ptr_eq(ops, &entry.ops)
            {
                return Some(Ok(Decoded::clone(decoded)));
            }
            (Arc::clone(&preview.proxy), preview.ops.len())
        };
        Some(
            edit::apply(proxy.image.clone(), &entry.ops[start..]).map(|image| Decoded {
                image,
                icc_profile: proxy.icc_profile.clone(),
            }),
        )
    }

    /// Applies `op` to what `entry` shows, on a copy fitted inside
    /// `max_side` × `max_side` pixels, and registers the result.
    fn preview(
        &self,
        entry: &Entry,
        op: Op,
        max_side: u32,
        registry: &Registry,
    ) -> Result<OpenedImage, CommandError> {
        let (width, height) = (entry.info.width, entry.info.height);
        let side = max_side.max(1);
        let fitted = render::fit_within(width, height, side, side);
        // Refused before any pixels are made.
        op.output_size(fitted)?;
        let mut ops = entry.ops.to_vec();
        if fitted != (width, height) {
            ops.push(Op::Resize {
                width: fitted.0,
                height: fitted.1,
                filter: Filter::Lanczos3,
            });
        }
        let proxy = self.proxy(entry, &ops, registry)?;
        let image = edit::apply(proxy.image.clone(), std::slice::from_ref(&op))?;
        let size = (image.width(), image.height());
        ops.push(op);
        let ops: Arc<[Op]> = ops.into();
        let id = registry.register_preview(entry, Arc::clone(&ops), size);
        let decoded = Arc::new(Decoded {
            image,
            icc_profile: proxy.icc_profile.clone(),
        });
        let mut evicted = Vec::new();
        if let Some(preview) = lock(&self.preview).as_mut()
            && Arc::ptr_eq(&preview.proxy, &proxy)
        {
            preview.latest = Some((ops, decoded));
            preview.ids.push_back(id);
            while preview.ids.len() > MAX_PREVIEW_IDS {
                if let Some(old) = preview.ids.pop_front() {
                    evicted.push(old);
                }
            }
        }
        for old in evicted {
            registry.remove(old);
        }
        let shown = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
        Ok(OpenedImage::new(id, &shown))
    }

    /// `ops` applied to `entry`'s file: the proxy for previews, made once
    /// per edit state and screen size.
    fn proxy(
        &self,
        entry: &Entry,
        ops: &[Op],
        registry: &Registry,
    ) -> picos_core::Result<Arc<Decoded>> {
        // Held while rendering, so the first previews of a tool share one.
        let mut slot = lock(&self.preview);
        if let Some(preview) = slot.as_ref()
            && preview.source == entry.source
            && *preview.ops == *ops
        {
            return Ok(Arc::clone(&preview.proxy));
        }
        // The old proxy's memory and transient registry IDs go before the new one is made.
        if let Some(old) = slot.take() {
            for id in old.ids {
                registry.remove(id);
            }
        }
        let source = self.decoded_source(entry)?;
        let proxy = Arc::new(Decoded {
            image: edit::apply(source.image.clone(), ops)?,
            icc_profile: source.icc_profile.clone(),
        });
        *slot = Some(Preview {
            source: entry.source,
            ops: ops.into(),
            proxy: Arc::clone(&proxy),
            latest: None,
            ids: VecDeque::new(),
        });
        Ok(proxy)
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

/// What `op` would do to the image `id` (a file or an edited version),
/// for a tool that previews before it applies (DESIGN.md §6.10, "Light
/// adjustments"): `op` applied to a proxy, the image fitted inside
/// `max_side` × `max_side` pixels with the resize code `Op::Resize` uses,
/// registered as an image of its own for `picos://`. The proxy is made
/// once per state, so later previews only apply `op`.
///
/// The preview matches the export because it is the same function with
/// the same parameters (`picos_core::edit::apply`), on the same pixels
/// scaled down first; only the resampling of the proxy differs. That
/// suits operations whose parameters do not depend on the image's size
/// in pixels. The UI sends one request at a time and only the newest
/// waiting one, so a dragged slider never queues stale previews.
#[tauri::command]
pub async fn edit_preview<R: Runtime>(
    id: u64,
    op: Op,
    max_side: u32,
    app: AppHandle<R>,
) -> Result<OpenedImage, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let registry = app.state::<Registry>();
        let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
        app.state::<Edits>()
            .preview(&entry, op, max_side, &registry)
    })
    .await?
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
    use picos_core::adjust::Adjustments;

    use super::*;

    const TURN: Op = Op::Rotate90 { turns: 1 };

    /// A registry holding a 4 × 2 PNG written to `dir`, and its ID.
    fn opened(dir: &Path) -> (Registry, u64) {
        let path = dir.join("wide.png");
        RgbImage::from_fn(4, 2, |x, y| Rgb([x as u8 * 60, y as u8 * 100, 0]))
            .save(&path)
            .unwrap();
        let registry = Registry::default();
        let id = registry.register(&path, picos_core::probe_file(&path).unwrap(), None, None);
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

    /// A registry holding a 480 × 320 PNG with gradients and a fine
    /// ripple, as in a photo, and its ID.
    fn photo(dir: &Path) -> (Registry, u64) {
        let path = dir.join("photo.png");
        RgbImage::from_fn(480, 320, |x, y| {
            let ripple = 30.0 * (f64::from(x + y) / 7.0).sin();
            let channel = |base: f64| (base + ripple).clamp(0.0, 255.0) as u8;
            Rgb([
                channel(f64::from(x) / 2.0 + 10.0),
                channel(f64::from(y) / 1.5 + 20.0),
                channel(f64::from(x + y) / 4.0 + 30.0),
            ])
        })
        .save(&path)
        .unwrap();
        let registry = Registry::default();
        let id = registry.register(&path, picos_core::probe_file(&path).unwrap(), None, None);
        (registry, id)
    }

    fn adjust(exposure: i16) -> Op {
        Op::Adjust(Adjustments {
            exposure,
            contrast: 30,
            saturation: 20,
            temperature: 40,
            tint: -10,
        })
    }

    /// How far apart two images of the same size are, on average per sample.
    fn mean_difference(a: &RgbImage, b: &RgbImage) -> f64 {
        let total: f64 = a
            .as_raw()
            .iter()
            .zip(b.as_raw())
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum();
        total / a.as_raw().len() as f64
    }

    #[test]
    fn previews_show_on_a_screen_sized_copy_what_export_writes() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = photo(dir.path());
        let edits = Edits::default();
        let turned = edits.change(id, &registry, push(TURN)).unwrap();
        let state = registry.get(turned.image.id).unwrap();
        let proxy = || Arc::clone(&lock(&edits.preview).as_ref().unwrap().proxy);

        // Turned, the photo is 320 × 480; fitted inside 120 × 120, 80 × 120.
        let brighter = edits.preview(&state, adjust(60), 120, &registry).unwrap();
        assert_eq!((brighter.info.width, brighter.info.height), (80, 120));
        let first_proxy = proxy();
        let darker = edits.preview(&state, adjust(-60), 120, &registry).unwrap();
        assert_ne!(darker.id, brighter.id);
        // The proxy was made once; the second preview only applied its operation.
        assert!(Arc::ptr_eq(&first_proxy, &proxy()));
        assert!(edits.is_preview(&registry.get(darker.id).unwrap()));
        assert!(!edits.is_preview(&state));

        // The earlier preview is made again from the proxy when asked for.
        let pixels = |id: u64| {
            let entry = registry.get(id).unwrap();
            edits.decode(&entry).unwrap().image.to_rgb8()
        };
        let previewed = pixels(brighter.id);
        assert_eq!(previewed.dimensions(), (80, 120));

        // Applied, exported at full size, and scaled down, it looks the same.
        let applied = edits.change(id, &registry, push(adjust(60))).unwrap();
        let full = edits
            .decode(&registry.get(applied.image.id).unwrap())
            .unwrap()
            .image;
        assert_eq!((full.width(), full.height()), (320, 480));
        let fit = Op::Resize {
            width: 80,
            height: 120,
            filter: Filter::Lanczos3,
        };
        let exported = edit::apply(full, &[fit]).unwrap().to_rgb8();
        let difference = mean_difference(&exported, &previewed);
        assert!(difference < 1.0, "{difference}");
        // The comparison tells previews apart: the darker one is far off.
        let other = mean_difference(&exported, &pixels(darker.id));
        assert!(other > 20.0, "{other}");
    }

    #[test]
    fn refused_previews_make_no_proxy() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = photo(dir.path());
        let edits = Edits::default();
        let file = registry.get(id).unwrap();
        let nothing = Op::Adjust(Adjustments::default());
        let refused = edits.preview(&file, nothing, 120, &registry);
        assert!(
            matches!(
                refused,
                Err(CommandError::Core(picos_core::Error::InvalidEdit(_)))
            ),
            "{refused:?}"
        );
        assert!(lock(&edits.preview).is_none());
    }

    #[test]
    fn committed_edit_on_screen_sized_image_is_not_classified_as_preview_and_old_previews_evict() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = photo(dir.path());
        let edits = Edits::default();
        let file = registry.get(id).unwrap();

        // Preview on a canvas larger than the 480x320 photo (no Resize op added to proxy).
        let mut preview_ids = Vec::new();
        for step in 1..=6 {
            let preview = edits
                .preview(&file, adjust(step * 5), 1000, &registry)
                .unwrap();
            preview_ids.push(preview.id);
        }
        // Oldest preview entries beyond `MAX_PREVIEW_IDS` are evicted from Registry.
        assert!(registry.get(preview_ids[0]).is_none());
        assert!(registry.get(preview_ids[1]).is_none());
        assert!(registry.get(*preview_ids.last().unwrap()).is_some());

        // A committed edit with the same op on the small image must NOT be marked preview.
        let committed = edits.change(id, &registry, push(adjust(30))).unwrap();
        assert!(!edits.is_preview(&registry.get(committed.image.id).unwrap()));
    }
}
