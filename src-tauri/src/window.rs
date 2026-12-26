//! The main window: bringing it forward, and telling the X from a stop.
//!
//! The X, Alt+F4 and the taskbar send `WM_SYSCOMMAND` with `SC_CLOSE`. HomeBase
//! sends `WM_CLOSE` directly. During a countdown the former only minimizes.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, UserAttentionType, WebviewWindow};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{SC_CLOSE, SC_MINIMIZE, WM_NCDESTROY, WM_SYSCOMMAND},
    },
};

pub const MAIN: &str = "main";
const SUBCLASS_ID: usize = 1;

static COUNTDOWN_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_countdown_active(active: bool) {
    COUNTDOWN_ACTIVE.store(active, Ordering::SeqCst);
}

pub fn countdown_active() -> bool {
    COUNTDOWN_ACTIVE.load(Ordering::SeqCst)
}

/// Must run on the main thread, which owns the window.
pub fn keep_running_on_close(window: &WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    let hwnd = window.hwnd()?;
    // SAFETY: `hwnd` is a live window of this thread and `subclass` has the
    // required signature. It removes itself when the window is destroyed.
    let installed = unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0) };
    installed
        .ok()
        .map_err(|error| format!("could not watch the window: {error}").into())
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let mut wparam = wparam;
    // The low four bits of the system command are used by Windows itself.
    if message == WM_SYSCOMMAND && wparam.0 & 0xFFF0 == SC_CLOSE as usize && countdown_active() {
        wparam = WPARAM(SC_MINIMIZE as usize);
    }
    if message == WM_NCDESTROY {
        // SAFETY: called from the subclass procedure of this window. A failure
        // leaves nothing to clean up.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID) };
    }
    // SAFETY: passes the message on with the arguments Windows gave.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

pub fn bring_to_front(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    // Each step is best effort: Windows may refuse to move focus.
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

pub fn request_attention(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        // Only a hint; the countdown does not depend on it.
        let _ = window.request_user_attention(Some(UserAttentionType::Critical));
    }
}
