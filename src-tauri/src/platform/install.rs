//! The Windows side of install mode: the single-instance lock and the installer.

use countdown_core::update::{
    install::{command_line, environment_block, Lock},
    store,
};
use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
};
use windows::{
    core::{HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS},
        Storage::FileSystem::FILE_SHARE_READ,
        System::Threading::{
            CreateMutexW, CreateProcessW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION,
            STARTUPINFOW,
        },
    },
};

/// Takes the mutex `tauri-plugin-single-instance` takes, and keeps it until the
/// program exits. A normal start meanwhile finds no window and just exits.
pub fn lock(identifier: &str) -> Lock {
    let name = HSTRING::from(format!("{identifier}-sim"));
    // SAFETY: the name outlives the call. The handle is deliberately never
    // closed: Windows releases it when the process ends.
    match unsafe { CreateMutexW(None, false, &name) } {
        // SAFETY: reads the error of the call just made.
        Ok(_) if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS => Lock::AnotherCopy,
        Ok(_) => Lock::Held,
        // A copy run by another user or as administrator.
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => Lock::AnotherCopy,
        Err(_) => Lock::Unavailable,
    }
}

/// Writes the verified installer and starts it. The file that runs is the file
/// checked: it is read back through a handle that lets nobody else change it,
/// and that handle is held until the process exists.
pub fn start_installer(dir: &Path, bytes: &[u8], verify: &dyn Fn(&[u8]) -> bool) -> bool {
    if !dir.is_absolute() || store::write(dir, store::INSTALLER, bytes).is_err() {
        return false;
    }
    let path = dir.join(store::INSTALLER);
    let Some(path_text) = path.to_str().filter(|p| !p.contains('"')) else {
        return false;
    };
    let Ok(held) = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&path)
    else {
        return false;
    };
    let mut back = Vec::new();
    if (&held)
        .take(store::MAX_BYTES + 1)
        .read_to_end(&mut back)
        .is_err()
        || !verify(&back)
    {
        return false;
    }

    let application = HSTRING::from(path_text);
    // CreateProcessW may write to the command line, so it is a buffer of its own.
    let mut command: Vec<u16> = command_line(path_text).encode_utf16().chain([0]).collect();
    let folder: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let environment = environment_block(
        std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))),
    );
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: the strings and the environment block are NUL-terminated UTF-16
    // that outlives the call, the block is flagged as Unicode and no handles
    // are inherited.
    let started = unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            Some(environment.as_ptr().cast()),
            PCWSTR(folder.as_ptr()),
            &startup,
            &mut info,
        )
    };
    drop(held);
    if started.is_err() {
        return false;
    }
    // SAFETY: both handles were just returned and are closed only here.
    unsafe {
        let _ = CloseHandle(info.hProcess);
        let _ = CloseHandle(info.hThread);
    }
    true
}
