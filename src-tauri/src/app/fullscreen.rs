use tauri::{Monitor, WebviewWindow};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect,
    GetWindowThreadProcessId, IsWindowVisible, IsZoomed,
};
use windows::core::{BOOL, PWSTR};

/// Screenshot and screen-recording tools paint a transient, topmost overlay
/// over the whole monitor. That looks exactly like a fullscreen app to
/// `foreground_is_fullscreen`, but the notch must not disappear while the
/// user frames a capture — the capture overlay is the thing being used, not
/// content the notch should step aside for.
const CAPTURE_PROCESSES: &[&str] = &[
    "snippingtool.exe",
    "screenclippinghost.exe",
    "screensketch.exe",
    "snipandsketch.exe",
    "screenclip.exe",
    "sharex.exe",
    "lightshot.exe",
    "greenshot.exe",
    "flameshot.exe",
    "picpick.exe",
    "screenpresso.exe",
    "snagit32.exe",
    "snagiteditor.exe",
    "gyazo.exe",
    "obs32.exe",
    "obs64.exe",
    "gamebar.exe",
    "gamebarftserver.exe",
    "nvidia share.exe",
    "nvidia overlay.exe",
    "captura.exe",
    "fscapture.exe",
];

/// Windows' own switchers are topmost, full-monitor windows, so
/// `foreground_is_fullscreen` read them as a fullscreen app: every Alt+Tab
/// hid the notch for as long as the switcher was up and it blinked back a
/// few hundred milliseconds later. They are shell chrome, not content, and
/// never count.
const SWITCHER_CLASSES: &[&str] = &[
    // Win 11 Alt+Tab, Task View and the virtual-desktop switcher.
    "XamlExplorerHostIslandWindow",
    // Win 11 shell surface host (start, search, quick settings).
    "ApplicationManager_DesktopShellWindow",
    // Win 10 Alt+Tab and Task View.
    "MultitaskingViewFrame",
    "TaskSwitcherWnd",
    "TaskSwitcherOverlayWnd",
    // The shell's foreground-activation helper, up for a moment on a switch.
    "ForegroundStaging",
    // Win+Space input-language switcher.
    "Shell_InputSwitchTopLevelWindow",
];

/// Processes that are the Windows shell itself. A window one of them owns is
/// chrome (switchers, flyouts, the desktop), never an app to step aside for.
/// The switchers live in `explorer.exe` on every Windows 11 build; Search
/// paints a full-monitor window over everything when opened, too.
const SHELL_PROCESSES: &[&str] = &[
    "explorer.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
];

pub fn cursor_position() -> Option<POINT> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point).ok()? };
    Some(point)
}

pub fn foreground_is_fullscreen(window: &WebviewWindow) -> bool {
    // The shell's answer is machine-wide, not about the app in front: a
    // maximized browser or a video site can leave it at QUNS_BUSY while
    // nothing covers the screen. Trusting that hid the notch under a normal
    // maximized window, so only an exclusive D3D app — which has no window
    // rectangle to read — counts from the shell here.
    if shell_reports_d3d_fullscreen() {
        return true;
    }

    let Ok(Some(monitor)) = window.primary_monitor() else {
        return false;
    };

    foreground_window()
        .map(|hwnd| covers_monitor(hwnd, &monitor))
        .unwrap_or(false)
}

/// True while a known screenshot/screen-recording overlay has a visible
/// full-monitor window. The notch polls this before hiding for fullscreen and
/// before stepping its hover machine, so a capture never collapses it.
pub fn capture_overlay_active(window: &WebviewWindow) -> bool {
    let Ok(Some(monitor)) = window.primary_monitor() else {
        return false;
    };

    let mut search = CaptureSearch {
        monitor: &monitor,
        found: false,
    };

    unsafe {
        let _ = EnumWindows(
            Some(find_capture_window),
            LPARAM(&mut search as *mut CaptureSearch as isize),
        );
    }

    search.found
}

struct CaptureSearch<'a> {
    monitor: &'a Monitor,
    found: bool,
}

unsafe extern "system" fn find_capture_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = unsafe { &mut *(lparam.0 as *mut CaptureSearch<'_>) };

    if search.found {
        return BOOL(0);
    }

    if !unsafe { IsWindowVisible(hwnd).as_bool() } || !covers_monitor(hwnd, search.monitor) {
        return BOOL(1);
    }

    if process_name(hwnd).is_some_and(|name| CAPTURE_PROCESSES.contains(&name.as_str())) {
        search.found = true;
        return BOOL(0);
    }

    BOOL(1)
}

/// The lowercased executable name behind a window. Used only to recognise
/// capture overlays, so a failed lookup simply means "not a capture tool".
fn process_name(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result.ok()?;

        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        path.rsplit(['\\', '/']).next().map(str::to_ascii_lowercase)
    }
}

fn shell_reports_d3d_fullscreen() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) => state == QUNS_RUNNING_D3D_FULL_SCREEN,
            Err(_) => false,
        }
    }
}

fn foreground_window() -> Option<HWND> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == std::process::id() {
        return None;
    }

    if is_shell_window(hwnd) {
        return None;
    }

    // Alt+Tab, Win+Tab and Win+Space paint a full-monitor window for as long
    // as the keys are held. Counting them as fullscreen is what hid the notch
    // on every window switch.
    if is_shell_owned(hwnd) {
        return None;
    }

    if unsafe { IsZoomed(hwnd).as_bool() } {
        return None;
    }

    Some(hwnd)
}

/// True for a window the shell owns: a known switcher class, or any window
/// whose process is the shell. A failed process lookup still leaves the class
/// check, so a switcher we can see by name is never counted.
fn is_shell_owned(hwnd: HWND) -> bool {
    if class_name(hwnd).is_some_and(|class| is_switcher_class(&class)) {
        return true;
    }
    process_name(hwnd).is_some_and(|name| SHELL_PROCESSES.contains(&name.as_str()))
}

fn is_switcher_class(class: &str) -> bool {
    SWITCHER_CLASSES
        .iter()
        .any(|known| class.eq_ignore_ascii_case(known))
}

fn class_name(hwnd: HWND) -> Option<String> {
    let mut buffer = [0u16; 64];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if length <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

fn covers_monitor(hwnd: HWND, monitor: &Monitor) -> bool {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return false;
    }

    let position = monitor.position();
    let size = monitor.size();
    let right = position.x + size.width as i32;
    let bottom = position.y + size.height as i32;

    rect.left <= position.x + 2
        && rect.top <= position.y + 2
        && rect.right >= right - 2
        && rect.bottom >= bottom - 2
}

fn is_shell_window(hwnd: HWND) -> bool {
    matches!(
        class_name(hwnd).as_deref(),
        Some("Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_switcher_is_not_a_fullscreen_app() {
        // The Win 11 Alt+Tab / Task View host, as measured on the shell.
        assert!(is_switcher_class("XamlExplorerHostIslandWindow"));
        assert!(is_switcher_class("ForegroundStaging"));
        assert!(is_switcher_class("MultitaskingViewFrame"));
        // The class compare is case-insensitive.
        assert!(is_switcher_class("xamlexplorerhostislandwindow"));
        // A real app window still counts.
        assert!(!is_switcher_class("Chrome_WidgetWin_1"));
        assert!(!is_switcher_class("ApplicationFrameWindow"));
        assert!(!is_switcher_class(""));
    }

    #[test]
    fn only_shell_processes_are_shell_owned() {
        assert!(SHELL_PROCESSES.contains(&"explorer.exe"));
        assert!(SHELL_PROCESSES.contains(&"shellexperiencehost.exe"));
        assert!(SHELL_PROCESSES.contains(&"searchhost.exe"));
        assert!(!SHELL_PROCESSES.contains(&"chrome.exe"));
    }
}
