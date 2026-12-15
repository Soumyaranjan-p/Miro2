//! Window tiling: a layout picked in the notch moves the open windows into it.
//!
//! The picker sends the layout as normalized rectangles. The windows are taken
//! in z-order — the one in front first — so the app the user just used lands in
//! the first pane.

use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, GetPixel, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW,
    RedrawWindow, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, keybd_event,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HWND_TOP, IsHungAppWindow, IsIconic, IsWindowVisible, IsZoomed,
    MINMAXINFO, SMTO_ABORTIFHUNG, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowPos, ShowWindow, WM_GETMINMAXINFO, WM_NULL, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

/// Space left between two windows, in pixels, so the edges read as separate.
/// Default gap used when the caller does not pass one.
const DEFAULT_GAP: i32 = 8;

/// Pane maximum: the widest layout is four panes across.
const MAX_WINDOWS: usize = 8;

/// Outer inset applied around the whole layout, in pixels.
const OUTER_MARGIN: i32 = 8;

/// Epsilon used to decide whether a normalized edge touches the work-area edge.
const EDGE_EPS: f64 = 1e-9;

/// Convert a caller-supplied gap (number or `Option`) into a concrete pixel
/// value. `None` becomes the default 8 px gap.
pub trait IntoGap {
    fn into_gap(self) -> i32;
}

impl IntoGap for i32 {
    fn into_gap(self) -> i32 {
        self
    }
}

impl IntoGap for u32 {
    fn into_gap(self) -> i32 {
        self as i32
    }
}

impl IntoGap for i64 {
    fn into_gap(self) -> i32 {
        self as i32
    }
}

impl<T: IntoGap> IntoGap for Option<T> {
    fn into_gap(self) -> i32 {
        self.map(|value| value.into_gap()).unwrap_or(DEFAULT_GAP)
    }
}

/// What a layout did, so the picker can say it out loud: the panes the layout
/// asked for, the windows it found, and the windows that took a pane.
/// `unfit` names the apps (process name, or title when unnamed) whose minimum
/// size still exceeds their cell after the grid lines were adjusted as far as
/// the work area allows — those windows overlap their neighbours.
#[derive(Clone, serde::Serialize)]
pub struct Applied {
    pub panes: usize,
    pub found: usize,
    pub moved: usize,
    #[serde(default)]
    pub unfit: Vec<String>,
}

/// Saved state of a window before tiling, so it can be restored.
#[derive(Clone, Copy)]
pub struct WindowSnapshot {
    pub hwnd: isize,
    pub minimized: bool,
    pub maximized: bool,
    pub frame: RECT,
}

static SNAPSHOTS: Mutex<Vec<WindowSnapshot>> = Mutex::new(Vec::new());

/// A rectangle's pixel bounds, for debug output.
#[derive(Clone, Copy, serde::Serialize)]
pub struct RectDebug {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Per-window placement record: target rect we asked for and the rect the
/// window actually ended up with. Lets the user see which apps refuse to resize.
#[derive(Clone, serde::Serialize)]
pub struct PlacementDebug {
    pub index: usize,
    pub hwnd: isize,
    pub title: String,
    pub target: RectDebug,
    pub actual: RectDebug,
    pub resized: bool,
    /// Smallest visible size the window will accept (px), from
    /// `WM_GETMINMAXINFO` refined by the size it actually kept.
    pub min_width: i32,
    pub min_height: i32,
    /// `ok` | `adjusted` (grid lines moved for this window's minimum) |
    /// `unfit` (still too big for its cell) | `black` (painted pure black
    /// even after a forced redraw) | `failed`.
    pub status: String,
    /// Black-window diagnosis: whether the UI thread looked hung, the DWM
    /// cloak reason word, how fast it answered a probe message, and the
    /// share of sampled screen pixels that were pure black before and after
    /// a forced redraw (`None` = not sampled, e.g. the window is iconic).
    pub hung: bool,
    pub cloaked: u32,
    pub responded_ms: Option<u32>,
    pub black_start_pct: Option<f64>,
    pub black_end_pct: Option<f64>,
}

/// A pane's position and size as fractions of the usable area, from 0 to 1.
/// Layouts are data: a list of these rectangles, not hardcoded row math.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize, PartialEq)]
pub struct NormRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Move the open windows into the picked layout. Returns what happened.
pub fn apply(layout: &[NormRect], gap: impl IntoGap) -> Result<Applied, String> {
    let (applied, _placements) = apply_impl(layout, gap, false)?;
    Ok(applied)
}

/// Same as `apply`, but also returns per-window target/actual rects for
/// debugging. Also prints them to stderr.
pub fn apply_debug(
    layout: &[NormRect],
    gap: impl IntoGap,
) -> Result<(Applied, Vec<PlacementDebug>), String> {
    apply_impl(layout, gap, true)
}

/// Restore windows to their pre-tiling state using the saved snapshot.
/// The snapshot is consumed: the next `apply` records a fresh one, so a
/// restore always returns to where the windows were before the *first*
/// layout of a tiling session, no matter how many layouts were tried
/// in between.
pub fn restore() -> Result<usize, String> {
    let snaps: Vec<WindowSnapshot> = {
        let mut guard = SNAPSHOTS.lock().expect("snapshots mutex");
        std::mem::take(&mut *guard)
    };
    let mut count = 0;
    for snap in &snaps {
        let hwnd = HWND(snap.hwnd as *mut _);
        if snap.minimized {
            let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
        } else {
            // A window the user maximized/minimized by hand while tiled
            // ignores plain `SetWindowPos` sizes; normalize first.
            if unsafe { IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() } {
                let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
            }
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    snap.frame.left,
                    snap.frame.top,
                    (snap.frame.right - snap.frame.left).max(1),
                    (snap.frame.bottom - snap.frame.top).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            if snap.maximized {
                let _ = unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
            }
        }
        count += 1;
    }
    Ok(count)
}

fn apply_impl(
    layout: &[NormRect],
    gap: impl IntoGap,
    debug: bool,
) -> Result<(Applied, Vec<PlacementDebug>), String> {
    if layout.is_empty() {
        return Err("layout has no panes".to_string());
    }
    if layout.len() > MAX_WINDOWS {
        return Err(format!("layout has more than {MAX_WINDOWS} panes"));
    }

    let gap = gap.into_gap().max(0);
    let windows = open_windows();
    let found = windows.len();
    // Windows uses a top-left origin, y growing downward, in physical screen
    // pixels. rcWork is already in that space, so no flip is needed (unlike
    // the macOS bottom-left origin this spec was ported from). The grid goes
    // on the monitor of the front-most window (the app the user just used),
    // falling back to the primary monitor.
    let work = match windows.first() {
        Some(hwnd) => work_area_for(*hwnd),
        None => work_area()?,
    };
    let base_panes = layout_rects(layout, work, OUTER_MARGIN, gap);
    let pane_count = base_panes.len();
    eprintln!(
        "[tiling] work area ({},{})-({},{}) | panes={} found={} gap={} margin={}",
        work.left, work.top, work.right, work.bottom, pane_count, found, gap, OUTER_MARGIN
    );

    // Save a restore snapshot before touching any window — but only the
    // first time. Reapplying a layout while already tiled must keep the
    // original positions, or Restore would return to the previous layout
    // instead of where the windows started. Windows first seen in a later
    // apply are appended with the rect they have now (their natural one).
    {
        let mut snaps = SNAPSHOTS.lock().expect("snapshots mutex");
        for hwnd in &windows {
            let key = hwnd.0 as isize;
            if snaps.iter().any(|snap| snap.hwnd == key) {
                continue;
            }
            let minimized = unsafe { IsIconic(*hwnd).as_bool() };
            let maximized = unsafe { IsZoomed(*hwnd).as_bool() };
            let mut frame = RECT::default();
            let _ = unsafe { GetWindowRect(*hwnd, &mut frame) };
            snaps.push(WindowSnapshot {
                hwnd: key,
                minimized,
                maximized,
                frame,
            });
        }
    }

    // Prepare: a maximized or minimized window refuses `SetWindowPos`
    // sizes (it keeps its maximized rect or its icon rect), so restore both
    // kinds first and wait until the shell has actually applied the restore
    // before measuring or moving anything.
    let mut restored = 0usize;
    for hwnd in &windows {
        let iconic = unsafe { IsIconic(*hwnd).as_bool() };
        let zoomed = unsafe { IsZoomed(*hwnd).as_bool() };
        if iconic || zoomed {
            let _ = unsafe { ShowWindow(*hwnd, SW_RESTORE) };
            restored += 1;
        }
        // Deliberately no SW_SHOW for hidden windows: `open_windows` only
        // returns tileable (visible or iconic) windows, and showing a
        // background app's hidden window here would pop it onto the
        // desktop whenever a layout is applied.
    }
    for _ in 0..24 {
        sleep(Duration::from_millis(25));
        let pending: Vec<HWND> = windows
            .iter()
            .copied()
            .filter(|hwnd| unsafe { IsIconic(*hwnd).as_bool() || IsZoomed(*hwnd).as_bool() })
            .collect();
        if pending.is_empty() {
            break;
        }
        for hwnd in &pending {
            let _ = unsafe { ShowWindow(*hwnd, SW_RESTORE) };
        }
    }
    eprintln!(
        "[tiling] restored {} minimized/maximized window(s) before tiling",
        restored
    );

    // Windows actually being tiled, strictly one-to-one by index.
    let assigned: Vec<HWND> = windows.iter().take(pane_count).copied().collect();

    // Each app's smallest acceptable visible size, asked politely before
    // anything moves. The grid lines bend around these (see
    // `adjust_layout_rects`) instead of letting an oversized window spill
    // over its neighbour.
    let mut mins: Vec<(i32, i32)> = assigned
        .iter()
        .map(|hwnd| window_min_visible_size(*hwnd))
        .collect();
    let (mut panes, mut unfit_idx) = adjust_layout_rects(layout, work, OUTER_MARGIN, gap, &mins);
    if panes.len() < assigned.len() {
        panes.resize(assigned.len(), base_panes.last().copied().unwrap_or(work));
    }

    let mut moved = 0;
    let mut placements: Vec<PlacementDebug> = Vec::with_capacity(assigned.len());
    let mut placed_ok: Vec<bool> = vec![false; assigned.len()];
    let mut actuals: Vec<RECT> = vec![RECT::default(); assigned.len()];

    for (index, hwnd) in assigned.iter().enumerate() {
        let hwnd = *hwnd;
        let rect = panes[index];
        let (ok, actual) = place_window(hwnd, rect);
        placed_ok[index] = ok;
        actuals[index] = actual;
    }

    // Read back each window's real size. An app whose enforced minimum is
    // bigger than its cell keeps that size no matter what `WM_GETMINMAXINFO`
    // claimed, so fold the measured size into the minimums and bend the
    // grid a second time, then re-place whatever moved.
    {
        let mut grew = false;
        for (index, hwnd) in assigned.iter().enumerate() {
            let target = panes[index];
            let actual = actuals[index];
            let aw = (actual.right - actual.left).max(1);
            let ah = (actual.bottom - actual.top).max(1);
            let tw = (target.right - target.left).max(1);
            let th = (target.bottom - target.top).max(1);
            if aw > tw + 1 && aw > mins[index].0 {
                mins[index].0 = aw;
                grew = true;
            }
            if ah > th + 1 && ah > mins[index].1 {
                mins[index].1 = ah;
                grew = true;
            }
            let _ = hwnd;
        }
        if grew {
            let (panes2, unfit2) = adjust_layout_rects(layout, work, OUTER_MARGIN, gap, &mins);
            for idx in unfit2 {
                if !unfit_idx.contains(&idx) {
                    unfit_idx.push(idx);
                }
            }
            for (index, hwnd) in assigned.iter().enumerate() {
                if index < panes2.len() && panes2[index] != panes[index] {
                    let (ok, actual) = place_window(*hwnd, panes2[index]);
                    placed_ok[index] = ok;
                    actuals[index] = actual;
                }
            }
            if panes2.len() >= assigned.len() {
                panes = panes2;
            }
            eprintln!(
                "[tiling] measured minimums exceeded the grid; adjusted grid lines and re-placed"
            );
        }
    }

    // Anything still bigger than its cell after the adjustment cannot fit
    // this work area at this grid: name it instead of silently overlapping.
    let mut unfit_names: Vec<String> = Vec::new();
    for (index, hwnd) in assigned.iter().enumerate() {
        let target = panes[index];
        let actual = actuals[index];
        let aw = (actual.right - actual.left).max(1);
        let ah = (actual.bottom - actual.top).max(1);
        let tw = (target.right - target.left).max(1);
        let th = (target.bottom - target.top).max(1);
        if aw > tw + 1 || ah > th + 1 {
            if !unfit_idx.contains(&index) {
                unfit_idx.push(index);
            }
        }
        if unfit_idx.contains(&index) {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(*hwnd, Some(&mut pid)) };
            let app = process_name(pid);
            let title = window_title(*hwnd);
            let name = if !app.is_empty() { app } else { title };
            unfit_names.push(name);
        }
    }
    unfit_idx.sort_unstable();
    unfit_idx.dedup();

    // Raise the tiled windows so none stays hidden behind another.
    for hwnd in assigned.iter().rev() {
        let _ = unsafe {
            SetWindowPos(
                *hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }

    let assignments: Vec<(HWND, RECT)> = assigned
        .iter()
        .copied()
        .zip(panes.iter().take(assigned.len()).copied())
        .collect();

    // Give freshly restored/resized apps a beat to present their first
    // frame at the new size, then diagnose each window: state flags, UI
    // thread responsiveness, and whether the pixels on screen are simply
    // black (the classic "moved window never repainted" failure).
    sleep(Duration::from_millis(250));
    let own_rects = own_window_rects();
    let mut diags: Vec<WindowDiag> = Vec::with_capacity(assignments.len());
    for (hwnd, _rect) in assignments.iter() {
        // Sample what is actually on screen for *this* window: raise it to
        // the top of its band first, or another window covering its cell
        // makes the sampler read the occluder's pixels instead.
        let _ = unsafe {
            SetWindowPos(
                *hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        sleep(Duration::from_millis(120));
        let mut diag = diagnose_window(*hwnd, &own_rects);
        if diag
            .black_start_pct
            .is_some_and(|pct| pct > BLACK_SUSPECT_PCT)
        {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(*hwnd, Some(&mut pid)) };
            eprintln!(
                "[tiling] black window {} ({}) | {:?}% pure black on screen | hung={} cloaked={} responded_ms={:?} iconic={} visible={} | forcing redraw",
                hwnd.0 as isize,
                process_name(pid),
                diag.black_start_pct,
                diag.hung,
                diag.cloaked,
                diag.responded_ms,
                unsafe { IsIconic(*hwnd).as_bool() },
                unsafe { IsWindowVisible(*hwnd).as_bool() }
            );
            force_redraw(*hwnd);
            sleep(Duration::from_millis(300));
            diag.black_end_pct = sample_black_fraction(visible_frame(*hwnd), &own_rects);
            if diag
                .black_end_pct
                .is_some_and(|pct| pct > BLACK_SUSPECT_PCT)
            {
                // Hardware-accelerated renderers (Chromium, Electron,
                // Windows Terminal) often present nothing after a
                // programmatic resize until the window is activated.
                // Flash it foreground briefly, then hand focus back.
                eprintln!(
                    "[tiling] black window {} still black after redraw ({:?}%) | flash-activating",
                    hwnd.0 as isize, diag.black_end_pct
                );
                flash_activate(*hwnd);
                sleep(Duration::from_millis(300));
                diag.black_end_pct = sample_black_fraction(visible_frame(*hwnd), &own_rects);
            }
            eprintln!(
                "[tiling] black window {} after fixes: start={:?}% end={:?}%",
                hwnd.0 as isize, diag.black_start_pct, diag.black_end_pct
            );
        }
        diags.push(diag);
    }

    for (index, (hwnd, rect)) in assignments.iter().enumerate() {
        let hwnd = *hwnd;
        let rect = *rect;
        let title = window_title(hwnd);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let app = process_name(pid);
        let ok = placed_ok[index];
        let actual = visible_frame(hwnd);
        let target_w = (rect.right - rect.left).max(1);
        let target_h = (rect.bottom - rect.top).max(1);
        let aw = (actual.right - actual.left).max(1);
        let ah = (actual.bottom - actual.top).max(1);
        let resized = aw == target_w && ah == target_h;
        let adjusted = index < base_panes.len() && base_panes[index] != rect;
        let is_unfit = unfit_idx.contains(&index);
        let diag = &diags[index];
        let still_black = diag
            .black_end_pct
            .or(diag.black_start_pct)
            .is_some_and(|pct| pct > BLACK_SUSPECT_PCT);

        if actual.left != rect.left
            || actual.top != rect.top
            || actual.right != rect.right
            || actual.bottom != rect.bottom
        {
            eprintln!(
                "[tiling] mismatch window {} | target ({},{})-({},{}) | actual ({},{})-({},{})",
                hwnd.0 as isize,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                actual.left,
                actual.top,
                actual.right,
                actual.bottom
            );
        }

        if ok {
            moved += 1;
        }

        let status = if !ok {
            "failed"
        } else if is_unfit {
            "unfit"
        } else if still_black {
            "black"
        } else if adjusted {
            "adjusted"
        } else {
            "ok"
        };
        eprintln!(
            "[tiling] window {} | {} | {} | target ({},{})-({},{}) | actual ({},{})-({},{}) | min {}x{} | hung={} cloaked={} responded_ms={:?} black={:?}%->{}% | {}",
            hwnd.0 as isize,
            app,
            title,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            actual.left,
            actual.top,
            actual.right,
            actual.bottom,
            mins[index].0,
            mins[index].1,
            diag.hung,
            diag.cloaked,
            diag.responded_ms,
            diag.black_start_pct,
            diag.black_end_pct
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".to_string()),
            status
        );

        placements.push(PlacementDebug {
            index,
            hwnd: hwnd.0 as isize,
            title: title.clone(),
            target: RectDebug {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            },
            actual: RectDebug {
                left: actual.left,
                top: actual.top,
                right: actual.right,
                bottom: actual.bottom,
            },
            resized,
            min_width: mins[index].0,
            min_height: mins[index].1,
            status: status.to_string(),
            hung: diag.hung,
            cloaked: diag.cloaked,
            responded_ms: diag.responded_ms,
            black_start_pct: diag.black_start_pct,
            black_end_pct: diag.black_end_pct,
        });
    }

    eprintln!(
        "[tiling] found {} windows, placed {} of {}",
        found, moved, pane_count
    );
    if debug {
        eprintln!(
            "[tiling] panes={} found={} moved={}",
            pane_count, found, moved
        );
    }

    Ok((
        Applied {
            panes: pane_count,
            found,
            moved,
            unfit: unfit_names,
        },
        placements,
    ))
}

/// Share of pure-black screen pixels above which a placed window is treated
/// as "never repainted" rather than merely dark-themed. An idle terminal on
/// a black background still has prompt text and a cursor, so it stays well
/// under this; a window whose compositor never presented is at ~100%.
const BLACK_SUSPECT_PCT: f64 = 99.5;

/// Place one window so its *visible* frame lands on `rect`: the frame
/// carries an invisible resize border, so `SetWindowPos` is handed a rect
/// grown by that border (measured via `DWMWA_EXTENDED_FRAME_BOUNDS`).
/// Size-then-move-then-both, with one retry, because some apps honour only
/// the first or the last call. Returns success and the visible rect after.
fn place_window(hwnd: HWND, rect: RECT) -> (bool, RECT) {
    let place_once = |hwnd: HWND, rect: RECT| -> (bool, RECT) {
        let (pad_left, pad_top, pad_right, pad_bottom) = frame_padding(hwnd);
        let width = (rect.right - rect.left + pad_left + pad_right).max(1);
        let height = (rect.bottom - rect.top + pad_top + pad_bottom).max(1);
        let x = rect.left - pad_left;
        let y = rect.top - pad_top;
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                width,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        let placed = unsafe {
            SetWindowPos(
                hwnd,
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        (placed.is_ok(), visible_frame(hwnd))
    };

    let target_w = (rect.right - rect.left).max(1);
    let target_h = (rect.bottom - rect.top).max(1);
    let (mut ok, mut actual) = place_once(hwnd, rect);
    let aw = (actual.right - actual.left).max(1);
    let ah = (actual.bottom - actual.top).max(1);
    if aw != target_w || ah != target_h {
        let r = place_once(hwnd, rect);
        ok = r.0;
        actual = r.1;
    }
    (ok, actual)
}

/// The smallest *visible* size a window will accept. `WM_GETMINMAXINFO`
/// reports the minimum outer (frame) size; the invisible border is
/// subtracted so the result is in the same visible pixels the grid uses.
/// Falls back to the current visible size when the app does not answer.
fn window_min_visible_size(hwnd: HWND) -> (i32, i32) {
    let visible = visible_frame(hwnd);
    let cur_w = (visible.right - visible.left).max(1);
    let cur_h = (visible.bottom - visible.top).max(1);
    let mut mm = MINMAXINFO::default();
    let mut result: usize = 0;
    let got = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETMINMAXINFO as u32,
            WPARAM(0),
            LPARAM(&mut mm as *mut MINMAXINFO as isize),
            SMTO_ABORTIFHUNG,
            250,
            Some(&mut result),
        )
    };
    if got.0 == 0 {
        // No answer (busy/hung thread): claim no minimum. Falling back to
        // the current size would poison the grid with whatever size the
        // window happens to be at right now; the measure-after-place pass
        // catches the sizes apps actually enforce.
        let _ = (cur_w, cur_h);
        return (1, 1);
    }
    let (pad_left, pad_top, pad_right, pad_bottom) = frame_padding(hwnd);
    let min_w = if mm.ptMinTrackSize.x > 0 {
        (mm.ptMinTrackSize.x - pad_left - pad_right).max(1)
    } else {
        1
    };
    let min_h = if mm.ptMinTrackSize.y > 0 {
        (mm.ptMinTrackSize.y - pad_top - pad_bottom).max(1)
    } else {
        1
    };
    (min_w, min_h)
}

/// Per-window black-screen diagnosis facts.
struct WindowDiag {
    hung: bool,
    cloaked: u32,
    responded_ms: Option<u32>,
    black_start_pct: Option<f64>,
    black_end_pct: Option<f64>,
}

/// Gather the facts that explain a black window: hung UI thread, DWM cloak
/// (on another desktop / suspended), probe latency, and the share of pure
/// black pixels actually on screen inside the window. Sampling is skipped
/// for iconic/invisible windows — they legitimately show nothing.
fn diagnose_window(hwnd: HWND, own_rects: &[RECT]) -> WindowDiag {
    let hung = unsafe { IsHungAppWindow(hwnd).as_bool() };
    let cloaked = cloak_reason(hwnd);
    let started = Instant::now();
    let mut result: usize = 0;
    let ret = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NULL as u32,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut result),
        )
    };
    let elapsed = started.elapsed().as_millis() as u32;
    // A timeout returns 0 after the full wait; a live window answers
    // `WM_NULL` (also 0) almost immediately.
    let responded_ms = if ret.0 == 0 && elapsed >= 195 {
        None
    } else {
        Some(elapsed)
    };

    let black_start_pct =
        if unsafe { IsIconic(hwnd).as_bool() } || !unsafe { IsWindowVisible(hwnd).as_bool() } {
            None
        } else {
            sample_black_fraction(visible_frame(hwnd), own_rects)
        };

    WindowDiag {
        hung,
        cloaked,
        responded_ms,
        black_start_pct,
        black_end_pct: None,
    }
}

/// Force a window to repaint: full invalidation (client + frame + children,
/// erase included) applied synchronously, then a frame-changed nudge so
/// the non-client area and DWM thumbnail refresh too.
fn force_redraw(hwnd: HWND) {
    let _ = unsafe {
        RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW,
        )
    };
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

/// Briefly make a window the foreground window so its renderer presents a
/// frame, then hand focus back to whatever had it. The synthetic Alt
/// tap releases the foreground lock for a background process; if the
/// activation still fails, the caller sees it in the re-sample.
fn flash_activate(hwnd: HWND) {
    let previous = unsafe { GetForegroundWindow() };
    unsafe {
        keybd_event(0x12, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(0x12, 0, KEYEVENTF_KEYUP, 0);
        sleep(Duration::from_millis(30));
        let _ = SetForegroundWindow(hwnd);
    }
    sleep(Duration::from_millis(200));
    if !previous.is_invalid() && previous.0 != hwnd.0 {
        unsafe {
            let _ = SetForegroundWindow(previous);
        }
    }
}

/// Visible rects of this process's own windows (the notch), so screen
/// sampling can skip the pixels the notch itself is covering.
fn own_window_rects() -> Vec<RECT> {
    struct OwnSearch {
        rects: Vec<RECT>,
        self_pid: u32,
    }
    unsafe extern "system" fn find_own(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = unsafe { &mut *(lparam.0 as *mut OwnSearch) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == search.self_pid && unsafe { IsWindowVisible(hwnd).as_bool() } {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                search.rects.push(rect);
            }
        }
        BOOL(1)
    }
    let mut search = OwnSearch {
        rects: Vec::new(),
        self_pid: std::process::id(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(find_own),
            LPARAM(&mut search as *mut OwnSearch as isize),
        );
    }
    search.rects
}

/// Percentage of sampled points inside `rect` whose on-screen pixel is pure
/// black (all channels 0), read from the composed desktop. Points covered
/// by our own windows are skipped. `None` when there is nothing sane to
/// sample.
fn sample_black_fraction(rect: RECT, exclusions: &[RECT]) -> Option<f64> {
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w < 16 || h < 16 {
        return None;
    }
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let bitmap = CreateCompatibleBitmap(screen_dc, w, h);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, bitmap.into());
        let copied = BitBlt(
            mem_dc,
            0,
            0,
            w,
            h,
            Some(screen_dc),
            rect.left,
            rect.top,
            SRCCOPY,
        )
        .is_ok();

        let mut black = 0usize;
        let mut total = 0usize;
        if copied {
            let step = (w.min(h) / 40).clamp(4, 32);
            let mut y = rect.top + 6;
            while y < rect.bottom - 6 {
                let mut x = rect.left + 6;
                while x < rect.right - 6 {
                    let covered = exclusions
                        .iter()
                        .any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom);
                    if !covered {
                        let px = GetPixel(mem_dc, x - rect.left, y - rect.top);
                        total += 1;
                        if px.0 == 0 {
                            black += 1;
                        }
                    }
                    x += step;
                }
                y += step;
            }
        }

        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        if total == 0 {
            None
        } else {
            Some(black as f64 * 100.0 / total as f64)
        }
    }
}

/// The work area (screen minus taskbar) of the monitor a window sits on.
/// Falls back to the primary monitor's work area.
fn work_area_for(hwnd: HWND) -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool()
            && info.rcWork.right > info.rcWork.left
            && info.rcWork.bottom > info.rcWork.top
        {
            return info.rcWork;
        }
    }
    work_area().unwrap_or(RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    })
}

/// Bend a layout's grid lines around per-pane minimum visible sizes.
///
/// The layout's normalized edges define column/row segments; each segment
/// starts at its `layout_rects` size. A pane whose minimum exceeds its span
/// pushes the shared interior edges outward, taking the pixels from the
/// other segments (never below their own single-pane minimums). Returns the
/// new pixel rects plus the indices of panes that still cannot fit (their
/// minimums, summed over a row/column, exceed the work area). Panes the
/// minimums do not bind come back exactly as `layout_rects` produced them.
pub fn adjust_layout_rects(
    layout: &[NormRect],
    work: RECT,
    margin: i32,
    gap: i32,
    mins: &[(i32, i32)],
) -> (Vec<RECT>, Vec<usize>) {
    if layout.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let base = layout_rects(layout, work, margin, gap);
    let margin = margin.max(0);
    let gap = gap.max(0);
    let inner_left = work.left + margin;
    let inner_top = work.top + margin;
    let inner_w = (work.right - work.left - margin * 2).max(1);
    let inner_h = (work.bottom - work.top - margin * 2).max(1);
    let half_floor = gap / 2;
    let half_ceil = (gap + 1) / 2;

    let clamped: Vec<(f64, f64, f64, f64)> = layout
        .iter()
        .map(|r| {
            let x = r.x.clamp(0.0, 1.0);
            let y = r.y.clamp(0.0, 1.0);
            let w = r.w.clamp(0.0, 1.0 - x);
            let h = r.h.clamp(0.0, 1.0 - y);
            (x, y, w, h)
        })
        .collect();

    // Unique normalized edges per axis, merged within epsilon.
    let edges = |vals: &mut Vec<f64>| {
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        vals.dedup_by(|a, b| (*a - *b).abs() <= EDGE_EPS);
        std::mem::take(vals)
    };
    let mut xs_raw: Vec<f64> = Vec::new();
    let mut ys_raw: Vec<f64> = Vec::new();
    for (x, y, w, h) in &clamped {
        xs_raw.push(*x);
        xs_raw.push(x + w);
        ys_raw.push(*y);
        ys_raw.push(y + h);
    }
    let xs = edges(&mut xs_raw);
    let ys = edges(&mut ys_raw);

    let snap_x = |v: f64| inner_left + (v * inner_w as f64).round() as i32;
    let snap_y = |v: f64| inner_top + (v * inner_h as f64).round() as i32;
    let x_bounds: Vec<i32> = xs.iter().map(|v| snap_x(*v)).collect();
    let y_bounds: Vec<i32> = ys.iter().map(|v| snap_y(*v)).collect();

    let find_edge = |edges: &[f64], v: f64| -> usize {
        edges
            .iter()
            .position(|e| (e - v).abs() <= EDGE_EPS)
            .unwrap_or(0)
    };

    // Per-pane spans and required span sums (minimum + gap insets at the
    // pane's outer-facing interior edges).
    let n_xseg = x_bounds.len().saturating_sub(1);
    let n_yseg = y_bounds.len().saturating_sub(1);
    let mut x_cons: Vec<(usize, usize, i32, usize)> = Vec::new();
    let mut y_cons: Vec<(usize, usize, i32, usize)> = Vec::new();
    let mut spans: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(clamped.len());
    for (i, (x, y, w, h)) in clamped.iter().enumerate() {
        let xs_i = find_edge(&xs, *x);
        let xe_i = find_edge(&xs, x + w);
        let ys_i = find_edge(&ys, *y);
        let ye_i = find_edge(&ys, y + h);
        spans.push((xs_i, xe_i, ys_i, ye_i));
        let (min_w, min_h) = mins.get(i).copied().unwrap_or((1, 1));
        let inset_w =
            (if xs_i > 0 { half_ceil } else { 0 }) + (if xe_i < n_xseg { half_floor } else { 0 });
        let inset_h =
            (if ys_i > 0 { half_ceil } else { 0 }) + (if ye_i < n_yseg { half_floor } else { 0 });
        if min_w > 1 {
            x_cons.push((xs_i, xe_i, min_w + inset_w, i));
        }
        if min_h > 1 {
            y_cons.push((ys_i, ye_i, min_h + inset_h, i));
        }
    }

    let mut x_seg: Vec<i32> = x_bounds.windows(2).map(|p| (p[1] - p[0]).max(1)).collect();
    let mut y_seg: Vec<i32> = y_bounds.windows(2).map(|p| (p[1] - p[0]).max(1)).collect();
    let mut unfit: Vec<usize> = Vec::new();
    for idx in adjust_axis(&mut x_seg, &x_cons) {
        if !unfit.contains(&idx) {
            unfit.push(idx);
        }
    }
    for idx in adjust_axis(&mut y_seg, &y_cons) {
        if !unfit.contains(&idx) {
            unfit.push(idx);
        }
    }

    let build_bounds = |origin: i32, segs: &[i32]| -> Vec<i32> {
        let mut bounds = vec![origin];
        let mut acc = origin;
        for s in segs {
            acc += *s;
            bounds.push(acc);
        }
        bounds
    };
    let xb = build_bounds(inner_left, &x_seg);
    let yb = build_bounds(inner_top, &y_seg);

    let rects: Vec<RECT> = spans
        .iter()
        .map(|(xs_i, xe_i, ys_i, ye_i)| {
            let left = xb[*xs_i] + if *xs_i > 0 { half_ceil } else { 0 };
            let right = xb[*xe_i] - if *xe_i < n_xseg { half_floor } else { 0 };
            let top = yb[*ys_i] + if *ys_i > 0 { half_ceil } else { 0 };
            let bottom = yb[*ye_i] - if *ye_i < n_yseg { half_floor } else { 0 };
            RECT {
                left,
                top,
                right: right.max(left + 1),
                bottom: bottom.max(top + 1),
            }
        })
        .collect();

    // Safety net: adjustment must never produce overlaps or leave the work
    // area; if it somehow did, the unadjusted layout is the fallback.
    let mut safe = rects.len() == base.len();
    if safe {
        for r in &rects {
            if r.left < work.left + margin
                || r.top < work.top + margin
                || r.right > work.right - margin
                || r.bottom > work.bottom - margin
            {
                safe = false;
                break;
            }
        }
    }
    if safe {
        'outer: for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = &rects[i];
                let b = &rects[j];
                let x_overlap = a.left < b.right && b.left < a.right;
                let y_overlap = a.top < b.bottom && b.top < a.bottom;
                if x_overlap && y_overlap {
                    safe = false;
                    break 'outer;
                }
            }
        }
    }
    if safe {
        (rects, unfit)
    } else {
        (base, (0..layout.len()).collect())
    }
}

/// Grow/shrink axis segments so every `(start, end, required_sum, pane)`
/// constraint holds if the axis total allows it. Segments never drop below
/// the largest single-segment requirement covering them (floor 1px).
/// Returns pane indices whose constraint still fails — those windows are
/// bigger than the work area can give them.
fn adjust_axis(seg: &mut Vec<i32>, cons: &[(usize, usize, i32, usize)]) -> Vec<usize> {
    if seg.is_empty() || cons.is_empty() {
        return Vec::new();
    }
    let mut floors = vec![1i32; seg.len()];
    for (start, end, required, _) in cons {
        if *end == start + 1 && *start < seg.len() {
            floors[*start] = floors[*start].max(*required);
        }
    }

    for _pass in 0..(cons.len() + 2) {
        let mut changed = false;
        for (start, end, required, _pane) in cons {
            let (start, end) = (*start, (*end).min(seg.len()));
            if end <= start {
                continue;
            }
            let sum: i32 = seg[start..end].iter().sum();
            if sum >= *required {
                continue;
            }
            let mut deficit = required - sum;
            // Take pixels from segments outside the span, largest slack first.
            let mut donors: Vec<usize> =
                (0..seg.len()).filter(|i| *i < start || *i >= end).collect();
            donors.sort_by_key(|&i| -(seg[i] - floors[i]));
            for d in donors {
                if deficit <= 0 {
                    break;
                }
                let take = (seg[d] - floors[d]).min(deficit).max(0);
                if take > 0 {
                    seg[d] -= take;
                    deficit -= take;
                    changed = true;
                }
            }
            // Grow the spanned segments round-robin by what was freed.
            let freed = (required - sum) - deficit;
            let mut grow_left = freed;
            let mut k = start;
            while grow_left > 0 {
                seg[k] += 1;
                grow_left -= 1;
                k += 1;
                if k >= end {
                    k = start;
                }
            }
            if freed > 0 {
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut unfit = Vec::new();
    for (start, end, required, pane) in cons {
        let (start, end) = (*start, (*end).min(seg.len()));
        if end > start {
            let sum: i32 = seg[start..end].iter().sum();
            if sum < *required {
                unfit.push(*pane);
            }
        }
    }
    unfit
}

/// The rect Windows actually paints: without the invisible resize border and
/// drop shadow that `GetWindowRect` includes.
fn visible_frame(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    let got = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok();
    if !got {
        let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
    }
    rect
}

/// How far the visible edge sits inside the window frame, in pixels, as
/// (left, top, right, bottom). All zero for a window with no invisible border.
fn frame_padding(hwnd: HWND) -> (i32, i32, i32, i32) {
    let mut outer = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut outer) }.is_err() {
        return (0, 0, 0, 0);
    }
    let visible = visible_frame(hwnd);
    (
        visible.left - outer.left,
        visible.top - outer.top,
        outer.right - visible.right,
        outer.bottom - visible.bottom,
    )
}

/// The primary monitor's work area: the screen minus the taskbar.
///
/// All coordinates in this module are physical screen pixels
/// (`rcWork`, `GetWindowRect`, `SetWindowPos`, DWM frame bounds), so DPI
/// scaling needs no conversion here: each monitor's work area is already
/// handed back in the pixels its windows are placed in.
fn work_area() -> Result<RECT, String> {
    unsafe {
        // (0,0) is the top-left of the primary monitor in virtual screen
        // coordinates by definition on Windows.
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let found = GetMonitorInfoW(monitor, &mut info).as_bool();
        if !found || info.rcWork.right <= info.rcWork.left || info.rcWork.bottom <= info.rcWork.top
        {
            return Err("the primary monitor has no usable work area".to_string());
        }
        Ok(info.rcWork)
    }
}

/// Turn a normalized layout into pixel rectangles inside `work`.
///
/// Outer `margin` insets the whole layout. `gap` separates neighbouring panes.
///
/// Each pane's four edges come from its own normalized rectangle, so the pixel
/// size matches the cell exactly whatever the proportions are (0.4/0.6 stays
/// 0.4/0.6). The gap is carved out of interior edges only: the left/top side of
/// a shared edge moves in by `half_ceil`, the right/bottom side by `half_floor`.
/// Two cells that share a normalized edge therefore land on the same pixel
/// boundary and leave exactly `gap` pixels between them, and edges on the work
/// area stay flush because they take no inset.
///
/// Because pane edges are derived one by one, cells that share a row get the
/// same top and bottom, and cells that share a column get the same left and
/// right: rows and columns line up.
pub fn layout_rects(layout: &[NormRect], work: RECT, margin: i32, gap: i32) -> Vec<RECT> {
    let margin = margin.max(0);
    let gap = gap.max(0);
    let inner_left = work.left + margin;
    let inner_top = work.top + margin;
    let inner_w = (work.right - work.left - margin * 2).max(1);
    let inner_h = (work.bottom - work.top - margin * 2).max(1);

    let half_floor = gap / 2;
    let half_ceil = (gap + 1) / 2;

    // Pixel position of one normalized edge inside the inset work area.
    let snap_x = |v: f64| inner_left + (v * inner_w as f64).round() as i32;
    let snap_y = |v: f64| inner_top + (v * inner_h as f64).round() as i32;

    layout
        .iter()
        .map(|r| {
            let x = r.x.clamp(0.0, 1.0);
            let y = r.y.clamp(0.0, 1.0);
            let w = r.w.clamp(0.0, 1.0 - x);
            let h = r.h.clamp(0.0, 1.0 - y);
            let right_edge = x + w;
            let bottom_edge = y + h;

            let left = snap_x(x) + if x > EDGE_EPS { half_ceil } else { 0 };
            let right = snap_x(right_edge)
                - if right_edge < 1.0 - EDGE_EPS {
                    half_floor
                } else {
                    0
                };
            let top = snap_y(y) + if y > EDGE_EPS { half_ceil } else { 0 };
            let bottom = snap_y(bottom_edge)
                - if bottom_edge < 1.0 - EDGE_EPS {
                    half_floor
                } else {
                    0
                };

            RECT {
                left,
                top,
                right: right.max(left + 1),
                bottom: bottom.max(top + 1),
            }
        })
        .collect()
}

/// The pane boxes from row counts (kept for compatibility). A remainder from
/// the division goes to the last row and the last pane.
#[allow(dead_code)]
fn pane_rects(work: RECT, rows: &[i32], gap: i32) -> Vec<RECT> {
    let total_width = (work.right - work.left).max(1);
    let total_height = (work.bottom - work.top).max(1);
    let row_count = rows.len() as i32;
    let gap = gap.max(0);

    let usable_height = total_height - gap * (row_count - 1);
    let mut rects = Vec::with_capacity(MAX_WINDOWS);
    let mut y = work.top;
    let mut used_height = 0;

    for (index, panes) in rows.iter().enumerate() {
        let height = if index as i32 == row_count - 1 {
            usable_height - used_height
        } else {
            usable_height / row_count
        };
        used_height += height;

        let usable_width = total_width - gap * (panes - 1);
        let mut x = work.left;
        let mut used_width = 0;

        for pane in 0..*panes {
            let width = if pane == panes - 1 {
                usable_width - used_width
            } else {
                usable_width / panes
            };
            used_width += width;
            rects.push(RECT {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            });
            x += width + gap;
        }

        y += height + gap;
    }

    rects
}

/// Pair windows to panes strictly by index: window i -> rect i.
pub fn pair_windows(windows: &[HWND], panes: &[RECT]) -> Vec<(HWND, RECT)> {
    windows
        .iter()
        .zip(panes.iter())
        .map(|(h, r)| (*h, *r))
        .collect()
}

struct Collector<'a> {
    windows: &'a mut Vec<HWND>,
    self_pid: u32,
    seen: usize,
}

fn open_windows() -> Vec<HWND> {
    let mut windows = Vec::with_capacity(MAX_WINDOWS);
    let mut collector = Collector {
        windows: &mut windows,
        self_pid: std::process::id(),
        seen: 0,
    };

    unsafe {
        let _ = EnumWindows(
            Some(collect_window),
            LPARAM(&mut collector as *mut Collector<'_> as isize),
        );
    }

    windows
}

unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let collector = unsafe { &mut *(lparam.0 as *mut Collector<'_>) };

    collector.seen += 1;
    let layer = collector.seen - 1;

    if collector.windows.len() >= MAX_WINDOWS {
        return BOOL(0);
    }

    // Compute window facts for the debug line.
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let app = process_name(pid);
    let title = window_title(hwnd);
    let class = window_class(hwnd);
    let role = "AXWindow";
    let minimized = unsafe { IsIconic(hwnd).as_bool() };
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let cloaked = is_cloaked(hwnd);
    let on_screen = visible && !cloaked;
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
    let size = format!(
        "{}x{}",
        (rect.right - rect.left).max(0),
        (rect.bottom - rect.top).max(0)
    );

    let reason = is_tileable(hwnd, collector.self_pid);
    let included = reason.is_ok();
    let subrole = if included {
        "AXStandardWindow".to_string()
    } else {
        reason.clone().unwrap_err().to_string()
    };
    let status = if included {
        "included".to_string()
    } else {
        format!("dropped: {}", reason.unwrap_err())
    };

    eprintln!(
        "[tiling] {} | {} | {} | {} | {} | minimized={} | on-screen={} | {} | {}",
        app, title, role, subrole, layer, minimized, on_screen, size, status
    );

    match reason {
        Ok(()) => collector.windows.push(hwnd),
        Err(_) => {}
    }

    BOOL(1)
}

fn is_tileable(hwnd: HWND, self_pid: u32) -> Result<(), &'static str> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return Err("no pid");
    }
    if pid == self_pid {
        return Err("own app");
    }

    // Cloaked windows: only skip when on another virtual desktop.
    if is_cloaked(hwnd) {
        let reason = cloak_reason(hwnd);
        if reason & 0x00000002 != 0 {
            return Err("cloaked: on another virtual desktop");
        }
        return Err("cloaked");
    }

    // Off-screen windows are skipped — except minimized ones: an iconic
    // window's rect is the taskbar icon's dummy rect (often at -32000), so
    // it always reads "off-screen" here. Minimized windows are restored
    // before tiling, so they stay tileable.
    let iconic = unsafe { IsIconic(hwnd).as_bool() };
    if !iconic {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect).is_ok() } {
            let work = work_area().unwrap_or(RECT {
                left: 0,
                top: 0,
                right: 10000,
                bottom: 10000,
            });
            let on_screen = !(rect.right <= work.left
                || rect.left >= work.right
                || rect.bottom <= work.top
                || rect.top >= work.bottom);
            if !on_screen {
                return Err("off-screen");
            }
        }
    }

    // Hidden windows are background surfaces (Power Automate, Radeon
    // Software and friends run headless with invisible top-level windows).
    // They belong to no layout: enumerating them and showing them during
    // the prepare step would pop a background app onto the desktop the
    // moment any layout is applied. Minimized windows still pass —
    // WS_VISIBLE stays set while iconic, and those are restored below.
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return Err("hidden");
    }

    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if style & WS_EX_TOOLWINDOW.0 != 0 {
        return Err("tool window");
    }

    // Owned windows are dialogs and popovers of another window.
    let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
    if owned {
        return Err("owned window");
    }

    // Unnamed windows are helpers (Electron renderer shells, DDE, tray
    // infra): the shelf never shows them, so the engine must not tile them
    // either — otherwise they steal panes from the apps the user picked.
    if window_title(hwnd).trim().is_empty() {
        return Err("no title");
    }

    // Size threshold: ignore zero-size and stub-sized helper windows.
    let mut rect2 = RECT::default();
    if !iconic && unsafe { GetWindowRect(hwnd, &mut rect2).is_ok() } {
        let w = rect2.right - rect2.left;
        let h = rect2.bottom - rect2.top;
        if w < 120 || h < 80 {
            return Err("tiny window");
        }
    }

    // Skip shell/desktop windows that would otherwise steal a slot.
    let class = window_class(hwnd);
    if matches!(
        class.as_str(),
        "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "WorkerW" | "MsgrIMEWindowClass"
    ) {
        return Err("shell window");
    }

    Ok(())
}

fn cloak_reason(hwnd: HWND) -> u32 {
    let mut cloaked = 0u32;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    cloaked
}

/// Windows that the shell hides without un-showing them (suspended UWP apps).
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
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(_) => return String::new(),
        };
        if handle.is_invalid() {
            return String::new();
        }
        let mut buf = vec![0u16; 260];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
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

#[cfg(test)]
mod tests {
    use super::{NormRect, layout_rects, pane_rects};
    use windows::Win32::Foundation::RECT;

    fn work() -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 500,
        }
    }

    // The 8 layouts, mirrored from src/layout/layouts.ts.
    fn layouts() -> Vec<(&'static str, Vec<NormRect>)> {
        vec![
            (
                "2cols",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.5,
                        h: 1.0,
                    },
                    NormRect {
                        x: 0.5,
                        y: 0.0,
                        w: 0.5,
                        h: 1.0,
                    },
                ],
            ),
            (
                "3cols",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 1.0,
                    },
                    NormRect {
                        x: 1.0 / 3.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 1.0,
                    },
                    NormRect {
                        x: 2.0 / 3.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 1.0,
                    },
                ],
            ),
            (
                "left-stack-right-large",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.4,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.0,
                        y: 0.5,
                        w: 0.4,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.4,
                        y: 0.0,
                        w: 0.6,
                        h: 1.0,
                    },
                ],
            ),
            (
                "left-large-right-stack",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.6,
                        h: 1.0,
                    },
                    NormRect {
                        x: 0.6,
                        y: 0.0,
                        w: 0.4,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.6,
                        y: 0.5,
                        w: 0.4,
                        h: 0.5,
                    },
                ],
            ),
            (
                "grid-2x2",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.5,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.5,
                        y: 0.0,
                        w: 0.5,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.0,
                        y: 0.5,
                        w: 0.5,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.5,
                        y: 0.5,
                        w: 0.5,
                        h: 0.5,
                    },
                ],
            ),
            (
                "top3-bottom1-left",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                    NormRect {
                        x: 1.0 / 3.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                    NormRect {
                        x: 2.0 / 3.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                    NormRect {
                        x: 0.0,
                        y: 0.5,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                ],
            ),
            (
                "top3-bottom1-right",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                    NormRect {
                        x: 1.0 / 3.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                    NormRect {
                        x: 2.0 / 3.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                    NormRect {
                        x: 2.0 / 3.0,
                        y: 0.5,
                        w: 1.0 / 3.0,
                        h: 0.5,
                    },
                ],
            ),
            (
                "4cols",
                vec![
                    NormRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.25,
                        h: 1.0,
                    },
                    NormRect {
                        x: 0.25,
                        y: 0.0,
                        w: 0.25,
                        h: 1.0,
                    },
                    NormRect {
                        x: 0.5,
                        y: 0.0,
                        w: 0.25,
                        h: 1.0,
                    },
                    NormRect {
                        x: 0.75,
                        y: 0.0,
                        w: 0.25,
                        h: 1.0,
                    },
                ],
            ),
        ]
    }

    #[test]
    fn one_pane_fills_the_work_area() {
        let rects = pane_rects(work(), &[1], 8);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].left, 0);
        assert_eq!(rects[0].top, 0);
        assert_eq!(rects[0].right, 1000);
        assert_eq!(rects[0].bottom, 500);
    }

    #[test]
    fn two_columns_share_the_width_with_one_gap() {
        let rects = pane_rects(work(), &[2], 8);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].right + 8, rects[1].left);
        assert_eq!(rects[1].right, 1000);
    }

    #[test]
    fn two_rows_share_the_height_and_reach_the_bottom() {
        let rects = pane_rects(work(), &[2, 1], 8);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].bottom + 8, rects[2].top);
        assert_eq!(rects[2].bottom, 500);
    }

    #[test]
    fn four_rows_stack_and_reach_the_bottom() {
        let rects = pane_rects(work(), &[1, 1, 1, 1], 8);
        assert_eq!(rects.len(), 4);
        assert_eq!(rects[3].bottom, 500);
        assert!(rects.windows(2).all(|pair| pair[0].bottom < pair[1].top));
    }

    #[test]
    fn two_cols_layout_rects_fill_with_gap() {
        let layout = [
            NormRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            NormRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
        ];
        let rects = layout_rects(&layout, work(), 8, 8);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].left, 8);
        assert_eq!(rects[1].right, 992);
        assert_eq!(rects[0].right + 8, rects[1].left);
    }

    #[test]
    fn empty_cell_in_layout_six_leaves_space() {
        let layout = [
            NormRect {
                x: 0.0,
                y: 0.0,
                w: 1.0 / 3.0,
                h: 0.5,
            },
            NormRect {
                x: 1.0 / 3.0,
                y: 0.0,
                w: 1.0 / 3.0,
                h: 0.5,
            },
            NormRect {
                x: 2.0 / 3.0,
                y: 0.0,
                w: 1.0 / 3.0,
                h: 0.5,
            },
            NormRect {
                x: 0.0,
                y: 0.5,
                w: 1.0 / 3.0,
                h: 0.5,
            },
        ];
        let rects = layout_rects(&layout, work(), 8, 8);
        assert_eq!(rects.len(), 4);
    }

    // ---- Invariant tests for every layout ----

    #[test]
    fn every_layout_edges_follow_the_cells() {
        // Each window edge must sit on its own cell's normalized edge, moved in
        // by half a gap only when the edge is interior.
        let margin = 8;
        let gap = 8;
        let half_ceil = (gap + 1) / 2;
        let half_floor = gap / 2;
        let inner_w = 1000 - margin * 2;
        let inner_h = 500 - margin * 2;
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work(), margin, gap);
            for (i, cell) in layout.iter().enumerate() {
                let right_edge = cell.x + cell.w;
                let bottom_edge = cell.y + cell.h;
                let left = margin
                    + (cell.x * inner_w as f64).round() as i32
                    + if cell.x > 0.0 { half_ceil } else { 0 };
                let right = margin + (right_edge * inner_w as f64).round() as i32
                    - if right_edge < 1.0 { half_floor } else { 0 };
                let top = margin
                    + (cell.y * inner_h as f64).round() as i32
                    + if cell.y > 0.0 { half_ceil } else { 0 };
                let bottom = margin + (bottom_edge * inner_h as f64).round() as i32
                    - if bottom_edge < 1.0 { half_floor } else { 0 };
                assert_eq!(
                    (rects[i].left, rects[i].top),
                    (left, top),
                    "layout {} cell {} origin",
                    name,
                    i
                );
                assert_eq!(
                    (rects[i].right, rects[i].bottom),
                    (right, bottom),
                    "layout {} cell {} far edge",
                    name,
                    i
                );
            }
        }
    }

    #[test]
    fn every_layout_cells_share_row_and_column_edges() {
        // Cells on one normalized row must have the same pixel top and bottom;
        // cells in one normalized column the same left and right. This is what
        // makes the tiled windows line up.
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work(), 8, 8);
            let mut rows: std::collections::BTreeMap<String, Vec<usize>> =
                std::collections::BTreeMap::new();
            let mut cols: std::collections::BTreeMap<String, Vec<usize>> =
                std::collections::BTreeMap::new();
            for (i, r) in layout.iter().enumerate() {
                rows.entry(format!("{:.6},{:.6}", r.y, r.h))
                    .or_default()
                    .push(i);
                cols.entry(format!("{:.6},{:.6}", r.x, r.w))
                    .or_default()
                    .push(i);
            }
            for (key, idxs) in &rows {
                if idxs.len() < 2 {
                    continue;
                }
                let (top, bottom) = (rects[idxs[0]].top, rects[idxs[0]].bottom);
                for &i in idxs {
                    assert_eq!(
                        (rects[i].top, rects[i].bottom),
                        (top, bottom),
                        "layout {} row {} cell {}",
                        name,
                        key,
                        i
                    );
                }
            }
            for (key, idxs) in &cols {
                if idxs.len() < 2 {
                    continue;
                }
                let (left, right) = (rects[idxs[0]].left, rects[idxs[0]].right);
                for &i in idxs {
                    assert_eq!(
                        (rects[i].left, rects[i].right),
                        (left, right),
                        "layout {} col {} cell {}",
                        name,
                        key,
                        i
                    );
                }
            }
        }
    }

    #[test]
    fn every_layout_same_column_equal_heights() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1004,
            bottom: 500,
        };
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work, 8, 8);
            let mut groups: std::collections::BTreeMap<String, Vec<usize>> =
                std::collections::BTreeMap::new();
            for (i, r) in layout.iter().enumerate() {
                let key = format!("{:.6},{:.6}", r.x, r.w);
                groups.entry(key).or_default().push(i);
            }
            for (key, idxs) in &groups {
                if idxs.len() < 2 {
                    continue;
                }
                let heights: Vec<i32> = idxs
                    .iter()
                    .map(|&i| rects[i].bottom - rects[i].top)
                    .collect();
                let minh = *heights.iter().min().unwrap();
                let maxh = *heights.iter().max().unwrap();
                assert_eq!(
                    minh, maxh,
                    "layout {} col {} heights differ: min {} max {}",
                    name, key, minh, maxh
                );
            }
        }
    }

    #[test]
    fn every_layout_gaps_exact() {
        let gap: i32 = 8;
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work(), 8, gap);
            // horizontal gaps: adjacent pairs sharing vertical span
            for i in 0..rects.len() {
                for j in 0..rects.len() {
                    if i == j {
                        continue;
                    }
                    if rects[i].top == rects[j].top && rects[i].bottom == rects[j].bottom {
                        if rects[j].left >= rects[i].right {
                            // adjacent iff no other cell lies between them
                            let mut adjacent = true;
                            for k in 0..rects.len() {
                                if k == i || k == j {
                                    continue;
                                }
                                if rects[k].top == rects[i].top
                                    && rects[k].bottom == rects[i].bottom
                                    && rects[k].left > rects[i].right
                                    && rects[k].left < rects[j].left
                                {
                                    adjacent = false;
                                    break;
                                }
                            }
                            if !adjacent {
                                continue;
                            }
                            let g = rects[j].left - rects[i].right;
                            if g > 0 {
                                assert_eq!(
                                    g, gap,
                                    "layout {} h-gap between {} and {} is {} not {}",
                                    name, i, j, g, gap
                                );
                            }
                        }
                    }
                    if rects[i].left == rects[j].left && rects[i].right == rects[j].right {
                        if rects[j].top >= rects[i].bottom {
                            let mut adjacent = true;
                            for k in 0..rects.len() {
                                if k == i || k == j {
                                    continue;
                                }
                                if rects[k].left == rects[i].left
                                    && rects[k].right == rects[i].right
                                    && rects[k].top > rects[i].bottom
                                    && rects[k].top < rects[j].top
                                {
                                    adjacent = false;
                                    break;
                                }
                            }
                            if !adjacent {
                                continue;
                            }
                            let g = rects[j].top - rects[i].bottom;
                            if g > 0 {
                                assert_eq!(
                                    g, gap,
                                    "layout {} v-gap between {} and {} is {} not {}",
                                    name, i, j, g, gap
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_layout_no_overlap() {
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work(), 8, 8);
            for i in 0..rects.len() {
                for j in (i + 1)..rects.len() {
                    let a = &rects[i];
                    let b = &rects[j];
                    // overlap if intervals intersect in both axes with positive area
                    let x_overlap = a.left < b.right && b.left < a.right;
                    let y_overlap = a.top < b.bottom && b.top < a.bottom;
                    if x_overlap && y_overlap {
                        panic!("layout {} cells {} and {} overlap", name, i, j);
                    }
                }
            }
        }
    }

    #[test]
    fn four_mock_windows_get_distinct_rects() {
        use windows::Win32::Foundation::HWND;
        let layout = vec![
            NormRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.0,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.5,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
        ];
        let rects = layout_rects(&layout, work(), 8, 8);
        let windows: Vec<HWND> = (1..=4).map(|n| HWND(n as *mut _)).collect();
        let pairs = super::pair_windows(&windows, &rects);
        assert_eq!(pairs.len(), 4);
        // distinct rects
        for i in 0..pairs.len() {
            for j in (i + 1)..pairs.len() {
                assert_ne!(pairs[i].1, pairs[j].1);
            }
        }
        // no overlap
        for i in 0..pairs.len() {
            for j in (i + 1)..pairs.len() {
                let a = &pairs[i].1;
                let b = &pairs[j].1;
                let x_overlap = a.left < b.right && b.left < a.right;
                let y_overlap = a.top < b.bottom && b.top < a.bottom;
                assert!(!(x_overlap && y_overlap));
            }
        }
    }

    #[test]
    fn odd_gap_stays_exact() {
        let gap: i32 = 7;
        let layout = [
            NormRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            NormRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
        ];
        let rects = layout_rects(&layout, work(), 8, gap);
        assert_eq!(rects[1].left - rects[0].right, gap);
    }

    fn grid_2x2() -> Vec<NormRect> {
        vec![
            NormRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.0,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.5,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
        ]
    }

    #[test]
    fn adjust_leaves_fitting_layouts_untouched() {
        let layout = grid_2x2();
        let mins = vec![(100, 100), (100, 100), (100, 100), (100, 100)];
        let (rects, unfit) = super::adjust_layout_rects(&layout, work(), 8, 8, &mins);
        assert!(unfit.is_empty(), "unfit: {unfit:?}");
        assert_eq!(rects, layout_rects(&layout, work(), 8, 8));
    }

    #[test]
    fn adjust_widens_a_column_for_a_big_minimum() {
        // Work inner width is 984; a 600px minimum in the left column must
        // push the middle edge right and shrink the right column, with the
        // 8px gap and the outer margins intact and no overlap.
        let layout = grid_2x2();
        let mins = vec![(600, 100), (100, 100), (100, 100), (100, 100)];
        let (rects, unfit) = super::adjust_layout_rects(&layout, work(), 8, 8, &mins);
        assert!(unfit.is_empty(), "unfit: {unfit:?}");
        assert!(
            rects[0].right - rects[0].left >= 600,
            "left cell too small: {:?}",
            rects[0]
        );
        assert!(
            rects[2].right - rects[2].left >= 600,
            "left column must share the widened edge"
        );
        assert_eq!(rects[1].left - rects[0].right, 8, "gap must stay exact");
        assert_eq!(rects[0].left, 8);
        assert_eq!(rects[1].right, 992);
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let (a, b) = (&rects[i], &rects[j]);
                let x_overlap = a.left < b.right && b.left < a.right;
                let y_overlap = a.top < b.bottom && b.top < a.bottom;
                assert!(!(x_overlap && y_overlap), "cells {i} and {j} overlap");
            }
        }
    }

    #[test]
    fn adjust_reports_panes_that_cannot_fit() {
        // Two 900px minimums cannot both fit in 984px: both panes are
        // reported unfit and the rects stay inside the work area.
        let layout = vec![
            NormRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.0,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
            NormRect {
                x: 0.5,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
        ];
        let mins = vec![(900, 100), (900, 100), (100, 100), (100, 100)];
        let (rects, unfit) = super::adjust_layout_rects(&layout, work(), 8, 8, &mins);
        assert!(unfit.contains(&0) && unfit.contains(&1), "unfit: {unfit:?}");
        for r in &rects {
            assert!(r.left >= 8 && r.top >= 8 && r.right <= 992 && r.bottom <= 492);
        }
    }

    #[test]
    fn adjust_height_moves_the_row_line() {
        let layout = grid_2x2();
        let mins = vec![(100, 350), (100, 100), (100, 100), (100, 100)];
        let (rects, unfit) = super::adjust_layout_rects(&layout, work(), 8, 8, &mins);
        assert!(unfit.is_empty(), "unfit: {unfit:?}");
        assert!(rects[0].bottom - rects[0].top >= 350);
        assert_eq!(rects[2].top - rects[0].bottom, 8);
        assert_eq!(rects[2].bottom, 492);
    }
}
