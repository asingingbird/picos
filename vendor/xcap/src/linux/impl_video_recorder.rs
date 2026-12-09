// Modified for picos (see PICOS.md): the Wayland video recorder is removed,
// so recording on Wayland returns `XCapError::NotSupported`; X11 recording
// is unchanged.

use std::sync::mpsc::Receiver;

use crate::{XCapError, XCapResult, video_recorder::Frame};

use super::{impl_monitor::ImplMonitor, utils::wayland_detect, xorg_video_recorder::XorgVideoRecorder};

#[derive(Debug, Clone)]
pub enum ImplVideoRecorder {
    Xorg(XorgVideoRecorder),
}

impl ImplVideoRecorder {
    pub fn new(monitor: ImplMonitor) -> XCapResult<(Self, Receiver<Frame>)> {
        if wayland_detect() {
            Err(XCapError::NotSupported)
        } else {
            let (recorder, receiver) = XorgVideoRecorder::new(monitor)?;
            Ok((ImplVideoRecorder::Xorg(recorder), receiver))
        }
    }

    pub fn start(&self) -> XCapResult<()> {
        match self {
            ImplVideoRecorder::Xorg(recorder) => recorder.start(),
        }
    }

    pub fn stop(&self) -> XCapResult<()> {
        match self {
            ImplVideoRecorder::Xorg(recorder) => recorder.stop(),
        }
    }
}
