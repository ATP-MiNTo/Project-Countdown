//! `--install-update`: HomeBase stopped the program and runs it again to install
//! the saved update. The host supplies the lock and starts the installer.

use super::{is_newer, signature, store};
use std::path::Path;

pub const FLAG: &str = "--install-update";

/// Exit codes HomeBase reads.
pub const DONE: u8 = 0;
pub const FAILED: u8 = 1;
pub const ALREADY_OPEN: u8 = 75;
pub const NOTHING_TO_INSTALL: u8 = 76;

/// The single-instance lock, which the host holds until it exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Held,
    AnotherCopy,
    Unavailable,
}

pub fn requested(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().skip(1).any(|arg| arg == FLAG)
}

pub struct Install<'a> {
    pub homebase: bool,
    /// `None` when this build cannot update.
    pub pubkey: Option<&'a str>,
    /// The `update` folder.
    pub dir: Option<&'a Path>,
    pub current: &'a str,
}

impl Install<'_> {
    /// `hand_off` gets the update folder, the verified installer and a way to
    /// verify it again. `log` only ever gets fixed text.
    pub fn run(
        &self,
        lock: impl FnOnce() -> Lock,
        hand_off: impl FnOnce(&Path, &[u8], &dyn Fn(&[u8]) -> bool) -> bool,
        mut log: impl FnMut(&str),
    ) -> u8 {
        log("install: started");
        if !self.homebase {
            log("install: failed");
            return FAILED;
        }
        // Before anything is read or removed.
        match lock() {
            Lock::Held => {}
            Lock::AnotherCopy => {
                log("install: another copy is open");
                return ALREADY_OPEN;
            }
            Lock::Unavailable => {
                log("install: failed");
                return FAILED;
            }
        }
        let (Some(pubkey), Some(dir)) = (self.pubkey, self.dir) else {
            log("install: failed");
            return FAILED;
        };
        let saved = store::record(dir)
            .filter(|record| is_newer(&record.version, self.current))
            .and_then(|record| Some((store::installer(dir)?, record)));
        let verified = saved.filter(|(bytes, record)| {
            signature::verify(bytes, &record.signature, pubkey, &record.version)
        });
        let Some((bytes, record)) = verified else {
            store::remove(dir);
            log("install: nothing to install");
            return NOTHING_TO_INSTALL;
        };
        log("install: verified");
        let verify =
            |data: &[u8]| signature::verify(data, &record.signature, pubkey, &record.version);
        if hand_off(dir, &bytes, &verify) {
            log("install: handed off");
            DONE
        } else {
            log("install: failed");
            FAILED
        }
    }
}

/// The variables the installer gets, and nothing else.
const ENV_ALLOW: &[&str] = &[
    "SystemRoot",
    "SystemDrive",
    "windir",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "LOCALAPPDATA",
    "APPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "USERNAME",
    "PATH",
    "PATHEXT",
    "ComSpec",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramData",
    "PUBLIC",
    "OS",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
];

/// Passive install of an update. No `/R`: HomeBase starts the program again.
pub fn command_line(installer: &str) -> String {
    format!("\"{installer}\" /P /UPDATE")
}

/// A Windows Unicode environment block: `NAME=value` entries in name order, each
/// ended by a NUL, then one more NUL.
pub fn environment_block(vars: impl IntoIterator<Item = (String, String)>) -> Vec<u16> {
    let mut kept: Vec<(String, String)> = vars
        .into_iter()
        .filter(|(name, _)| ENV_ALLOW.iter().any(|a| a.eq_ignore_ascii_case(name)))
        .collect();
    kept.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    kept.dedup_by_key(|(name, _)| name.to_ascii_uppercase());
    let mut block = Vec::new();
    for (name, value) in kept {
        block.extend(format!("{name}={value}").encode_utf16());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            signature::tests::{BYTES, PUBKEY, SIGNATURE},
            store::Record,
            tests::TempDir,
        },
        *,
    };
    use std::cell::Cell;

    fn save(dir: &Path, version: &str, bytes: &[u8]) {
        let record = Record {
            version: version.into(),
            signature: SIGNATURE.into(),
        };
        assert!(store::save(dir, &record, bytes));
    }

    /// Returns the exit code and whether the installer was started.
    fn run(dir: &Path, current: &str, lock: Lock, started_ok: bool) -> (u8, bool) {
        let started = Cell::new(false);
        let install = Install {
            homebase: true,
            pubkey: Some(PUBKEY),
            dir: Some(dir),
            current,
        };
        let code = install.run(
            || lock,
            |_, bytes, verify| {
                assert_eq!(bytes, BYTES);
                assert!(verify(bytes) && !verify(b"other"));
                started.set(true);
                started_ok
            },
            |_| {},
        );
        (code, started.get())
    }

    #[test]
    fn finds_the_flag() {
        let args = |list: &[&str]| requested(list.iter().map(ToString::to_string));
        assert!(args(&["app.exe", "--install-update"]));
        assert!(!args(&["--install-update"]));
        assert!(!args(&["app.exe", "--port", "1"]));
    }

    #[test]
    fn hands_over_a_newer_verified_update_and_keeps_it() {
        let t = TempDir::new("install-good");
        save(&t.0, "9.9.9", BYTES);
        assert_eq!(run(&t.0, "1.0.0", Lock::Held, true), (DONE, true));
        assert!(store::record(&t.0).is_some());
        assert_eq!(run(&t.0, "1.0.0", Lock::Held, false), (FAILED, true));
        assert!(store::record(&t.0).is_some());
    }

    #[test]
    fn nothing_to_install_removes_the_files() {
        let t = TempDir::new("install-nothing");
        assert_eq!(
            run(&t.0, "1.0.0", Lock::Held, true),
            (NOTHING_TO_INSTALL, false)
        );
        for (version, bytes, current) in [
            ("9.9.9", BYTES, "9.9.9"),
            ("9.9.9", &b"tampered"[..], "1.0.0"),
            // A genuine file claimed to be a later version.
            ("10.0.0", BYTES, "1.0.0"),
        ] {
            save(&t.0, version, bytes);
            assert_eq!(
                run(&t.0, current, Lock::Held, true),
                (NOTHING_TO_INSTALL, false),
                "{version} {current}"
            );
            assert_eq!(store::record(&t.0), None);
        }
    }

    #[test]
    fn touches_nothing_without_the_lock_or_outside_homebase() {
        let t = TempDir::new("install-locked");
        save(&t.0, "9.9.9", b"tampered");
        assert_eq!(
            run(&t.0, "1.0.0", Lock::AnotherCopy, true),
            (ALREADY_OPEN, false)
        );
        assert_eq!(run(&t.0, "1.0.0", Lock::Unavailable, true), (FAILED, false));
        let mut install = Install {
            homebase: false,
            pubkey: Some(PUBKEY),
            dir: Some(&t.0),
            current: "1.0.0",
        };
        let never = |_: &Path, _: &[u8], _: &dyn Fn(&[u8]) -> bool| unreachable!();
        assert_eq!(install.run(|| unreachable!(), never, |_| {}), FAILED);
        install.homebase = true;
        install.pubkey = None;
        assert_eq!(install.run(|| Lock::Held, never, |_| {}), FAILED);
        assert!(store::record(&t.0).is_some());
    }

    fn entries(block: &[u16]) -> Vec<String> {
        let text = String::from_utf16(block).unwrap();
        text.split('\0').map(str::to_owned).collect()
    }

    #[test]
    fn the_installer_gets_fixed_arguments_and_a_small_environment() {
        assert_eq!(
            command_line(r"C:\a b\update\install.exe"),
            r#""C:\a b\update\install.exe" /P /UPDATE"#
        );
        let vars = [
            ("HOMEBASE", "1"),
            ("HOMEBASE_HUB_TOKEN", "secret"),
            ("SECRET", "x"),
            ("temp", r"C:\T"),
            ("Path", r"C:\Windows"),
            ("PATH", "again"),
        ];
        let block = environment_block(vars.map(|(k, v)| (k.to_string(), v.to_string())));
        assert_eq!(entries(&block), [r"Path=C:\Windows", r"temp=C:\T", "", ""]);
        assert_eq!(environment_block([]), [0, 0]);
    }
}
