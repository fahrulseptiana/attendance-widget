//! [`Notifier`] backed by Windows toast notifications.
//!
//! Toasts carry an "Open form" action. It uses `activationType="protocol"`, which
//! the shell hands straight to the default browser — no COM activator, no Start
//! menu shortcut, and therefore nothing to register beyond the app id.

use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize};
use windows::core::HSTRING;

use crate::adapters::activation;
use crate::platform;
use crate::ports::{Notifier, NotifyError, Reminder};
use crate::product;

/// AppUserModelId, registered under `HKCU` so Windows attributes the toasts to
/// "Attendance" with the app's icon.
const APP_ID: &str = "Fahrul.Attendance.Widget";

pub struct ToastNotifier;

impl ToastNotifier {
    /// Prepares WinRT and registers the app id. Safe to call once, on the thread
    /// that shows notifications.
    pub fn new() -> Result<Self, NotifyError> {
        initialize_winrt();
        register_app_id()?;
        // The action button needs the shell to know where `attendance:` goes.
        activation::register()?;
        Ok(Self)
    }
}

impl Notifier for ToastNotifier {
    fn notify(&self, reminder: &Reminder<'_>) -> Result<(), NotifyError> {
        initialize_winrt();

        let document = XmlDocument::new().map_err(window_error)?;
        document
            .LoadXml(&HSTRING::from(toast_xml(reminder)))
            .map_err(window_error)?;

        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
            .map_err(window_error)?;
        let toast = ToastNotification::CreateToastNotification(&document).map_err(window_error)?;

        notifier.Show(&toast).map_err(window_error)
    }
}

/// The toast body. Without a form URL there is nothing to open, so the action is
/// left out instead of offering a button that does nothing.
fn toast_xml(reminder: &Reminder<'_>) -> String {
    let action = reminder
        .opens_form
        .then(|| activation::uri(reminder.kind))
        .map(|uri| escape(&uri));

    let launch = action
        .as_ref()
        .map(|uri| format!(" launch=\"{uri}\""))
        .unwrap_or_default();

    let actions = action
        .as_ref()
        .map(|uri| {
            format!(
                "\n    <actions>\n        <action content=\"Open form\" activationType=\"protocol\" arguments=\"{uri}\" />\n    </actions>"
            )
        })
        .unwrap_or_default();

    format!(
        r#"<toast{launch}>
    <visual>
        <binding template="ToastGeneric">
            <text>{title}</text>
            <text>{body}</text>
            <text placement="attribution">{app}</text>
        </binding>
    </visual>{actions}
</toast>"#,
        title = escape(reminder.title),
        body = escape(reminder.body),
        app = escape(product::NAME),
    )
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn initialize_winrt() {
    // SAFETY: initializing the apartment on the current thread; the result is
    // only ignored because "already initialized" and "wrong apartment" are both
    // acceptable for these calls.
    let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
}

fn register_app_id() -> Result<(), NotifyError> {
    let exe = std::env::current_exe().map_err(|err| NotifyError(err.to_string()))?;
    let key = format!("Software\\Classes\\AppUserModelId\\{APP_ID}");

    platform::set_hkcu_string(&key, "DisplayName", product::NAME).map_err(NotifyError)?;
    platform::set_hkcu_string(&key, "IconUri", &exe.to_string_lossy()).map_err(NotifyError)
}

fn window_error(error: windows::core::Error) -> NotifyError {
    NotifyError(error.message())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::schedule::TaskKind;

    fn reminder<'a>(body: &'a str, opens_form: bool) -> Reminder<'a> {
        Reminder {
            kind: TaskKind::ClockIn,
            title: "Clock In",
            body,
            opens_form,
        }
    }

    #[test]
    fn the_action_uses_the_attendance_protocol_not_the_form_url() {
        let xml = toast_xml(&reminder("It's 09:00. Open the form to clock in.", true));

        assert!(xml.contains(r#"<action content="Open form" activationType="protocol" arguments="attendance:clock-in" />"#));
        assert!(
            !xml.contains("https://"),
            "the form URL stays out of the toast"
        );
    }

    #[test]
    fn a_toast_without_a_form_has_no_action() {
        let xml = toast_xml(&reminder(
            "It's 09:00. Add the form URL in the settings.",
            false,
        ));

        assert!(!xml.contains("<actions>"), "no dead button");
        assert!(!xml.contains("launch="), "nothing to activate");
    }

    #[test]
    fn xml_text_is_escaped() {
        let xml = toast_xml(&Reminder {
            kind: TaskKind::ClockOut,
            title: "A & B",
            body: "<tag> \"quoted\"",
            opens_form: true,
        });

        assert!(xml.contains("<text>A &amp; B</text>"));
        assert!(xml.contains("&lt;tag&gt; &quot;quoted&quot;"));
        assert!(xml.contains("arguments=\"attendance:clock-out\""));
    }
}
