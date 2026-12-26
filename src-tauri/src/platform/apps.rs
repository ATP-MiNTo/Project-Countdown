//! Asking open apps to quit, the way their own close button would.

use super::process;
use crate::{controller::Controller, log};
use countdown_core::apps::{group, WindowState};
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    sync::Arc,
    thread,
    time::Duration,
};
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW,
            GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW, GWL_EXSTYLE,
            GW_OWNER, WM_CLOSE, WS_EX_TOOLWINDOW,
        },
    },
};

const POLL: Duration = Duration::from_millis(250);
const FRAME_HOST: &str = "Application Frame Host";
/// The desktop and the taskbars.
const SHELL_CLASSES: [&str; 4] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
];

struct Target {
    hwnd: HWND,
    window: WindowState,
}

/// Works on its own thread until the closing phase of this timer ends.
pub fn ask_to_quit(controller: Arc<Controller>, generation: u64, dry_run: bool) {
    let spawned = thread::Builder::new()
        .name("closing-apps".into())
        .spawn(move || {
            if controller.is_closing(generation) {
                run(&controller, generation, dry_run);
            }
        });
    if let Err(error) = spawned {
        // The 30-second limit still applies.
        log!("Could not ask apps to close: {error}");
    }
}

fn run(controller: &Arc<Controller>, generation: u64, dry_run: bool) {
    let mut targets = match process::own_chain().and_then(|skip| find(&skip)) {
        Ok(targets) => targets,
        Err(error) => {
            log!("Could not list the open apps: {error}");
            return;
        }
    };
    let mut descriptions = HashMap::new();
    let pids: HashSet<u32> = targets.iter().map(|t| t.window.pid).collect();
    for pid in pids {
        match process::description(pid) {
            // Store apps share this host program, so each window is its own app.
            Some(name) if name == FRAME_HOST => {
                for target in targets.iter_mut().filter(|t| t.window.pid == pid) {
                    target.window.own_row = true;
                }
            }
            Some(name) => {
                descriptions.insert(pid, name);
            }
            None => {}
        }
    }

    for target in &mut targets {
        // The user may cancel while the requests are still going out.
        if !controller.is_closing(generation) {
            return;
        }
        if dry_run {
            log!("Dry run: would ask \"{}\" to close", target.window.title);
            continue;
        }
        // SAFETY: posting does not wait, and a stale handle only makes it fail.
        let posted = unsafe { PostMessageW(Some(target.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        target.window.asked = posted.is_ok();
    }

    while controller.is_closing(generation) {
        for target in targets.iter_mut().filter(|t| t.window.open) {
            target.window.open = still_open(target);
        }
        let windows: Vec<WindowState> = targets.iter().map(|t| t.window.clone()).collect();
        let rows = group(&windows, &descriptions);
        controller.change(|timer, now| timer.apps_update(generation, rows, now));
        thread::sleep(POLL);
    }
}

fn find(skip: &HashSet<u32>) -> windows::core::Result<Vec<Target>> {
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: `collect` only uses the pointer while EnumWindows runs, during
    // which `handles` is not otherwise touched.
    unsafe {
        EnumWindows(
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut handles) as isize),
        )
    }?;
    Ok(handles
        .into_iter()
        .filter_map(|hwnd| target(hwnd, skip))
        .collect())
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector passed to EnumWindows by `find`.
    let handles = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
    handles.push(hwnd);
    true.into()
}

/// The window as an app to close, unless it is not one.
fn target(hwnd: HWND, skip: &HashSet<u32>) -> Option<Target> {
    // SAFETY: these calls only read, and accept handles of closed windows.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) {
            return None;
        }
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
    }
    if is_cloaked(hwnd) || SHELL_CLASSES.contains(&class_name(hwnd).as_str()) {
        return None;
    }
    let pid = process_of(hwnd);
    if pid == 0 || skip.contains(&pid) {
        return None;
    }
    let mut title = [0u16; 512];
    // SAFETY: the buffer is passed with its length. For another process this
    // reads the stored title and sends no message.
    let length = unsafe { GetWindowTextW(hwnd, &mut title) };
    let title = String::from_utf16_lossy(title.get(..usize::try_from(length).ok()?)?);
    if title.is_empty() {
        return None;
    }
    Some(Target {
        hwnd,
        window: WindowState {
            pid,
            title,
            open: true,
            asked: true,
            own_row: false,
        },
    })
}

/// Hidden by Windows itself, as for suspended store apps.
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: the attribute is a 32-bit value and its size is passed.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast::<c_void>(),
            size_of::<u32>() as u32,
        )
    };
    result.is_ok() && cloaked != 0
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: the buffer is passed with its length.
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    let length = usize::try_from(length).unwrap_or_default();
    String::from_utf16_lossy(buffer.get(..length).unwrap_or_default())
}

fn process_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` is valid for writing; a closed window leaves it at zero.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Gone, reused by another process or hidden all count as closed.
fn still_open(target: &Target) -> bool {
    // SAFETY: both calls accept any handle value.
    let shown =
        unsafe { IsWindow(Some(target.hwnd)).as_bool() && IsWindowVisible(target.hwnd).as_bool() };
    shown && process_of(target.hwnd) == target.window.pid
}
