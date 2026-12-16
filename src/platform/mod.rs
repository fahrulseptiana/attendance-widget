//! Platform-specific window behaviour.
//!
//! The widget targets Windows and macOS. Each backend exposes the same small
//! API so the UI stays platform-neutral.

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
compile_error!("Attendance supports Windows and macOS only");

/// Usable area of the primary monitor (taskbar/Dock excluded), in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl WorkArea {
    pub fn right(self) -> f32 {
        self.left + self.width
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::{WidgetWindow, work_area};
#[cfg(target_os = "windows")]
pub use windows::{WidgetWindow, set_hkcu_string, work_area};
