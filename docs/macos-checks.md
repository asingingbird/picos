# Checks waiting for a Mac

Work done on the Windows development PC that only a Mac can confirm. When an
item is done, delete it here; delete this file when it is empty. The checks
from `110021f` were run on 2026-12-07; their results are in
[p1.md](perf/p1.md#macos-2026-12-07).

## Needs a person at the Mac

The pinch and the two-finger scroll were checked with events posted through
the system's event tap, which take the same AppKit and WebKit path as a
trackpad's, but not with a physical trackpad.

| Check | Expected |
|---|---|
| Pinch on the trackpad over an image | Zooms smoothly around the fingers, at the speed of the fingers |
| Two-finger scroll on the trackpad | Today this **zooms**, as the mouse wheel does. Decide whether it should pan instead, as in Preview (DESIGN.md §6.1, item 5, "[to decide]") |

Record in ROADMAP.md, P1, the "Zoom modes" item.

## Not for this Mac

- picos on **macOS 11**: needs a Mac running macOS 11 (this one runs 27.2,
  and Apple Silicon cannot run macOS 11 in a virtual machine).
- The **R1 gate** and the custom caption buttons on Linux: need a native
  Linux install with NVIDIA's driver.
