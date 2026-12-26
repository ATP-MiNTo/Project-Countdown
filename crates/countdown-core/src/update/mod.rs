//! Updating the program: who installs, and what the window says about it.
//!
//! Nothing here downloads anything. The host does that with its updater.

pub mod hub;
pub mod install;
pub mod signature;
pub mod store;

use serde::Serialize;
use serde_json::Value;
use std::cmp::Ordering;

/// What `tauri.updater.conf.json` holds until the real public key is pasted in.
pub const PUBKEY_PLACEHOLDER: &str = "REPLACE_WITH_UPDATER_PUBLIC_KEY";
const MAX_VERSION: usize = 32;

/// How an update can be installed. Decided once, at start.
#[derive(Clone, PartialEq, Eq)]
pub enum Mode {
    /// Not run by HomeBase: the program installs and restarts itself.
    Standalone,
    /// HomeBase stops the program and runs it again to install.
    Managed { port: u16, token: String },
    /// Run by HomeBase without that permission: only say there is an update.
    Notify,
}

impl Mode {
    /// The arguments are the `HOMEBASE*` variables of the same names.
    pub fn decide(
        homebase: Option<&str>,
        desktop_update: Option<&str>,
        hub_url: Option<&str>,
        token: Option<&str>,
    ) -> Self {
        if homebase != Some("1") {
            return Self::Standalone;
        }
        // The token goes into a header line, so it must be plain visible text.
        let token = token.filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()));
        match (desktop_update, hub_url.and_then(hub::port), token) {
            (Some("1"), Some(port), Some(token)) => Self::Managed {
                port,
                token: token.into(),
            },
            _ => Self::Notify,
        }
    }
}

/// Digits and dots, as HomeBase accepts them.
pub fn valid_version(version: &str) -> bool {
    version.len() <= MAX_VERSION
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// False when either is not a plain version.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    valid_version(candidate) && valid_version(current) && compare(candidate, current).is_gt()
}

fn compare(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let (x, y) = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (x, y) => (x.unwrap_or("0"), y.unwrap_or("0")),
        };
        let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
        // Without leading zeros the longer number is the larger one.
        let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
        if order.is_ne() {
            return order;
        }
    }
}

/// The public key of a complete `plugins.updater` config entry. `None` means
/// this build cannot update: no entry, the placeholder, or no https endpoint.
pub fn configured_pubkey(entry: Option<&Value>) -> Option<String> {
    let entry = entry?;
    let key = entry.get("pubkey")?.as_str()?;
    let endpoints = entry.get("endpoints")?.as_array()?;
    let secure = !endpoints.is_empty()
        && endpoints
            .iter()
            .all(|e| e.as_str().is_some_and(|url| url.starts_with("https://")));
    (secure && !key.trim().is_empty() && !key.contains(PUBKEY_PLACEHOLDER)).then(|| key.into())
}

/// The update line on the setup screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub text: String,
    /// Whether the Update button is offered.
    pub button: bool,
}

impl Notice {
    fn new(text: impl Into<String>, button: bool) -> Self {
        Self {
            text: text.into(),
            button,
        }
    }

    pub fn available(version: &str, mode: &Mode) -> Self {
        if *mode == Mode::Notify {
            Self::new(format!("Version {version} is available on GitHub."), false)
        } else {
            Self::new(format!("Version {version} is available."), true)
        }
    }

    pub fn downloading() -> Self {
        Self::new("Downloading the update...", false)
    }

    pub fn installing() -> Self {
        Self::new("Installing the update...", false)
    }

    pub fn failed() -> Self {
        Self::new("The update did not install. Try again later.", true)
    }

    /// HomeBase said no for now.
    pub fn refused() -> Self {
        Self::new("HomeBase cannot install it now. Try again later.", true)
    }

    /// HomeBase said yes and then did nothing. It is not asked again in this run.
    pub fn abandoned() -> Self {
        Self::new("The update did not install. Try again later.", false)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    /// A fresh folder under the system temp folder, removed on drop.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("countdown-update-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn three_modes() {
        const URL: &str = "http://127.0.0.1:4300/hub/v1";
        let managed = Mode::Managed {
            port: 4300,
            token: "t0k".into(),
        };
        let decide = |a, b, c, d| Mode::decide(a, b, c, d);
        for (homebase, expected) in [(None, true), (Some("0"), true), (Some(""), true)] {
            let mode = decide(homebase, Some("1"), Some(URL), Some("t0k"));
            assert_eq!(mode == Mode::Standalone, expected, "{homebase:?}");
        }
        assert!(decide(Some("1"), Some("1"), Some(URL), Some("t0k")) == managed);
        for (desktop, url, token) in [
            (None, Some(URL), Some("t0k")),
            (Some("0"), Some(URL), Some("t0k")),
            (Some("1"), None, Some("t0k")),
            (Some("1"), Some("http://evil.test/hub/v1"), Some("t0k")),
            (Some("1"), Some(URL), None),
            (Some("1"), Some(URL), Some("")),
            (Some("1"), Some(URL), Some("a\r\nX: y")),
        ] {
            assert!(decide(Some("1"), desktop, url, token) == Mode::Notify);
        }
    }

    #[test]
    fn versions() {
        for good in ["0", "1.2.3", "10.0.0.1", "01.2"] {
            assert!(valid_version(good), "{good}");
        }
        let long = "1".repeat(33);
        for bad in [
            "", ".", "1.", ".1", "1..2", "1.2-rc", "v1.2", " 1", "1,2", &long,
        ] {
            assert!(!valid_version(bad), "{bad}");
        }
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("2", "1.9"));
        assert!(is_newer("99999999999999999999999.0", "1.0"));
        for (candidate, current) in [
            ("1.0.0", "1.0.0"),
            ("1.0", "1.0.0"),
            ("01.0.0", "1.0.0"),
            ("0.9.0", "1.0.0"),
            ("2.0.0-beta", "1.0.0"),
            ("2.0.0", "junk"),
        ] {
            assert!(!is_newer(candidate, current), "{candidate} {current}");
        }
    }

    #[test]
    fn only_a_complete_config_has_a_key() {
        let entry = |pubkey: &str, url: &str| json!({ "pubkey": pubkey, "endpoints": [url] });
        let url = "https://example.test/latest.json";
        assert_eq!(
            configured_pubkey(Some(&entry("a2V5", url))).as_deref(),
            Some("a2V5")
        );
        for bad in [
            entry(PUBKEY_PLACEHOLDER, url),
            entry("", url),
            entry("a2V5", "http://example.test/latest.json"),
            json!({ "pubkey": "a2V5", "endpoints": [] }),
            json!({ "pubkey": "a2V5" }),
            json!({ "endpoints": [url] }),
            json!(null),
        ] {
            assert_eq!(configured_pubkey(Some(&bad)), None, "{bad}");
        }
        assert_eq!(configured_pubkey(None), None);
    }

    #[test]
    fn the_shipped_config_is_complete_apart_from_the_key() {
        let overlay: Value = serde_json::from_str(include_str!(
            "../../../../src-tauri/tauri.updater.conf.json"
        ))
        .unwrap();
        let mut entry = overlay["plugins"]["updater"].clone();
        assert_eq!(overlay["bundle"]["createUpdaterArtifacts"], true);
        assert_eq!(entry["windows"]["installMode"], "passive");
        assert_eq!(entry["requireSignedVersion"], true);
        entry["pubkey"] = Value::from("a2V5");
        assert!(configured_pubkey(Some(&entry)).is_some());
    }

    #[test]
    fn only_a_mode_that_can_install_has_the_button() {
        let notify = Notice::available("1.1.0", &Mode::Notify);
        assert_eq!(notify.text, "Version 1.1.0 is available on GitHub.");
        assert!(!notify.button);
        let standalone = Notice::available("1.1.0", &Mode::Standalone);
        assert_eq!(standalone.text, "Version 1.1.0 is available.");
        assert!(standalone.button);
        assert!(Notice::failed().button && Notice::refused().button);
        assert!(!Notice::abandoned().button);
    }
}
