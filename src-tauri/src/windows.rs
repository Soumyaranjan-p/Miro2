//! Read-only view of the open windows, plus focus and raise helpers, for the
//! layout picker's app shelf. This module does not tile anything and does not
//! touch `crate::tiling`; it only answers "what is open?" and lets the frontend
//! bring one window forward.

use serde::Serialize;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, GW_OWNER, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_RESTORE, WS_EX_TOOLWINDOW,
};

/// One open, tileable window. `hwnd` comes back as a plain number so the
/// frontend can hand it straight back to `focus` / `raise`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
    pub process: String,
    pub minimized: bool,
}

/// At most this many windows are reported: the widest layout has four panes,
/// and the shelf shows four tiles.
const MAX_REPORTED: usize = 8;

struct Collector {
    windows: Vec<WindowInfo>,
    self_pid: u32,
}

/// The open windows, in the z-order the tiling engine also sees.
pub fn list() -> Vec<WindowInfo> {
    let mut collector = Collector {
        windows: Vec::with_capacity(MAX_REPORTED),
        self_pid: std::process::id(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(collect),
            LPARAM(&mut collector as *mut Collector as isize),
        );
    }
    collector.windows
}

/// Bring one window to the front and give it the keyboard.
pub fn focus(hwnd: i64) -> Result<(), String> {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return Err("window is not visible".to_string());
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// Put one window on top without taking focus. The picker raises the shelf in
/// reverse order before a tiling pass, so the backend's z-order matches the
/// shelf: tile one gets pane one.
pub fn raise(hwnd: i64) {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        if hwnd.0.is_null() {
            return;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let collector = unsafe { &mut *(lparam.0 as *mut Collector) };
    if collector.windows.len() >= MAX_REPORTED {
        return BOOL(0);
    }
    if let Some(info) = describe(hwnd, collector.self_pid) {
        collector.windows.push(info);
    }
    BOOL(1)
}

fn describe(hwnd: HWND, self_pid: u32) -> Option<WindowInfo> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 || pid == self_pid {
        return None;
    }
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return None;
    }
    if is_cloaked(hwnd) {
        return None;
    }

    let title = window_title(hwnd);
    if title.trim().is_empty() {
        return None;
    }
    let process = process_name(pid);
    if process.is_empty() {
        return None;
    }

    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if style & WS_EX_TOOLWINDOW.0 != 0 {
        return None;
    }
    let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
    if owned {
        return None;
    }
    let class = window_class(hwnd);
    if matches!(
        class.as_str(),
        "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "WorkerW"
    ) {
        return None;
    }

    Some(WindowInfo {
        hwnd: hwnd.0 as i64,
        title,
        process,
        minimized: unsafe { IsIconic(hwnd).as_bool() },
    })
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    result.is_ok() && cloaked != 0
}

fn process_name(pid: u32) -> String {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = vec![0u16; 260];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if !ok {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..size as usize]);
        path.rsplit('\\').next().unwrap_or(&path).to_string()
    }
}

fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..len as usize])
}

fn window_title(hwnd: HWND) -> String {
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let read = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..read.max(0) as usize])
}
