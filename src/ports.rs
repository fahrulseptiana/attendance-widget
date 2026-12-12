//! The only seams between the domain and the outside world.
//!
//! Two traits, each with exactly one job. The clock is *not* a trait: `now` is
//! passed into the domain as data, which keeps [`crate::domain::schedule`] pure
//! without any indirection.

use std::fmt;
use std::path::Path;

use crate::domain::config::AppConfig;
use crate::domain::schedule::TaskKind;

/// Hands a URL to the OS so it opens in the user's default browser.
pub trait UrlOpener {
    fn open(&self, url: &str) -> Result<(), OpenError>;
}

/// Reads and writes the persisted [`AppConfig`].
pub trait ConfigStore {
    /// Returns defaults on first run (and persists them so the file is discoverable).
    fn load(&self) -> Result<AppConfig, StoreError>;

    fn save(&self, config: &AppConfig) -> Result<(), StoreError>;

    /// Where the settings live, for display in the settings panel.
    fn location(&self) -> &Path;

    /// Cheap change indicator, so the widget notices edits made outside it —
    /// including completions written by a reminder activation.
    fn fingerprint(&self) -> Option<std::time::SystemTime>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError(pub String);

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "could not open browser: {}", self.0)
    }
}

impl std::error::Error for OpenError {}

/// What the notification-area icon can ask the widget to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// Bring the widget back in front of the user.
    Open,
    /// Quit the app.
    Exit,
}

/// The notification-area icon and its menu.
pub trait Tray {
    /// Next menu choice, if any. Non-blocking.
    fn next_command(&self) -> Option<TrayCommand>;
}

/// A reminder about one of the two actions.
pub struct Reminder<'a> {
    pub kind: TaskKind,
    /// "Clock In" / "Clock Out".
    pub title: &'a str,
    pub body: &'a str,
    /// False when the slot has no form URL: nothing to open, so no action.
    pub opens_form: bool,
}

/// Shows reminders through the operating system's notification centre.
pub trait Notifier {
    /// Acting on the notification completes [`Reminder::kind`] and opens its form.
    fn notify(&self, reminder: &Reminder<'_>) -> Result<(), NotifyError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyError(pub String);

impl fmt::Display for NotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "notification failed: {}", self.0)
    }
}

impl std::error::Error for NotifyError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayError(pub String);

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tray icon unavailable: {}", self.0)
    }
}

impl std::error::Error for TrayError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// Reading or writing the file failed; message already names the path.
    Io(String),
    /// The file exists but is not valid JSON for [`AppConfig`]; message names the path.
    Parse(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) | Self::Parse(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for StoreError {}
