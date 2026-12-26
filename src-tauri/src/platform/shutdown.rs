//! Running `shutdown.exe` from the system folder.

use crate::log;
use countdown_core::{
    action::Action,
    command::{self, Failure},
};
use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::Command,
};
use windows::Win32::System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW};

pub fn run(action: Action, force: bool, dry_run: bool) -> Result<(), Failure> {
    let args = command::args(action, force);
    if dry_run {
        log!("Dry run: would run {} {}", command::PROGRAM, args.join(" "));
        return Ok(());
    }
    let fail = |detail: String| Failure::new(action, force, detail);
    let program = system_directory()
        .ok_or_else(|| fail("The Windows system folder was not found.".into()))?
        .join(command::PROGRAM);
    let status = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map_err(|error| fail(format!("Could not be run: {error}")))?;
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(fail(format!("Exit code {code}"))),
        None => Err(fail("Ended without an exit code".into())),
    }
}

fn system_directory() -> Option<PathBuf> {
    let mut buffer = [0u16; 320];
    // SAFETY: the buffer is passed with its length.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    let path = buffer.get(..length).filter(|p| !p.is_empty())?;
    Some(OsString::from_wide(path).into())
}
