//! macOS window dressing that eframe/winit do not expose.
//!
//! Mirrors the Windows backend: no Dock/menu-bar presence, a desktop-layer
//! window that stays behind normal windows across Spaces, and a rounded shape
//! without changing what the UI draws.

use std::cell::Cell;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColor, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior,
};
use objc2_core_graphics::{CGDisplayBounds, CGMainDisplayID};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::WorkArea;

/// Below normal windows, above desktop icons: the macOS equivalent of `HWND_BOTTOM`.
const DESKTOP_LEVEL: isize = -1;
const NORMAL_LEVEL: isize = 0;
/// `NSFloatingWindowLevel`: the equivalent of `HWND_TOPMOST`.
const FLOATING_LEVEL: isize = 3;

/// Reads the primary display's visible frame (menu bar and Dock excluded).
///
/// `NSScreen.visibleFrame` is in points with a bottom-left origin; winit/egui
/// use points with a top-left origin relative to the primary display, so the Y
/// axis is flipped the same way winit does.
pub fn work_area(_pixels_per_point: f32) -> Option<WorkArea> {
    let mtm = MainThreadMarker::new()?;
    let main_id = CGMainDisplayID();
    let screens = NSScreen::screens(mtm);
    let screen = screens
        .to_vec()
        .into_iter()
        .find(|screen| screen.CGDirectDisplayID() == main_id)?;

    let frame = screen.visibleFrame();
    let main_height = CGDisplayBounds(main_id).size.height;
    let top = main_height - (frame.origin.y + frame.size.height);

    Some(WorkArea {
        left: frame.origin.x as f32,
        top: top as f32,
        width: frame.size.width as f32,
        height: frame.size.height as f32,
    })
}

/// A live AppKit window owned by this process.
pub struct WidgetWindow {
    window: Retained<NSWindow>,
    view: Retained<NSView>,
    always_on_top: Cell<bool>,
}

impl WidgetWindow {
    /// Wraps eframe's window.
    pub fn attach(window: &impl HasWindowHandle) -> Option<Self> {
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let mtm = MainThreadMarker::new()?;

        // SAFETY: the raw window handle is a live NSView on the main thread.
        let ns_view: &NSView = unsafe { &*(handle.ns_view.as_ptr().cast::<NSView>()) };
        let ns_window = ns_view.window()?;
        let view = ns_window.contentView()?;

        // An unpackaged/dev binary starts as a regular app; match LSUIElement.
        let app = NSApplication::sharedApplication(mtm);
        if app.activationPolicy() != NSApplicationActivationPolicy::Accessory {
            let _ = app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }

        let widget = Self {
            window: ns_window,
            view,
            always_on_top: Cell::new(false),
        };
        widget.configure_window();
        Some(widget)
    }

    fn configure_window(&self) {
        // The corners are clipped by the view's layer; the window itself has
        // to be transparent so the desktop shows through outside the radius.
        self.window.setOpaque(false);
        self.window.setBackgroundColor(Some(&NSColor::clearColor()));
        self.window.setHasShadow(false);
        self.window.setHidesOnDeactivate(false);

        let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle;
        if self.window.collectionBehavior() != behavior {
            self.window.setCollectionBehavior(behavior);
        }
        self.window.setLevel(DESKTOP_LEVEL);
    }

    /// Re-asserts the widget properties.
    ///
    /// `corner_radius` arrives in physical pixels (like the Windows region) and
    /// is converted to points for Core Animation.
    pub fn enforce(&self, always_on_top: bool, corner_radius: i32, keep_raised: bool) {
        self.always_on_top.set(always_on_top);
        self.ensure_shape(corner_radius);

        // Never demote a focused window: Settings is typed into, and dropping
        // behind another app mid-edit would steal the caret.
        if !keep_raised && !self.window.isKeyWindow() {
            let wanted = if always_on_top {
                FLOATING_LEVEL
            } else {
                DESKTOP_LEVEL
            };
            if self.window.level() != wanted {
                self.window.setLevel(wanted);
            }
        }
    }

    fn ensure_shape(&self, corner_radius: i32) {
        let scale = match self.window.backingScaleFactor() {
            scale if scale > 0.0 => scale,
            _ => 1.0,
        };
        let radius = f64::from(corner_radius.max(0)) / scale;

        if !self.view.wantsLayer() {
            self.view.setWantsLayer(true);
        }
        let Some(layer) = self.view.layer() else {
            return;
        };
        if (layer.cornerRadius() - radius).abs() > 0.01 {
            layer.setCornerRadius(radius);
        }
        if !layer.masksToBounds() {
            layer.setMasksToBounds(true);
        }
    }

    /// Brings the widget back in front of the user, used by the tray menu and
    /// the manual-launch raise window.
    pub fn bring_to_front(&self) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };

        let level = if self.always_on_top.get() {
            FLOATING_LEVEL
        } else {
            NORMAL_LEVEL
        };
        if self.window.level() != level {
            self.window.setLevel(level);
        }

        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.window.makeKeyAndOrderFront(None);
    }
}
