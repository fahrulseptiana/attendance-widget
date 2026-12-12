//! Platform-specific window behaviour.
//!
//! The widget targets Windows only; [`windows`] is the sole implementation.

pub mod windows;

pub use windows::{WidgetWindow, WorkArea, set_hkcu_string, work_area};
