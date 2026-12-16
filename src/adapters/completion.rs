//! Shared completion path for reminder actions.
//!
//! A reminder click — a Windows toast protocol launch or a macOS notification
//! action — does the same thing: mark the action done for today, persist it,
//! then open the form URL (re-read from config so late edits are honoured).

use chrono::Local;

use crate::domain::schedule::TaskKind;
use crate::ports::{ConfigStore, UrlOpener};

/// Marks `kind` done, saves the config, and opens its configured URL if any.
pub fn complete_and_open(store: &impl ConfigStore, opener: &impl UrlOpener, kind: TaskKind) {
    let Ok(mut config) = store.load() else {
        return;
    };

    kind.set_completed(&mut config.completed, Some(Local::now().naive_local()));
    let _ = store.save(&config);

    let url = kind.config(&config).url.trim();
    if !url.is_empty() {
        let _ = opener.open(url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::config::{AppConfig, SlotConfig};
    use crate::ports::{OpenError, StoreError};
    use std::cell::RefCell;
    use std::path::Path;

    struct MemoryStore {
        config: RefCell<AppConfig>,
        saved: RefCell<Vec<AppConfig>>,
    }

    impl ConfigStore for MemoryStore {
        fn load(&self) -> Result<AppConfig, StoreError> {
            Ok(self.config.borrow().clone())
        }

        fn save(&self, config: &AppConfig) -> Result<(), StoreError> {
            *self.config.borrow_mut() = config.clone();
            self.saved.borrow_mut().push(config.clone());
            Ok(())
        }

        fn location(&self) -> &Path {
            Path::new("config.json")
        }

        fn fingerprint(&self) -> Option<std::time::SystemTime> {
            None
        }
    }

    struct RecordingOpener {
        opened: RefCell<Vec<String>>,
    }

    impl UrlOpener for RecordingOpener {
        fn open(&self, url: &str) -> Result<(), OpenError> {
            self.opened.borrow_mut().push(url.to_owned());
            Ok(())
        }
    }

    #[test]
    fn marks_done_persists_and_opens_the_current_url() {
        let config = AppConfig {
            clock_in: SlotConfig::new("09:00", " https://forms.gle/in "),
            ..AppConfig::default()
        };
        let store = MemoryStore {
            config: RefCell::new(config),
            saved: RefCell::default(),
        };
        let opener = RecordingOpener {
            opened: RefCell::default(),
        };

        complete_and_open(&store, &opener, TaskKind::ClockIn);

        let saved = store.saved.borrow();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].completed.clock_in.is_some());
        assert!(saved[0].completed.clock_out.is_none());
        assert_eq!(*opener.opened.borrow(), ["https://forms.gle/in"]);
    }

    #[test]
    fn a_slot_without_a_url_is_still_marked_done() {
        let store = MemoryStore {
            config: RefCell::new(AppConfig::default()),
            saved: RefCell::default(),
        };
        let opener = RecordingOpener {
            opened: RefCell::default(),
        };

        complete_and_open(&store, &opener, TaskKind::ClockOut);

        assert!(store.config.borrow().completed.clock_out.is_some());
        assert!(opener.opened.borrow().is_empty());
    }
}
