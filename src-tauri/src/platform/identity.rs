//! The application id that notifications are shown under.

use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ},
        UI::Shell::SetCurrentProcessExplicitAppUserModelID,
    },
};

pub fn register(id: &str, display_name: &str) -> windows::core::Result<()> {
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
    let value = HSTRING::from("DisplayName");
    let data: Vec<u16> = display_name.encode_utf16().chain([0]).collect();
    let bytes = std::mem::size_of_val(data.as_slice()) as u32;
    // SAFETY: the strings and `data` outlive the call, and `bytes` is the size
    // of `data` including its terminator.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            bytes,
        )
    }
    .ok()?;
    // SAFETY: the string outlives the call.
    unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) }
}
