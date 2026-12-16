//! [`Notifier`] backed by macOS UserNotifications, with an AppleScript fallback
//! for an unbundled binary that has no bundle identifier.

use std::cell::Cell;
use std::process::Command;
use std::sync::Arc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use crate::adapters::completion;
use crate::adapters::json_config::JsonConfigStore;
use crate::domain::schedule::TaskKind;
use crate::ports::{Notifier, NotifyError, Reminder};
use crate::product;

use super::opener::MacUrlOpener;

const ACTION_ID: &str = "open-form";
const CLOCK_IN_CATEGORY: &str = "attendance.clock-in";
const CLOCK_OUT_CATEGORY: &str = "attendance.clock-out";

/// The in-process action behind a notification click. It holds a clone of the
/// config store and the URL opener, so no second process or protocol handler is
/// needed.
struct ActionTarget {
    store: JsonConfigStore,
    opener: MacUrlOpener,
}

impl ActionTarget {
    fn complete(&self, kind: TaskKind) {
        completion::complete_and_open(&self.store, &self.opener, kind);
    }
}

struct DelegateIvars {
    target: Arc<ActionTarget>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[name = "AttendanceNotificationDelegate"]
    #[thread_kind = MainThreadOnly]
    #[ivars = DelegateIvars]
    struct NotificationDelegate;

    unsafe impl NSObjectProtocol for NotificationDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for NotificationDelegate {
        // Show a reminder even while the widget is frontmost, matching a
        // Windows toast which is not suppressed by focus.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion_handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion_handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive_response(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion_handler: &block2::DynBlock<dyn Fn()>,
        ) {
            let action = response.actionIdentifier().to_string();
            // SAFETY: UNNotificationDefaultActionIdentifier is an immutable
            // static string owned by the framework.
            let default_action = unsafe { UNNotificationDefaultActionIdentifier }.to_string();
            let category = response
                .notification()
                .request()
                .content()
                .categoryIdentifier()
                .to_string();

            if let Some(kind) = response_kind(&action, &default_action, &category) {
                self.ivars().target.complete(kind);
            }
            completion_handler.call(());
        }
    }
);

impl NotificationDelegate {
    fn new(mtm: MainThreadMarker, target: Arc<ActionTarget>) -> Retained<Self> {
        let this = mtm.alloc().set_ivars(DelegateIvars { target });
        unsafe { msg_send![super(this), init] }
    }
}

enum Delivery {
    NotificationCenter {
        center: Retained<UNUserNotificationCenter>,
        /// `UNUserNotificationCenter.delegate` is weak, so keep it alive here.
        _delegate: Retained<NotificationDelegate>,
    },
    /// Used when the executable is not inside a `.app`: UserNotifications
    /// requires a bundle identifier and throws without one. AppleScript can
    /// still show a notification, but has no clickable action.
    AppleScript,
}

pub struct MacNotifier {
    delivery: Delivery,
    /// Makes each delivered request distinct even for the same slot.
    sequence: Cell<u64>,
}

impl MacNotifier {
    pub fn new(store: JsonConfigStore, opener: MacUrlOpener) -> Result<Self, NotifyError> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| NotifyError("notifications must be set up on the main thread".into()))?;

        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Ok(Self {
                delivery: Delivery::AppleScript,
                sequence: Cell::new(0),
            });
        }

        let center = UNUserNotificationCenter::currentNotificationCenter();
        let target = Arc::new(ActionTarget { store, opener });
        let delegate = NotificationDelegate::new(mtm, target);
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        register_categories(&center);

        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        let completion: RcBlock<dyn Fn(Bool, *mut NSError)> =
            RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
        center.requestAuthorizationWithOptions_completionHandler(options, &completion);

        Ok(Self {
            delivery: Delivery::NotificationCenter {
                center,
                _delegate: delegate,
            },
            sequence: Cell::new(0),
        })
    }
}

impl Notifier for MacNotifier {
    fn notify(&self, reminder: &Reminder<'_>) -> Result<(), NotifyError> {
        match &self.delivery {
            Delivery::NotificationCenter { center, .. } => {
                send_notification(center, reminder, self.sequence.get());
                self.sequence.set(self.sequence.get() + 1);
                Ok(())
            }
            Delivery::AppleScript => send_applescript(reminder),
        }
    }
}

fn register_categories(center: &UNUserNotificationCenter) {
    let action = UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(ACTION_ID),
        &NSString::from_str("Open form"),
        UNNotificationActionOptions::Foreground,
    );
    let actions = NSArray::from_slice(&[&*action]);
    let intents = NSArray::<NSString>::from_slice(&[]);
    let options = UNNotificationCategoryOptions(0);

    let categories = [
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(CLOCK_IN_CATEGORY),
            &actions,
            &intents,
            options,
        ),
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(CLOCK_OUT_CATEGORY),
            &actions,
            &intents,
            options,
        ),
    ];
    center.setNotificationCategories(&NSSet::from_retained_slice(&categories));
}

fn send_notification(center: &UNUserNotificationCenter, reminder: &Reminder<'_>, sequence: u64) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(reminder.title));
    content.setBody(&NSString::from_str(reminder.body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    if reminder.opens_form {
        content.setCategoryIdentifier(&NSString::from_str(category_for_kind(reminder.kind)));
    }

    let identifier = format!("attendance.{}-{sequence}", kind_slug(reminder.kind));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&identifier),
        &content,
        None,
    );
    center.addNotificationRequest_withCompletionHandler(&request, None);
}

fn send_applescript(reminder: &Reminder<'_>) -> Result<(), NotifyError> {
    let script = format!(
        "display notification {} with title {} subtitle {}",
        applescript_string(reminder.body),
        applescript_string(reminder.title),
        applescript_string(product::NAME),
    );
    let output = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(&script)
        .output()
        .map_err(|err| NotifyError(format!("cannot run osascript: {err}")))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let detail = stderr.trim();
    Err(NotifyError(if detail.is_empty() {
        format!("osascript exited with {}", output.status)
    } else {
        format!("osascript exited with {}: {detail}", output.status)
    }))
}

fn applescript_string(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn kind_slug(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::ClockIn => "clock-in",
        TaskKind::ClockOut => "clock-out",
    }
}

fn category_for_kind(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::ClockIn => CLOCK_IN_CATEGORY,
        TaskKind::ClockOut => CLOCK_OUT_CATEGORY,
    }
}

fn kind_from_category(category: &str) -> Option<TaskKind> {
    match category.trim() {
        CLOCK_IN_CATEGORY => Some(TaskKind::ClockIn),
        CLOCK_OUT_CATEGORY => Some(TaskKind::ClockOut),
        _ => None,
    }
}

/// Both the explicit button and a plain click on a form notification act; a
/// dismiss, or a notification without a form category, does nothing.
fn response_kind(action: &str, default_action: &str, category: &str) -> Option<TaskKind> {
    if action == ACTION_ID || action == default_action {
        kind_from_category(category)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_identify_the_slot() {
        assert_eq!(
            kind_from_category(CLOCK_IN_CATEGORY),
            Some(TaskKind::ClockIn)
        );
        assert_eq!(
            kind_from_category(CLOCK_OUT_CATEGORY),
            Some(TaskKind::ClockOut)
        );
        assert_eq!(kind_from_category("attendance.info"), None);
    }

    #[test]
    fn open_form_and_a_plain_click_act_but_dismiss_and_info_do_not() {
        let default = "com.apple.UNNotificationDefaultActionIdentifier";

        assert_eq!(
            response_kind(ACTION_ID, default, CLOCK_IN_CATEGORY),
            Some(TaskKind::ClockIn)
        );
        assert_eq!(
            response_kind(default, default, CLOCK_OUT_CATEGORY),
            Some(TaskKind::ClockOut)
        );
        assert_eq!(
            response_kind(
                "com.apple.UNNotificationDismissActionIdentifier",
                default,
                CLOCK_IN_CATEGORY
            ),
            None
        );
        assert_eq!(response_kind(default, default, ""), None);
    }

    #[test]
    fn apple_script_strings_escape_quotes_and_backslashes() {
        assert_eq!(applescript_string(r#"a "b" \ c"#), r#""a \"b\" \\ c""#);
    }
}
