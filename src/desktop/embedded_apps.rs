//! Shared contract for graphical applications embedded in the Terminal Desktop surface.
//!
//! This module deliberately contains no OS windowing calls. Linux and macOS adapters
//! implement the same contract using their native window/surface APIs. A backend is
//! responsible for keeping the application's native window out of the host desktop,
//! capturing its rendered content, and forwarding input to the real application.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EmbeddedWindowId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelSize {
    pub width: u32,
    pub height: u32,
}

impl PixelSize {
    pub fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra8,
    Rgba8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedFrame {
    pub size: PixelSize,
    pub stride: usize,
    pub format: PixelFormat,
    /// Damage rectangles in frame-local pixel coordinates. An empty list means
    /// the complete frame should be considered damaged.
    pub damage: Vec<PixelRect>,
    /// Owned pixel data. Backends must keep this buffer valid for the lifetime
    /// of the returned frame; renderers may upload it after capture returns.
    pub pixels: Vec<u8>,
}

impl CapturedFrame {
    pub fn is_well_formed(&self) -> bool {
        if !self.size.is_valid() {
            return false;
        }
        let Some(required) = self.stride.checked_mul(self.size.height as usize) else {
            return false;
        };
        self.stride >= self.size.width as usize * 4 && self.pixels.len() >= required
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedAppSpec {
    pub app_id: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub environment: Vec<(String, String)>,
    pub initial_size: PixelSize,
    pub start_hidden_from_host: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedWindowInfo {
    pub id: EmbeddedWindowId,
    pub app_id: String,
    pub title: String,
    pub process_id: Option<u32>,
    pub size: PixelSize,
    pub visible: bool,
    pub focused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbeddedBackendEvent {
    WindowCreated(EmbeddedWindowInfo),
    WindowChanged(EmbeddedWindowInfo),
    WindowClosed(EmbeddedWindowId),
    FrameAvailable(EmbeddedWindowId),
    BackendError(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EmbeddedInput {
    PointerMoved { x: f64, y: f64 },
    PointerButton { button: PointerButton, pressed: bool },
    Scroll { delta_x: f64, delta_y: f64 },
    Key { keycode: u32, pressed: bool, modifiers: u32 },
    Text(String),
}

/// Platform adapter contract for truly embedded, interactive GUI applications.
///
/// Implementations must capture the application's actual rendered window and
/// forward input to that same native window. Merely launching an app, listing
/// its window, or showing a screenshot does not satisfy this interface.
pub trait EmbeddedAppBackend: fmt::Debug {
    fn backend_name(&self) -> &'static str;

    fn launch(&mut self, spec: &EmbeddedAppSpec) -> Result<EmbeddedWindowInfo, String>;

    fn poll_events(&mut self) -> Vec<EmbeddedBackendEvent>;

    fn capture_frame(&mut self, id: EmbeddedWindowId) -> Result<Option<CapturedFrame>, String>;

    fn resize(&mut self, id: EmbeddedWindowId, size: PixelSize) -> Result<(), String>;

    fn send_input(&mut self, id: EmbeddedWindowId, input: EmbeddedInput) -> Result<(), String>;

    fn focus(&mut self, id: EmbeddedWindowId) -> Result<(), String>;

    fn close(&mut self, id: EmbeddedWindowId) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_sized_frames() {
        let frame = CapturedFrame {
            size: PixelSize { width: 0, height: 10 },
            stride: 0,
            format: PixelFormat::Bgra8,
            damage: Vec::new(),
            pixels: Vec::new(),
        };
        assert!(!frame.is_well_formed());
    }

    #[test]
    fn validates_frame_buffer_length_and_stride() {
        let valid = CapturedFrame {
            size: PixelSize { width: 2, height: 2 },
            stride: 8,
            format: PixelFormat::Bgra8,
            damage: Vec::new(),
            pixels: vec![0; 16],
        };
        assert!(valid.is_well_formed());

        let short = CapturedFrame { pixels: vec![0; 15], ..valid.clone() };
        assert!(!short.is_well_formed());

        let narrow_stride = CapturedFrame { stride: 4, ..valid };
        assert!(!narrow_stride.is_well_formed());
    }

    #[test]
    fn rejects_overflowing_frame_buffer_sizes() {
        let frame = CapturedFrame {
            size: PixelSize { width: 1, height: u32::MAX },
            stride: usize::MAX,
            format: PixelFormat::Rgba8,
            damage: Vec::new(),
            pixels: Vec::new(),
        };
        assert!(!frame.is_well_formed());
    }
}
