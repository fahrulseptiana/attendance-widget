//! [`ConfigStore`] backed by a single JSON file under `%APPDATA%`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::domain::config::AppConfig;
use crate::ports::{ConfigStore, StoreError};

/// `%APPDATA%\attendance-widget\config.json` unless pointed elsewhere.
#[derive(Debug, Clone)]
pub struct JsonConfigStore {
    path: PathBuf,
}

impl JsonConfigStore {
    /// The real location the widget uses.
    pub fn in_appdata() -> Result<Self, StoreError> {
        let dir = dirs::config_dir()
            .ok_or_else(|| StoreError::Io("cannot locate %APPDATA%".to_owned()))?;
        Ok(Self::at(dir.join("attendance-widget").join("config.json")))
    }

    /// Explicit location; used by tests and by anyone embedding the widget.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn io_error(&self, err: &std::io::Error) -> StoreError {
        StoreError::Io(format!("{}: {err}", self.path.display()))
    }
}

impl ConfigStore for JsonConfigStore {
    fn load(&self) -> Result<AppConfig, StoreError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|err| StoreError::Parse(format!("{}: {err}", self.path.display()))),
            // First run: materialize the defaults so the file is discoverable.
            Err(err) if err.kind() == ErrorKind::NotFound => {
                let config = AppConfig::default();
                self.save(&config)?;
                Ok(config)
            }
            Err(err) => Err(self.io_error(&err)),
        }
    }

    fn save(&self, config: &AppConfig) -> Result<(), StoreError> {
        let text = serde_json::to_string_pretty(config)
            .map_err(|err| StoreError::Parse(format!("{}: {err}", self.path.display())))?;

        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|err| self.io_error(&err))?;
        }

        // Write-then-rename: a crash mid-write cannot leave a truncated config
        // behind, which is the only user data the widget owns.
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, text).map_err(|err| self.io_error(&err))?;
        fs::rename(&tmp, &self.path).map_err(|err| self.io_error(&err))
    }

    fn location(&self) -> &Path {
        &self.path
    }

    fn fingerprint(&self) -> Option<std::time::SystemTime> {
        fs::metadata(&self.path)
            .and_then(|metadata| metadata.modified())
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scratch directory removed on drop, no external dependency needed.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("attendance-widget-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create scratch dir");
            Self(path)
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample() -> AppConfig {
        let mut config = AppConfig::default();
        config.clock_in.time = "08:45".to_owned();
        config.clock_in.url = "https://forms.gle/clock-in".to_owned();
        config.clock_out.url = "https://forms.gle/clock-out".to_owned();
        config
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = TempDir::new("roundtrip");
        let store = JsonConfigStore::at(dir.file("config.json"));

        store.save(&sample()).unwrap();

        assert_eq!(store.load(), Ok(sample()));
        assert_eq!(store.location(), dir.file("config.json"));
    }

    #[test]
    fn first_run_creates_the_file_from_defaults() {
        let dir = TempDir::new("firstrun");
        let path = dir.file("nested/config.json");
        let store = JsonConfigStore::at(&path);

        assert!(!path.exists(), "precondition: nothing on disk yet");
        assert_eq!(store.load(), Ok(AppConfig::default()));
        assert!(path.exists(), "load must persist the defaults it returns");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            serde_json::to_string_pretty(&AppConfig::default()).unwrap(),
            "the file is written pretty so it can be hand-edited"
        );
    }

    #[test]
    fn corrupt_file_reports_a_parse_error_naming_the_path() {
        let dir = TempDir::new("corrupt");
        let path = dir.file("config.json");
        fs::write(&path, "{ not json").unwrap();
        let store = JsonConfigStore::at(&path);

        let error = store.load().unwrap_err();
        assert!(matches!(error, StoreError::Parse(_)), "got {error:?}");
        assert!(error.to_string().contains("config.json"));
    }

    #[test]
    fn unreadable_path_reports_io_error_and_does_not_touch_disk() {
        let dir = TempDir::new("isdir");
        let path = dir.file("config.json");
        fs::create_dir_all(&path).unwrap();
        let store = JsonConfigStore::at(&path);

        assert!(matches!(store.load(), Err(StoreError::Io(_))));
        assert!(path.is_dir(), "failed load must not clobber the directory");
    }

    #[test]
    fn save_leaves_no_temporary_file_behind() {
        let dir = TempDir::new("tmpfile");
        let store = JsonConfigStore::at(dir.file("config.json"));

        store.save(&sample()).unwrap();

        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["config.json".to_owned()]);
    }

    #[test]
    fn appdata_location_ends_with_the_documented_path() {
        let store = JsonConfigStore::in_appdata().unwrap();
        assert!(
            store
                .location()
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("attendance-widget/config.json")
        );
    }
}
