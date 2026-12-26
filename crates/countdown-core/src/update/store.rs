//! The saved update in the app's own `update` folder: the installer, a record of
//! its version and signature, and the copy that install mode runs.

use super::{is_newer, valid_version};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

const BYTES: &str = "pending.bin";
const RECORD: &str = "pending.json";
/// The verified installer that install mode starts.
pub const INSTALLER: &str = "install.exe";

pub const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RECORD: u64 = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    pub signature: String,
}

/// Writes a temporary file and renames it, so no reader sees half a file.
pub fn write(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!("{name}.tmp"));
    let written = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, dir.join(name)));
    if written.is_err() {
        let _ = fs::remove_file(temp);
    }
    written
}

/// At most `limit` bytes of a file. A longer one reads as nothing.
fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// On failure nothing is left behind.
pub fn save(dir: &Path, record: &Record, installer: &[u8]) -> bool {
    remove(dir);
    let size = installer.len() as u64;
    let Ok(json) = serde_json::to_vec(record) else {
        return false;
    };
    // The record goes last: it says that the file beside it is whole.
    let saved = size > 0
        && size <= MAX_BYTES
        && json.len() as u64 <= MAX_RECORD
        && write(dir, BYTES, installer).is_ok()
        && write(dir, RECORD, &json).is_ok();
    if !saved {
        remove(dir);
    }
    saved
}

pub fn record(dir: &Path) -> Option<Record> {
    let record: Record = serde_json::from_slice(&read(&dir.join(RECORD), MAX_RECORD)?).ok()?;
    valid_version(&record.version).then_some(record)
}

pub fn installer(dir: &Path) -> Option<Vec<u8>> {
    read(&dir.join(BYTES), MAX_BYTES).filter(|bytes| !bytes.is_empty())
}

pub fn remove(dir: &Path) {
    for name in [BYTES, RECORD, INSTALLER] {
        let _ = fs::remove_file(dir.join(name));
        let _ = fs::remove_file(dir.join(format!("{name}.tmp")));
    }
}

/// At a normal start: drops what is installed already or cannot be used.
pub fn tidy(dir: &Path, current: &str) {
    let useful =
        record(dir).is_some_and(|r| is_newer(&r.version, current)) && dir.join(BYTES).is_file();
    if useful {
        // The next install writes it again from the checked bytes.
        let _ = fs::remove_file(dir.join(INSTALLER));
    } else {
        remove(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::TempDir, *};

    fn record_of(version: &str) -> Record {
        Record {
            version: version.into(),
            signature: "sig".into(),
        }
    }

    #[test]
    fn saves_reads_and_removes() {
        let t = TempDir::new("store");
        assert_eq!(record(&t.0), None);
        assert!(save(&t.0, &record_of("1.1.0"), b"installer"));
        assert_eq!(record(&t.0), Some(record_of("1.1.0")));
        assert_eq!(installer(&t.0).as_deref(), Some(&b"installer"[..]));
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2);
        remove(&t.0);
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
        assert!(!save(&t.0, &record_of("1.1.0"), b""));
        let long = Record {
            version: "1".into(),
            signature: "s".repeat(MAX_RECORD as usize),
        };
        assert!(!save(&t.0, &long, b"x"));
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
    }

    #[test]
    fn damaged_records_read_as_nothing() {
        let t = TempDir::new("damaged");
        fs::create_dir_all(&t.0).unwrap();
        let huge = format!(
            r#"{{"version":"1","signature":"{}"}}"#,
            "s".repeat(MAX_RECORD as usize)
        );
        for text in [
            "",
            "{",
            r#"{"version":"1.1.0","signa"#,
            r#"{"version":"1.1.0"}"#,
            r#"{"version":3,"signature":"s"}"#,
            r#"{"version":"../x","signature":"s"}"#,
            &huge,
        ] {
            fs::write(t.0.join(RECORD), text).unwrap();
            assert_eq!(record(&t.0), None, "{text:.40}");
        }
        // A folder where a file belongs.
        fs::create_dir(t.0.join(BYTES)).unwrap();
        assert_eq!(installer(&t.0), None);
    }

    #[test]
    fn a_start_keeps_only_a_newer_update() {
        let t = TempDir::new("tidy");
        tidy(&t.0, "1.0.0");
        for (saved, kept) in [("1.1.0", true), ("1.0.0", false), ("0.9.0", false)] {
            assert!(save(&t.0, &record_of(saved), b"x"));
            fs::write(t.0.join(INSTALLER), b"x").unwrap();
            tidy(&t.0, "1.0.0");
            assert_eq!(record(&t.0).is_some(), kept, "{saved}");
            assert!(!t.0.join(INSTALLER).exists());
        }
        fs::write(t.0.join(RECORD), "{").unwrap();
        fs::write(t.0.join(BYTES), "x").unwrap();
        tidy(&t.0, "1.0.0");
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
        // A record without its file.
        assert!(save(&t.0, &record_of("1.1.0"), b"x"));
        fs::remove_file(t.0.join(BYTES)).unwrap();
        tidy(&t.0, "1.0.0");
        assert_eq!(record(&t.0), None);
    }
}
