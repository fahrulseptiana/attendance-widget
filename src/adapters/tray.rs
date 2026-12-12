//! [`Tray`] backed by the Windows notification area.

use std::sync::mpsc::{self, Receiver};
use std::thread;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon as TrayImage, TrayIcon, TrayIconBuilder};

use crate::icons::{self, Icon};
use crate::ports::{Tray, TrayCommand, TrayError};

const TRAY_SIZE: u32 = 32;

const OPEN_ID: &str = "open";
const EXIT_ID: &str = "exit";

pub struct WinTray {
    /// Dropping this removes the icon from the notification area.
    _icon: TrayIcon,
    commands: Receiver<TrayCommand>,
}

impl WinTray {
    /// Must be called on the thread that runs the window event loop, because the
    /// icon is backed by a window owned by that thread.
    ///
    /// `wake` is called when a menu item is chosen, so the UI can react at once
    /// instead of on its next one-second tick.
    pub fn new(wake: impl Fn() + Send + 'static) -> Result<Self, TrayError> {
        let menu = Menu::new();
        menu.append_items(&[
            &MenuItem::with_id(OPEN_ID, "Open", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(EXIT_ID, "Exit", true, None),
        ])
        .map_err(|err| TrayError(err.to_string()))?;

        let pixels = icons::rasterize(Icon::Clock, TRAY_SIZE, icons::BRAND_COLOUR);
        let icon = TrayImage::from_rgba(pixels, TRAY_SIZE, TRAY_SIZE)
            .map_err(|err| TrayError(err.to_string()))?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(crate::product::NAME)
            .with_icon(icon)
            .with_menu_on_left_click(true)
            .build()
            .map_err(|err| TrayError(err.to_string()))?;

        let (sender, commands) = mpsc::channel();
        thread::spawn(move || {
            // Blocks until a menu item is chosen; ends when the app exits.
            while let Ok(event) = MenuEvent::receiver().recv() {
                let Some(command) = command_for(&event.id.0) else {
                    continue;
                };
                if sender.send(command).is_err() {
                    break;
                }
                wake();
            }
        });

        Ok(Self {
            _icon: tray,
            commands,
        })
    }
}

impl Tray for WinTray {
    fn next_command(&self) -> Option<TrayCommand> {
        self.commands.try_recv().ok()
    }
}

/// Translation from the menu definition to the port's vocabulary.
fn command_for(menu_id: &str) -> Option<TrayCommand> {
    match menu_id {
        OPEN_ID => Some(TrayCommand::Open),
        EXIT_ID => Some(TrayCommand::Exit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_commands() {
        assert_eq!(command_for("open"), Some(TrayCommand::Open));
        assert_eq!(command_for("exit"), Some(TrayCommand::Exit));
        assert_eq!(command_for("something-else"), None);
    }
}
