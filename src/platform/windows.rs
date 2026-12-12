//! Windows-specific window dressing that eframe/winit do not expose.
//!
//! Two properties turn the window into a desktop widget: no taskbar/Alt-Tab
//! entry, and a z-order that keeps it out of the way of real work.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateRoundRectRgn, DeleteObject, SetWindowRgn,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, GetForegroundWindow, GetWindowLongPtrW,
    HWND_BOTTOM, HWND_TOP, HWND_TOPMOST, SC_MINIMIZE, SIZE_MINIMIZED, SPI_GETWORKAREA, SW_RESTORE,
    SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, WM_SIZE, WM_SYSCOMMAND, WNDPROC, WS_BORDER, WS_CAPTION,
    WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE,
    WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};
use windows::core::HSTRING;

/// Style bits that make DWM draw a window frame around the widget.
///
/// `WS_CAPTION | WS_BORDER | WS_SYSMENU` is exactly what winit writes back on
/// every window-flag change (even for `with_decorations(false)`), and with those
/// bits set DWM paints a one-pixel light line along the top edge of the window.
/// Min/max boxes and the 3-D edge styles add to that frame, so all of them go.
const FRAMING_STYLE: isize = (WS_CAPTION.0
    | WS_SYSMENU.0
    | WS_THICKFRAME.0
    | WS_MINIMIZEBOX.0
    | WS_MAXIMIZEBOX.0
    | WS_BORDER.0
    | WS_DLGFRAME.0) as isize;

const FRAMING_EX_STYLE: isize =
    (WS_EX_WINDOWEDGE.0 | WS_EX_CLIENTEDGE.0 | WS_EX_STATICEDGE.0 | WS_EX_DLGMODALFRAME.0) as isize;

/// Usable area of the primary monitor (taskbar excluded), in points.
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

/// Reads the primary monitor's work area, so placement can be relative to the
/// screen instead of a fixed pixel offset.
pub fn work_area(pixels_per_point: f32) -> Option<WorkArea> {
    let mut rect = RECT::default();

    // SAFETY: `rect` is a valid, writable RECT for SPI_GETWORKAREA, and the call
    // neither retains the pointer nor requires a window handle.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;

    let scale = if pixels_per_point > 0.0 {
        pixels_per_point
    } else {
        1.0
    };

    Some(WorkArea {
        left: rect.left as f32 / scale,
        top: rect.top as f32 / scale,
        width: (rect.right - rect.left) as f32 / scale,
        height: (rect.bottom - rect.top) as f32 / scale,
    })
}

/// Window procedure that pins the widget to the desktop.
unsafe extern "system" fn widget_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // "Show Desktop", Win+D and similar all end up here.
        WM_SYSCOMMAND if (wparam.0 as u32) & 0xFFF0 == SC_MINIMIZE => {
            let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
            return LRESULT(0);
        }
        // Some shell paths minimise directly instead of asking first.
        WM_SIZE if wparam.0 as u32 == SIZE_MINIMIZED => {
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
            return LRESULT(0);
        }
        _ => {}
    }

    // SAFETY: the stored value is the procedure this one replaced.
    unsafe {
        let previous: WNDPROC = core::mem::transmute(ORIGINAL_WNDPROC.load(Ordering::Acquire));
        CallWindowProcW(previous, hwnd, message, wparam, lparam)
    }
}

/// Writes a `REG_SZ` value under `HKEY_CURRENT_USER`, creating the key if needed.
///
/// Used for the two registrations Windows needs from an unpackaged app: the
/// notification app id and the `attendance:` protocol handler.
pub fn set_hkcu_string(subkey: &str, name: &str, value: &str) -> Result<(), String> {
    // SAFETY: the key handle is closed on every path, and the value buffer is a
    // NUL-terminated UTF-16 string that outlives the call.
    unsafe {
        let mut key = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if status.is_err() {
            return Err(format!("cannot open HKCU\\{subkey}: {status:?}"));
        }

        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
        let status = RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);

        if status.is_err() {
            return Err(format!("cannot write {name}: {status:?}"));
        }
    }

    Ok(())
}

/// winit's window procedure, restored for every message we do not intercept.
static ORIGINAL_WNDPROC: AtomicIsize = AtomicIsize::new(0);

/// A live Win32 window owned by this process.
#[derive(Debug, Clone)]
pub struct WidgetWindow {
    hwnd: HWND,
    /// Client size and corner radius the window region was last built for, to
    /// avoid rebuilding it (and forcing a repaint) on every frame.
    clipped_shape: Cell<(i32, i32, i32)>,
}

impl WidgetWindow {
    /// Wraps eframe's window.
    ///
    /// Returns `None` when the platform is not Win32, which cannot happen on the
    /// supported target but keeps the call site free of `unwrap`.
    pub fn attach(window: &impl HasWindowHandle) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };

        let widget = Self {
            hwnd: HWND(handle.hwnd.get() as *mut core::ffi::c_void),
            clipped_shape: Cell::new((0, 0, 0)),
        };
        widget.refuse_minimize();
        Some(widget)
    }

    /// Makes the widget ignore "Show Desktop" and every other minimise request.
    ///
    /// The shell minimises the windows that are allowed to be minimised, which
    /// would leave the widget hidden behind the desktop. winit owns the window
    /// procedure and has no hook for this, so the procedure is chained and the
    /// few messages that matter are handled here.
    fn refuse_minimize(&self) {
        // SAFETY: replacing the window procedure of a live window owned by this
        // thread; every message we do not handle is forwarded to winit's.
        unsafe {
            let procedure: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                widget_proc;
            let previous = SetWindowLongPtrW(self.hwnd, GWLP_WNDPROC, procedure as usize as isize);
            ORIGINAL_WNDPROC.store(previous, Ordering::Release);
        }
    }

    /// Re-asserts the widget properties.
    ///
    /// Called every frame on purpose: winit rewrites the extended style whenever
    /// its window flags change (and `WS_EX_APPWINDOW` is part of what it writes),
    /// so a one-shot fix would silently be undone. Everything below is cheap and
    /// only touches the OS when something actually needs correcting.
    ///
    /// `corner_radius` is in physical pixels and shapes the window, so the widget
    /// does not need a per-pixel-transparent surface (which Direct3D 12 surfaces
    /// do not always offer).
    pub fn enforce(&self, always_on_top: bool, corner_radius: i32, keep_raised: bool) {
        self.ensure_widget_styles();
        self.ensure_window_shape(corner_radius);
        if !keep_raised {
            self.ensure_z_order(always_on_top);
        }
    }

    /// Shapes the window: the client area only, with rounded corners.
    ///
    /// Two birds: even with every framing style removed DWM still paints the
    /// window's one-pixel non-client strip in the system frame colour along the
    /// top edge, and an opaque window would show square corners. A region is the
    /// only reliable fix for both; it has to follow the window size, hence the
    /// cached shape.
    fn ensure_window_shape(&self, corner_radius: i32) {
        // SAFETY: all calls only read geometry of this live window and replace
        // its region; the region handle is owned by the window on success.
        unsafe {
            let mut client = RECT::default();
            if GetClientRect(self.hwnd, &mut client).is_err() {
                return;
            }

            let radius = corner_radius.max(0);
            let shape = (
                client.right - client.left,
                client.bottom - client.top,
                radius,
            );
            if shape.0 <= 0 || shape.1 <= 0 || self.clipped_shape.get() == shape {
                return;
            }

            let mut window = RECT::default();
            let mut origin = POINT { x: 0, y: 0 };
            if GetWindowRect(self.hwnd, &mut window).is_err()
                || !ClientToScreen(self.hwnd, &mut origin).as_bool()
            {
                return;
            }

            let left = origin.x - window.left;
            let top = origin.y - window.top;
            // The ellipse dimensions are the corner diameters.
            let region = CreateRoundRectRgn(
                left,
                top,
                left + shape.0 + 1,
                top + shape.1 + 1,
                radius * 2,
                radius * 2,
            );
            if region.is_invalid() {
                return;
            }

            if SetWindowRgn(self.hwnd, Some(region), true) == 0 {
                // The window did not take ownership, so the region is still ours.
                let _ = DeleteObject(region.into());
                return;
            }

            self.clipped_shape.set(shape);
        }
    }

    /// `WS_EX_TOOLWINDOW` without `WS_EX_APPWINDOW`: no taskbar button, no
    /// Alt-Tab entry. `ViewportBuilder::with_taskbar(false)` alone is not enough.
    ///
    /// All framing bits are stripped as well: they make DWM paint a light
    /// one-pixel border along the top of the window, and the caption they imply
    /// would also get a stray close button next to `WS_EX_TOOLWINDOW`.
    fn ensure_widget_styles(&self) {
        // SAFETY: the handle is a live top-level window of this process and all
        // flags below are documented Win32 style bits.
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let wanted_ex = ((ex & !FRAMING_EX_STYLE) & !(WS_EX_APPWINDOW.0 as isize))
                | WS_EX_TOOLWINDOW.0 as isize;

            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            let wanted_style = style & !FRAMING_STYLE;

            if ex == wanted_ex && style == wanted_style {
                return;
            }

            if style != wanted_style {
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, wanted_style);
            }
            if ex != wanted_ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, wanted_ex);
            }

            // Recompute the frame so the changes show now, not on the next show.
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }

    /// Brings the widget back in front of the user, used by the tray menu.
    ///
    /// The next `enforce` call will demote it again once it loses focus.
    pub fn bring_to_front(&self) {
        // SAFETY: as above; the window is shown, raised, and focused.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    fn ensure_z_order(&self, always_on_top: bool) {
        // SAFETY: as above; no resize or move is requested.
        unsafe {
            // Never demote a focused window: Settings is typed into, and dropping
            // behind another app mid-edit would steal the caret.
            if GetForegroundWindow() == self.hwnd {
                return;
            }

            let after = if always_on_top {
                HWND_TOPMOST
            } else {
                HWND_BOTTOM
            };
            let _ = SetWindowPos(
                self.hwnd,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
