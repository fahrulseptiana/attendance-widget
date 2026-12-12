//! The schedule: two [`Slot`]s (clock in / clock out) and their relation to *now*.
//!
//! Pure logic. `now` is always passed in by the caller, so this module never
//! touches the system clock and every rule below is unit-testable.

use std::cmp::Ordering;

use chrono::{NaiveDateTime, NaiveTime};

use crate::domain::config::{AppConfig, Completed, ConfigError, SlotConfig};

/// The two events the widget can trigger. Order is significant: it is the
/// display order and the index into [`Schedule`]'s slot array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    ClockIn,
    ClockOut,
}

impl TaskKind {
    pub const ALL: [Self; 2] = [Self::ClockIn, Self::ClockOut];

    pub fn label(self) -> &'static str {
        match self {
            Self::ClockIn => "Clock In",
            Self::ClockOut => "Clock Out",
        }
    }

    /// Maps the kind onto its section of the config, so neither side needs to
    /// repeat the `clock_in` / `clock_out` pairing.
    pub fn config(self, config: &AppConfig) -> &SlotConfig {
        match self {
            Self::ClockIn => &config.clock_in,
            Self::ClockOut => &config.clock_out,
        }
    }

    /// When this action was last completed, if ever.
    pub fn completed(self, completed: &Completed) -> Option<NaiveDateTime> {
        match self {
            Self::ClockIn => completed.clock_in,
            Self::ClockOut => completed.clock_out,
        }
    }

    /// Records (or clears) the completion of this action.
    pub fn set_completed(self, completed: &mut Completed, at: Option<NaiveDateTime>) {
        match self {
            Self::ClockIn => completed.clock_in = at,
            Self::ClockOut => completed.clock_out = at,
        }
    }

    /// Position in [`Self::ALL`], for per-kind state kept by callers.
    pub fn index(self) -> usize {
        match self {
            Self::ClockIn => 0,
            Self::ClockOut => 1,
        }
    }
}

/// A resolved task: when it is due and which URL to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub kind: TaskKind,
    pub time: NaiveTime,
    pub url: String,
    /// Last time the action was completed, from config.
    pub completed: Option<NaiveDateTime>,
}

impl Slot {
    /// Where this slot stands relative to `now`.
    pub fn status(&self, now: NaiveTime) -> SlotStatus {
        match now.cmp(&self.time) {
            Ordering::Less => SlotStatus::Upcoming(self.time - now),
            Ordering::Equal => SlotStatus::Due,
            Ordering::Greater => SlotStatus::Overdue(now - self.time),
        }
    }

    pub fn is_actionable(&self) -> bool {
        !self.url.trim().is_empty()
    }

    /// True when the action was already completed on `today`.
    pub fn is_done_on(&self, today: chrono::NaiveDate) -> bool {
        self.completed.is_some_and(|at| at.date() == today)
    }

    /// True from `time` until `grace` later: the window in which it is worth
    /// reminding the user. Used for one notification per day, not per repaint.
    pub fn is_due_within(&self, now: NaiveTime, grace: chrono::TimeDelta) -> bool {
        now >= self.time && now - self.time <= grace
    }
}

/// Distance from the scheduled time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotStatus {
    /// Not yet time, with the remaining wait.
    Upcoming(chrono::TimeDelta),
    /// Within the scheduled minute.
    Due,
    /// Past the scheduled time, by how much.
    Overdue(chrono::TimeDelta),
}

impl SlotStatus {
    /// True once the slot's time has been reached (either `Due` or `Overdue`).
    pub fn is_due(&self) -> bool {
        !matches!(self, Self::Upcoming(_))
    }
}

/// The validated forms of both configured slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    slots: [Slot; 2],
}

impl Schedule {
    /// Fails when either configured time is unparseable, so the UI can show
    /// which one and offer the settings panel instead of guessing.
    pub fn from_config(config: &AppConfig) -> Result<Self, ConfigError> {
        let [clock_in, clock_out] = TaskKind::ALL.map(|kind| resolve(kind, config));
        Ok(Self {
            slots: [clock_in?, clock_out?],
        })
    }

    pub fn slot(&self, kind: TaskKind) -> &Slot {
        &self.slots[kind.index()]
    }

    /// Both slots in display order.
    pub fn slots(&self) -> [&Slot; 2] {
        TaskKind::ALL.map(|kind| self.slot(kind))
    }
}

fn resolve(kind: TaskKind, config: &AppConfig) -> Result<Slot, ConfigError> {
    let slot = kind.config(config);
    Ok(Slot {
        kind,
        time: slot.parsed_time()?,
        url: slot.url.trim().to_owned(),
        completed: kind.completed(&config.completed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, NaiveTime};

    fn time(hours: u32, minutes: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hours, minutes, 0).unwrap()
    }

    fn schedule() -> Schedule {
        let mut config = AppConfig::default();
        config.clock_in.url = " https://forms.gle/in ".to_owned();
        config.clock_out.url = "https://forms.gle/out".to_owned();
        Schedule::from_config(&config).unwrap()
    }

    #[test]
    fn resolves_both_slots_from_config() {
        let schedule = schedule();
        assert_eq!(schedule.slot(TaskKind::ClockIn).time, time(9, 0));
        assert_eq!(schedule.slot(TaskKind::ClockOut).time, time(18, 0));
        assert_eq!(
            schedule.slot(TaskKind::ClockIn).url,
            "https://forms.gle/in",
            "urls are trimmed once, at resolve time"
        );
        assert_eq!(
            schedule.slots().map(|slot| slot.kind),
            [TaskKind::ClockIn, TaskKind::ClockOut]
        );
    }

    #[test]
    fn reports_the_broken_slot() {
        let mut config = AppConfig::default();
        config.clock_out.time = "18h00".to_owned();
        assert!(matches!(
            Schedule::from_config(&config),
            Err(ConfigError::BadTime(text)) if text == "18h00"
        ));
    }

    #[test]
    fn status_before_at_and_after_clock_in() {
        let schedule = schedule();
        let slot = schedule.slot(TaskKind::ClockIn);

        assert_eq!(
            slot.status(time(8, 30)),
            SlotStatus::Upcoming(chrono::TimeDelta::minutes(30))
        );
        assert_eq!(slot.status(time(9, 0)), SlotStatus::Due);
        assert_eq!(
            slot.status(time(9, 45)),
            SlotStatus::Overdue(chrono::TimeDelta::minutes(45))
        );
    }

    #[test]
    fn status_before_at_and_after_clock_out() {
        let schedule = schedule();
        let slot = schedule.slot(TaskKind::ClockOut);

        assert_eq!(
            slot.status(time(17, 59)),
            SlotStatus::Upcoming(chrono::TimeDelta::minutes(1))
        );
        assert_eq!(slot.status(time(18, 0)), SlotStatus::Due);
        assert_eq!(
            slot.status(time(23, 30)),
            SlotStatus::Overdue(chrono::TimeDelta::minutes(330))
        );
    }

    #[test]
    fn status_across_midnight_stays_a_plain_clock_difference() {
        // 00:15 is "before 09:00 today", not a wrap-around into yesterday.
        let schedule = schedule();
        let slot = schedule.slot(TaskKind::ClockIn);
        assert_eq!(
            slot.status(time(0, 15)),
            SlotStatus::Upcoming(chrono::TimeDelta::hours(8) + chrono::TimeDelta::minutes(45))
        );
    }

    #[test]
    fn status_is_due_only_once_the_minute_arrives() {
        let schedule = schedule();
        let slot = schedule.slot(TaskKind::ClockIn);
        assert!(!slot.status(time(8, 59)).is_due());
        assert!(slot.status(time(9, 0)).is_due());
        assert!(slot.status(time(9, 1)).is_due());
    }

    #[test]
    fn completion_is_only_for_the_day_it_happened() {
        let mut config = AppConfig::default();
        let at = NaiveDateTime::parse_from_str("2026-12-10T09:02:11", "%Y-%m-%dT%H:%M:%S").unwrap();
        config.completed.clock_in = Some(at);

        let schedule = Schedule::from_config(&config).unwrap();
        let clock_in = schedule.slot(TaskKind::ClockIn);

        assert_eq!(clock_in.completed, Some(at));
        assert!(clock_in.is_done_on(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()));
        assert!(!clock_in.is_done_on(NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()));
        assert!(!schedule.slot(TaskKind::ClockOut).is_done_on(at.date()));
    }

    #[test]
    fn completion_can_be_recorded_per_kind() {
        let mut completed = Completed::default();
        let at = NaiveDateTime::parse_from_str("2026-12-10T17:52:00", "%Y-%m-%dT%H:%M:%S").unwrap();

        TaskKind::ClockOut.set_completed(&mut completed, Some(at));

        assert_eq!(TaskKind::ClockOut.completed(&completed), Some(at));
        assert_eq!(TaskKind::ClockIn.completed(&completed), None);
    }

    #[test]
    fn reminder_window_opens_at_the_scheduled_time_and_closes_after_the_grace() {
        let schedule = schedule();
        let slot = schedule.slot(TaskKind::ClockIn);
        let grace = chrono::TimeDelta::minutes(15);

        assert!(!slot.is_due_within(time(8, 59), grace));
        assert!(slot.is_due_within(time(9, 0), grace));
        assert!(slot.is_due_within(time(9, 14), grace));
        assert!(slot.is_due_within(time(9, 15), grace));
        assert!(!slot.is_due_within(time(9, 16), grace));
        assert!(!slot.is_due_within(time(18, 0), grace));
    }

    #[test]
    fn empty_url_means_not_actionable() {
        let config = AppConfig::default();
        let schedule = Schedule::from_config(&config).unwrap();
        assert!(!schedule.slot(TaskKind::ClockIn).is_actionable());
        assert!(!schedule.slot(TaskKind::ClockOut).is_actionable());
        assert!(self::schedule().slot(TaskKind::ClockIn).is_actionable());
    }
}
