//! Looking up processes: parents, creation times and program descriptions.

use countdown_core::apps::ancestor_chain;
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
};
use windows::{
    core::{HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE},
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                GetCurrentProcessId, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    },
};

/// A handle that is closed when dropped.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed only here.
        // Nothing useful can be done if closing fails.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open(pid: u32) -> Option<Handle> {
    // SAFETY: asks for query access only.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .ok()
        .map(Handle)
}

fn parents() -> windows::core::Result<HashMap<u32, u32>> {
    // SAFETY: takes a snapshot of the process list.
    let snapshot = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut map = HashMap::new();
    // SAFETY: the snapshot is open and `entry` has its size set.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while more.is_ok() {
        map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    Ok(map)
}

fn created(pid: u32) -> Option<u64> {
    let process = open(pid)?;
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: the handle is open and all four pointers are valid.
    unsafe { GetProcessTimes(process.0, creation, exit, kernel, user) }.ok()?;
    Some((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}

/// This process and whatever started it, such as HomeBase. Closing any of those
/// would end this program and with it the shutdown.
pub fn own_chain() -> windows::core::Result<HashSet<u32>> {
    let parents = parents()?;
    // SAFETY: the call has no preconditions.
    let own = unsafe { GetCurrentProcessId() };
    Ok(ancestor_chain(
        own,
        |pid| parents.get(&pid).copied(),
        created,
    ))
}

fn image_path(pid: u32) -> Option<HSTRING> {
    let process = open(pid)?;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is passed with its length, which the call updates.
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    let path = String::from_utf16_lossy(buffer.get(..length as usize)?);
    Some(HSTRING::from(path))
}

/// The "file description" from the program's version information.
pub fn description(pid: u32) -> Option<String> {
    let path = image_path(pid)?;
    let path = PCWSTR(path.as_ptr());
    // SAFETY: `path` points into a string that lives to the end of this function.
    let size = unsafe { GetFileVersionInfoSizeW(path, None) };
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` has the size that was asked for.
    unsafe { GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()) }.ok()?;

    let translation = query(&data, r"\VarFileInfo\Translation", 1)?;
    let [a, b, c, d] = *translation.first_chunk::<4>()?;
    let language = u16::from_le_bytes([a, b]);
    let codepage = u16::from_le_bytes([c, d]);
    let key = format!(r"\StringFileInfo\{language:04x}{codepage:04x}\FileDescription");
    let (units, _) = query(&data, &key, 2)?.as_chunks::<2>();
    let text: Vec<u16> = units
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    let text = String::from_utf16_lossy(&text).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// One value of a version block. `unit` is the size of what the length counts.
fn query<'a>(block: &'a [u8], key: &str, unit: usize) -> Option<&'a [u8]> {
    let key = HSTRING::from(key);
    let mut value: *mut c_void = std::ptr::null_mut();
    let mut length = 0u32;
    // SAFETY: `block` was filled by GetFileVersionInfoW and the pointers are valid.
    let found = unsafe {
        VerQueryValueW(
            block.as_ptr().cast(),
            PCWSTR(key.as_ptr()),
            &mut value,
            &mut length,
        )
    };
    if !found.as_bool() || value.is_null() {
        return None;
    }
    // The value must lie inside the block; check rather than trust the file.
    let start = (value as usize).checked_sub(block.as_ptr() as usize)?;
    block.get(start..start.checked_add((length as usize).checked_mul(unit)?)?)
}
