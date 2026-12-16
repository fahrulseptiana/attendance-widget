//! Composition root: wires the real adapters into the app, then hands control
//! to eframe. Nothing else lives here.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod adapters;
mod app;
mod domain;
mod icons;
mod platform;
mod ports;
mod product;

use eframe::egui;

use adapters::json_config::JsonConfigStore;
use adapters::tray::SystemTray;
use app::{AttendanceApp, Launch};
use icons::Icon;
use ports::{Notifier, Tray};

#[cfg(target_os = "macos")]
use adapters::macos::opener::MacUrlOpener as SystemUrlOpener;
#[cfg(target_os = "windows")]
use adapters::shell_opener::ShellUrlOpener as SystemUrlOpener;

/// Starting height; the app resizes itself to fit its content afterwards.
const INITIAL_SIZE: [f32; 2] = [296.0, 240.0];

/// Keeps wgpu away from its OpenGL backend.
///
/// wgpu probes every compiled-in backend, and probing OpenGL initialises the
/// vendor GL ICD. On some drivers — an AMD machine in a remote session, for
/// instance — that fails with a modal `LoadLibrary failed with error 126` dialog
/// which blocks the widget before it has drawn anything. Direct3D 12, with the
/// WARP software rasteriser as a fallback, is the reliable Windows backend.
/// Setting `WGPU_BACKEND` explicitly still overrides this.
#[cfg(target_os = "windows")]
fn use_direct3d12_for_wgpu() {
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: called at the very start of `main`, before any thread exists.
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
}

fn main() -> eframe::Result {
    #[cfg(target_os = "windows")]
    use_direct3d12_for_wgpu();
    install_failure_logging();

    // A reminder action re-launches this executable with an `attendance:` argument.
    // Finish the action and exit, instead of opening a second widget.
    #[cfg(target_os = "windows")]
    if adapters::activation::handle(std::env::args().skip(1)) {
        return Ok(());
    }

    // Auto-start passes this flag: started by the user (shortcut, Start menu)
    // the widget should come to the front; started at logon it stays on the
    // desktop layer with everything else.
    let autostart = std::env::args().skip(1).any(|arg| arg == "--autostart");

    let store = JsonConfigStore::in_appdata().expect("cannot resolve the config directory");
    let opener = SystemUrlOpener::new();

    let viewport = egui::ViewportBuilder::default()
        .with_title(product::NAME)
        .with_inner_size(INITIAL_SIZE)
        .with_decorations(false)
        .with_resizable(false)
        // No taskbar button and no Alt-Tab entry: this is a desktop widget.
        .with_taskbar(false)
        // Do not steal focus from whatever the user is doing at logon.
        .with_active(false)
        .with_icon(egui::IconData {
            rgba: icons::rasterize(Icon::Clock, 64, icons::BRAND_COLOUR),
            width: 64,
            height: 64,
        });
    // macOS clips the corners with the view layer, so the window must not be
    // opaque. Windows deliberately stays opaque (DX12 surface alpha is not
    // reliable there) and uses a window region instead.
    #[cfg(target_os = "macos")]
    let viewport = viewport.with_transparent(true);

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let result = eframe::run_native(
        product::NAME,
        options,
        Box::new(move |cc| {
            // The palette is fixed, so pin the visuals regardless of the OS theme.
            cc.egui_ctx.set_theme(egui::Theme::Dark);

            // The tray icon must be built on this thread: its menu is driven by
            // the same message loop that drives the window.
            let repaint = cc.egui_ctx.clone();
            let tray = SystemTray::new(move || repaint.request_repaint())
                .map(|tray| Box::new(tray) as Box<dyn Tray>)
                .map_err(|err| eprintln!("{err}"))
                .ok();

            #[cfg(target_os = "windows")]
            let notifier = adapters::toast::ToastNotifier::new();
            #[cfg(target_os = "macos")]
            let notifier = adapters::macos::toast::MacNotifier::new(store.clone(), opener);
            let notifier = notifier
                .map(|notifier| Box::new(notifier) as Box<dyn Notifier>)
                .map_err(|err| eprintln!("{err}"))
                .ok();

            Ok(Box::new(
                AttendanceApp::new(opener, store, tray, notifier).launch(if autostart {
                    Launch::AutoStart
                } else {
                    Launch::Manual
                }),
            ))
        }),
    );

    log_startup_error(&result);
    result
}

/// Leaves a note next to the config when the window could not be created, since
/// a GUI-subsystem process has nowhere to print its error.
fn log_startup_error(result: &eframe::Result) {
    if let Err(err) = result {
        write_diagnostic(&format!("startup failed: {err}"));
    }
}

/// Panics from the graphics stack (wgpu validation, driver trouble) would
/// otherwise vanish: this process has no console.
fn install_failure_logging() {
    std::panic::set_hook(Box::new(|info| {
        write_diagnostic(&format!("panic: {info}"));
    }));
}

fn write_diagnostic(message: &str) {
    let Some(dir) = dirs::config_dir().map(|dir| dir.join("attendance-widget")) else {
        return;
    };

    let _ = std::fs::create_dir_all(&dir);
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let _ = std::fs::write(
        dir.join("startup-error.log"),
        format!("[{stamp}] {message}\n"),
    );
}
