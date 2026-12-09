// Modified for picos (see PICOS.md): the Wayland video recorder
// (`wayland_video_recorder`), the only user of PipeWire, is removed.
mod capture;
pub mod utils;
mod wayland_capture;
pub mod xorg_capture;
mod xorg_video_recorder;

pub mod impl_monitor;
pub mod impl_video_recorder;
pub mod impl_window;
