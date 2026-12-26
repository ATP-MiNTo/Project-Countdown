//! The last used choices, kept in a small JSON file.

use crate::{action::Action, parse::BOX_MAX};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub action: Action,
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub force: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            action: Action::Hibernate,
            hours: 0,
            minutes: 15,
            seconds: 0,
            force: true,
        }
    }
}

impl Settings {
    fn is_valid(&self) -> bool {
        [self.hours, self.minutes, self.seconds]
            .iter()
            .all(|&v| u64::from(v) <= BOX_MAX)
    }

    /// A missing, unreadable or corrupt file gives the defaults.
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(Self::is_valid)
            .unwrap_or_default()
    }

    /// Writes a temporary file and renames it over the old one.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("countdown-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn first_run_defaults() {
        let settings = Settings::load(&temp_dir("missing").join("settings.json"));
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.action, Action::Hibernate);
        assert_eq!(
            (settings.hours, settings.minutes, settings.seconds),
            (0, 15, 0)
        );
        assert!(settings.force);
    }

    #[test]
    fn saves_and_replaces() {
        let dir = temp_dir("save");
        let path = dir.join("nested").join("settings.json");
        let mut settings = Settings {
            action: Action::Shutdown,
            hours: 1,
            minutes: 2,
            seconds: 3,
            force: false,
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        settings.hours = 5;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        assert!(!path.with_extension("tmp").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_or_out_of_range_means_defaults() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        for text in [
            "",
            "{",
            "[]",
            r#"{"action":"reboot","hours":0,"minutes":1,"seconds":0,"force":true}"#,
            r#"{"action":"shutdown","hours":100,"minutes":0,"seconds":0,"force":true}"#,
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(Settings::load(&path), Settings::default(), "{text}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
