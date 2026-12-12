//! The `attendance:` protocol: how a reminder click gets back into the app.
//!
//! A toast action cannot run app code directly — that would need a COM
//! notification activator registered for the app id. Protocol activation is the
//! shortcut: the shell starts this executable with `attendance:clock-in`, which
//! marks the action done and opens its form, instead of showing a second widget.

use chrono::Local;

use crate::adapters::json_config::JsonConfigStore;
use crate::adapters::shell_opener::ShellUrlOpener;
use crate::domain::schedule::TaskKind;
use crate::platform;
use crate::ports::{ConfigStore, NotifyError, UrlOpener};
use crate::product;

/// Registered under `HKCU\Software\Classes`.
pub const SCHEME: &str = "attendance";

/// URI a reminder action hands to the shell, e.g. `attendance:clock-in`.
pub fn uri(kind: TaskKind) -> String {
    let name = match kind {
        TaskKind::ClockIn => "clock-in",
        TaskKind::ClockOut => "clock-out",
    };
    format!("{SCHEME}:{name}")
}

/// Teaches the shell to start this executable for `attendance:` URIs.
pub fn register() -> Result<(), NotifyError> {
    let exe = std::env::current_exe().map_err(|err| NotifyError(err.to_string()))?;
    let key = format!("Software\\Classes\\{SCHEME}");

    platform::set_hkcu_string(&key, "", product::NAME).map_err(NotifyError)?;
    // Marks the key as a protocol handler rather than a file association.
    platform::set_hkcu_string(&key, "URL Protocol", "").map_err(NotifyError)?;
    platform::set_hkcu_string(
        &format!("{key}\\shell\\open\\command"),
        "",
        &format!("\"{}\" \"%1\"", exe.display()),
    )
    .map_err(NotifyError)
}

/// Runs an `attendance:` activation: marks the action done, opens its form, and
/// reports that this process has nothing else to do.
pub fn handle(args: impl IntoIterator<Item = String>) -> bool {
    let Some(kind) = args.into_iter().find_map(|arg| kind_from_uri(&arg)) else {
        return false;
    };

    let Ok(store) = JsonConfigStore::in_appdata() else {
        return true;
    };
    let Ok(mut config) = store.load() else {
        return true;
    };

    kind.set_completed(&mut config.completed, Some(Local::now().naive_local()));
    let _ = store.save(&config);

    // The form lives in the config, so a URL edited after the reminder was shown
    // is still honoured.
    let url = kind.config(&config).url.trim();
    if !url.is_empty() {
        let _ = ShellUrlOpener::new().open(url);
    }

    true
}

fn kind_from_uri(arg: &str) -> Option<TaskKind> {
    match arg
        .strip_prefix(SCHEME)?
        .strip_prefix(':')?
        .trim_end_matches('/')
    {
        "clock-in" => Some(TaskKind::ClockIn),
        "clock-out" => Some(TaskKind::ClockOut),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_round_trip_and_other_arguments_are_ignored() {
        assert_eq!(
            kind_from_uri(&uri(TaskKind::ClockIn)),
            Some(TaskKind::ClockIn)
        );
        assert_eq!(
            kind_from_uri(&uri(TaskKind::ClockOut)),
            Some(TaskKind::ClockOut)
        );
        assert_eq!(
            kind_from_uri("attendance:clock-in/"),
            Some(TaskKind::ClockIn)
        );
        assert_eq!(kind_from_uri("attendance:something"), None);
        assert_eq!(kind_from_uri("https://example.com"), None);
        assert_eq!(kind_from_uri("attendance"), None);
    }

    #[test]
    fn a_normal_start_is_not_an_activation() {
        assert!(!handle(Vec::new()));
        assert!(!handle(["--help".to_owned()]));
        assert!(!handle(["attendance:wat".to_owned()]));
    }
}
