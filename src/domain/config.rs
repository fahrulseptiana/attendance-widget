//! User-editable settings: when to clock in/out and which form to open.
//!
//! Pure data + parsing. No I/O, no OS, no UI: persistence lives in
//! `adapters::json_config`, rendering lives in `app`.

use std::fmt;

use chrono::{NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

/// Used on first run and whenever a slot's `time` cannot be parsed.
pub const DEFAULT_CLOCK_IN: &str = "09:00";
/// Used on first run and whenever a slot's `time` cannot be parsed.
pub const DEFAULT_CLOCK_OUT: &str = "18:00";

/// One configurable event: *when* it is due and *which* form it opens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlotConfig {
    /// `HH:MM` or `HH.MM`, kept as text so a half-typed value never breaks loading.
    pub time: String,
    /// Google Form URL; empty means "not configured yet".
    pub url: String,
}

impl SlotConfig {
    pub fn new(time: &str, url: &str) -> Self {
        Self {
            time: time.to_owned(),
            url: url.to_owned(),
        }
    }

    /// Parses [`Self::time`], reporting *this* slot's problem to the user.
    pub fn parsed_time(&self) -> Result<NaiveTime, ConfigError> {
        parse_hh_mm(&self.time)
    }
}

/// Where the widget was left, in screen points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowPosition {
    pub x: f32,
    pub y: f32,
}

/// When each action was last completed, so the widget can show it as done for
/// the rest of that day instead of inviting a second submission.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Completed {
    pub clock_in: Option<NaiveDateTime>,
    pub clock_out: Option<NaiveDateTime>,
}

/// Everything the widget persists between runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub clock_in: SlotConfig,
    pub clock_out: SlotConfig,
    /// Keep the widget above other windows instead of on the desktop layer.
    pub always_on_top: bool,
    /// `None` on first run, where the widget starts in the top-right corner of
    /// the usable screen (5% from the right, 10% from the top); afterwards the
    /// spot the user dragged it to.
    pub window_position: Option<WindowPosition>,
    /// Written when an action is completed, from the widget or from a reminder.
    pub completed: Completed,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            clock_in: SlotConfig::new(DEFAULT_CLOCK_IN, ""),
            clock_out: SlotConfig::new(DEFAULT_CLOCK_OUT, ""),
            always_on_top: false,
            window_position: None,
            completed: Completed::default(),
        }
    }
}

/// Parses `HH:MM` / `HH.MM` (surrounding spaces allowed, `9:00` accepted).
///
/// Deliberately rejects seconds (`09:00:00`): the widget schedules whole minutes,
/// and accepting a value we then ignore would silently change the user's intent.
pub fn parse_hh_mm(raw: &str) -> Result<NaiveTime, ConfigError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(ConfigError::EmptyTime);
    }

    let bad = || ConfigError::BadTime(text.to_owned());
    let mut parts = text.split([':', '.']);
    let (Some(hours), Some(minutes), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(bad());
    };

    let hours = hours.trim().parse::<u32>().map_err(|_| bad())?;
    let minutes = minutes.trim().parse::<u32>().map_err(|_| bad())?;

    NaiveTime::from_hms_opt(hours, minutes, 0).ok_or_else(bad)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// The `time` field is blank.
    EmptyTime,
    /// The `time` field is not `HH:MM`.
    BadTime(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTime => write!(f, "time is empty"),
            Self::BadTime(text) => write!(f, "`{text}` is not a valid HH:MM time"),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: u32, minutes: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hours, minutes, 0).unwrap()
    }

    #[test]
    fn defaults_are_nine_and_six_with_no_urls() {
        let config = AppConfig::default();
        assert_eq!(config.clock_in.time, "09:00");
        assert_eq!(config.clock_out.time, "18:00");
        assert_eq!(config.clock_in.parsed_time(), Ok(at(9, 0)));
        assert_eq!(config.clock_out.parsed_time(), Ok(at(18, 0)));
    }

    #[test]
    fn parses_colon_dot_and_unpadded_forms() {
        assert_eq!(parse_hh_mm("09:00"), Ok(at(9, 0)));
        assert_eq!(parse_hh_mm("09.00"), Ok(at(9, 0)));
        assert_eq!(parse_hh_mm("9:05"), Ok(at(9, 5)));
        assert_eq!(parse_hh_mm("  18:30  "), Ok(at(18, 30)));
        assert_eq!(parse_hh_mm("23.59"), Ok(at(23, 59)));
        assert_eq!(parse_hh_mm("00:00"), Ok(at(0, 0)));
    }

    #[test]
    fn rejects_malformed_times() {
        for text in [
            "", "   ", "09", "09:", ":30", "24:00", "09:60", "abc", "09:00:00", "9-30", "-1:00",
        ] {
            assert!(
                parse_hh_mm(text).is_err(),
                "expected `{text}` to be rejected"
            );
        }
        assert_eq!(parse_hh_mm(""), Err(ConfigError::EmptyTime));
        assert_eq!(parse_hh_mm("  "), Err(ConfigError::EmptyTime));
    }

    #[test]
    fn error_message_names_the_offending_value() {
        let err = parse_hh_mm("25:00").unwrap_err();
        assert_eq!(err.to_string(), "`25:00` is not a valid HH:MM time");
    }

    #[test]
    fn defaults_place_the_widget_under_windows_and_let_the_os_choose_a_spot() {
        let config = AppConfig::default();
        assert!(!config.always_on_top);
        assert_eq!(config.window_position, None);
    }

    #[test]
    fn completed_actions_survive_a_round_trip() {
        let mut config = AppConfig::default();
        config.completed.clock_in = Some(
            NaiveDateTime::parse_from_str("2026-12-10T09:02:11", "%Y-%m-%dT%H:%M:%S").unwrap(),
        );

        let text = serde_json::to_string(&config).unwrap();
        let parsed: AppConfig = serde_json::from_str(&text).unwrap();

        assert_eq!(parsed, config);
        assert!(parsed.completed.clock_out.is_none());
    }

    #[test]
    fn json_without_the_view_keys_still_loads() {
        let config: AppConfig =
            serde_json::from_str(r#"{"clock_in":{"time":"08:00","url":"u"}}"#).unwrap();
        assert_eq!(config.clock_in.time, "08:00");
        assert!(!config.always_on_top);
        assert_eq!(config.window_position, None);
    }

    #[test]
    fn window_position_round_trips_through_json() {
        let config = AppConfig {
            always_on_top: true,
            window_position: Some(WindowPosition { x: 12.5, y: 640.0 }),
            ..AppConfig::default()
        };

        let text = serde_json::to_string(&config).unwrap();
        let parsed: AppConfig = serde_json::from_str(&text).unwrap();

        assert_eq!(parsed, config);
    }

    #[test]
    fn partially_filled_json_falls_back_per_level() {
        let config: AppConfig =
            serde_json::from_str(r#"{"clock_in":{"url":"https://x"}}"#).unwrap();
        assert_eq!(config.clock_in.url, "https://x");
        assert_eq!(
            config.clock_in.time, "",
            "a present-but-incomplete slot keeps an empty time so the UI can flag it"
        );
        assert_eq!(
            config.clock_out,
            AppConfig::default().clock_out,
            "a missing slot falls back to the 18:00 default"
        );
    }
}
