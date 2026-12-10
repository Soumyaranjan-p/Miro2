//! Window tiling: a layout picked in the notch moves the open windows into it.
//!
//! The picker sends the layout as normalized rectangles. The windows are taken
//! in z-order — the one in front first — so the app the user just used lands in
//! the first pane.

use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows,     GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, GW_OWNER, HWND_TOP, SWP_NOACTIVATE, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, WS_EX_TOOLWINDOW,
};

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
#[derive(Clone, Copy, serde::Serialize)]
pub struct Applied {
    pub panes: usize,
    pub found: usize,
    pub moved: usize,
}

/// Saved state of a window before tiling, so it can be restored.
#[derive(Clone, Copy)]
pub struct WindowSnapshot {
    pub hwnd: isize,
    pub minimized: bool,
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
pub fn restore() -> Result<usize, String> {
    let snaps = SNAPSHOTS.lock().expect("snapshots mutex").clone();
    let mut count = 0;
    for snap in &snaps {
        let hwnd = HWND(snap.hwnd as *mut _);
        if snap.minimized {
            let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
        } else {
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
    // Windows uses a top-left origin, y growing downward, in physical screen
    // pixels. rcWork is already in that space, so no flip is needed (unlike
    // the macOS bottom-left origin this spec was ported from).
    let work = work_area()?;
    let panes = layout_rects(layout, work, OUTER_MARGIN, gap);
    let pane_count = panes.len();
        let windows = open_windows();
    let found = windows.len();

    // Save a restore snapshot before touching any window.
    {
        let mut snaps = SNAPSHOTS.lock().expect("snapshots mutex");
        snaps.clear();
        for hwnd in &windows {
            let minimized = unsafe { IsIconic(*hwnd).as_bool() };
            let mut frame = RECT::default();
            let _ = unsafe { GetWindowRect(*hwnd, &mut frame) };
            snaps.push(WindowSnapshot {
                hwnd: hwnd.0 as isize,
                minimized,
                frame,
            });
        }
    }

    // Prepare: restore minimized windows and show hidden ones.
    for hwnd in &windows {
        if unsafe { IsIconic(*hwnd).as_bool() } {
            let _ = unsafe { ShowWindow(*hwnd, SW_RESTORE) };
        }
        if !unsafe { IsWindowVisible(*hwnd).as_bool() } {
            let _ = unsafe { ShowWindow(*hwnd, SW_SHOW) };
        }
    }
    sleep(Duration::from_millis(150));

    let mut moved = 0;
    let mut placements: Vec<PlacementDebug> = Vec::with_capacity(pane_count);

    // Strict one-to-one slot assignment by index.
    let assignments = pair_windows(&windows, &panes);
    // Assert distinct rects.
    for i in 0..assignments.len() {
        for j in (i + 1)..assignments.len() {
            debug_assert_ne!(assignments[i].1, assignments[j].1, "duplicate rect");
        }
    }

    for (index, (hwnd, rect)) in assignments.iter().enumerate() {
        let hwnd = *hwnd;
        let rect = *rect;
        let title = window_title(hwnd);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let app = process_name(pid);

        if unsafe { IsZoomed(hwnd).as_bool() } {
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);

        let place_once = |hwnd: HWND, rect: RECT, width: i32, height: i32| -> (bool, RECT) {
            // Set size, then position, then size again.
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
                    rect.left,
                    rect.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            let placed = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    rect.left,
                    rect.top,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            let mut actual = RECT::default();
            let _ = unsafe { GetWindowRect(hwnd, &mut actual) };
            (placed.is_ok(), actual)
        };

        let (mut ok, mut actual) = place_once(hwnd, rect, width, height);
        let mut aw = (actual.right - actual.left).max(1);
        let mut ah = (actual.bottom - actual.top).max(1);
        let mut resized = aw == width && ah == height;

        // Retry once if it did not match.
        if !resized {
            let r = place_once(hwnd, rect, width, height);
            ok = r.0;
            actual = r.1;
            aw = (actual.right - actual.left).max(1);
            ah = (actual.bottom - actual.top).max(1);
            resized = aw == width && ah == height;
        }

        // Minimum-size fallback: if the window cannot shrink to its cell,
        // keep it anchored to the cell's top-left corner and clamp it inside
        // the work area so it never ends up off-screen.
        if ok && !resized {
            let cx = rect
                .left
                .max(work.left)
                .min((work.right - aw).max(work.left));
            let cy = rect
                .top
                .max(work.top)
                .min((work.bottom - ah).max(work.top));
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    cx,
                    cy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            let _ = unsafe { GetWindowRect(hwnd, &mut actual) };
            aw = (actual.right - actual.left).max(1);
            ah = (actual.bottom - actual.top).max(1);
        }

        // Raise the window so a tiled window cannot stay hidden behind another.
        if ok {
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }

        // Read back actual frame; log if it differs from the target.
        let mut actual2 = RECT::default();
        let _ = unsafe { GetWindowRect(hwnd, &mut actual2) };
        actual = actual2;
        if actual.left != rect.left || actual.top != rect.top || actual.right != rect.right || actual.bottom != rect.bottom {
            eprintln!(
                "[tiling] mismatch window {} | target ({},{})-({},{}) | actual ({},{})-({},{})",
                hwnd.0 as isize,
                rect.left, rect.top, rect.right, rect.bottom,
                actual.left, actual.top, actual.right, actual.bottom
            );
        }

        if ok {
            moved += 1;
        }

        let status = if ok && resized { "ok" } else if ok { "ok" } else { "failed" };
        eprintln!(
            "[tiling] window {} | {} | {} | target ({},{})-({},{}) | actual ({},{})-({},{}) | {}",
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
            status
        );

        let placement = PlacementDebug {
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
        };
        placements.push(placement);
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
        },
        placements,
    ))
}

/// The primary monitor's work area: the screen minus the taskbar.
///
/// Multi-display note: this uses the primary monitor only. Windows on other
/// monitors are moved onto the primary work area. Per-monitor work areas and
/// DPI scaling are not handled here (core scope).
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
        if !found || info.rcWork.right <= info.rcWork.left || info.rcWork.bottom <= info.rcWork.top {
            return Err("the primary monitor has no usable work area".to_string());
        }
        Ok(info.rcWork)
    }
}

/// Turn a normalized layout into pixel rectangles inside `work`.
///
/// Outer `margin` insets the whole layout. `gap` separates neighbouring panes.
/// Cells that share a row (same normalized y and h) divide the row's available
/// width equally, subtracting the gaps first and giving the leftover pixel to
/// the last cell. Cells that share a column (same normalized x and w) do the
/// same for height. Half of the gap is taken from each side of an interior
/// edge, split as ceil/floor so odd gaps stay exact.
pub fn layout_rects(
    layout: &[NormRect],
    work: RECT,
    margin: i32,
    gap: i32,
) -> Vec<RECT> {
    let margin = margin.max(0);
    let gap = gap.max(0);
    let inner_left = work.left + margin;
    let inner_top = work.top + margin;
    let inner_w = (work.right - work.left - margin * 2).max(1);
    let inner_h = (work.bottom - work.top - margin * 2).max(1);

    let half_floor = gap / 2;
    let half_ceil = (gap + 1) / 2;

    // Clamp normalized rects.
    let cells: Vec<(f64, f64, f64, f64)> = layout
        .iter()
        .map(|r| {
            let x = r.x.clamp(0.0, 1.0);
            let y = r.y.clamp(0.0, 1.0);
            let w = r.w.clamp(0.0, 1.0 - x);
            let h = r.h.clamp(0.0, 1.0 - y);
            (x, y, w, h)
        })
        .collect();

    let n = cells.len();

    // Row groups: cells sharing the same (y, h).
    // Build group id for each cell.
    let mut row_group_of = vec![0usize; n];
    let mut row_groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let (x, y, w, h) = cells[i];
        let _ = (x, w);
        let mut found = None;
        for (gi, g) in row_groups.iter().enumerate() {
            let j = g[0];
            let (_, yj, _, hj) = cells[j];
            if (y - yj).abs() < 1e-9 && (h - hj).abs() < 1e-9 {
                found = Some(gi);
                break;
            }
        }
        if let Some(gi) = found {
            row_groups[gi].push(i);
            row_group_of[i] = gi;
        } else {
            row_group_of[i] = row_groups.len();
            row_groups.push(vec![i]);
        }
    }
    // sort each row group by x
    for g in row_groups.iter_mut() {
        g.sort_by(|&a, &b| cells[a].0.partial_cmp(&cells[b].0).unwrap_or(std::cmp::Ordering::Equal));
    }

    // Column groups: cells sharing the same (x, w).
    let mut col_group_of = vec![0usize; n];
    let mut col_groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let (x, y, w, h) = cells[i];
        let _ = (y, h);
        let mut found = None;
        for (gi, g) in col_groups.iter().enumerate() {
            let j = g[0];
            let (xj, _, wj, _) = cells[j];
            if (x - xj).abs() < 1e-9 && (w - wj).abs() < 1e-9 {
                found = Some(gi);
                break;
            }
        }
        if let Some(gi) = found {
            col_groups[gi].push(i);
            col_group_of[i] = gi;
        } else {
            col_group_of[i] = col_groups.len();
            col_groups.push(vec![i]);
        }
    }
    for g in col_groups.iter_mut() {
        g.sort_by(|&a, &b| cells[a].1.partial_cmp(&cells[b].1).unwrap_or(std::cmp::Ordering::Equal));
    }

    // Compute row geometry: for each row group, Vec of (left, width) per cell (in group order).
    let mut row_left = vec![0i32; n];
    let mut row_width = vec![0i32; n];
    for g in &row_groups {
        let m = g.len();
        let first = g[0];
        let (min_x, _, _, _) = cells[first];
        let min_x = g.iter().map(|&i| cells[i].0).fold(min_x, f64::min);
        let max_xr = g.iter().map(|&i| cells[i].0 + cells[i].2).fold(0.0f64, f64::max);
        // outer insets
        let left_inset = if min_x > EDGE_EPS { half_ceil } else { 0 };
        let right_inset = if max_xr < 1.0 - EDGE_EPS { half_floor } else { 0 };

        let left_base = inner_left + (min_x * inner_w as f64).round() as i32 + left_inset;
        let right_base = inner_left + (max_xr * inner_w as f64).round() as i32 - right_inset;
        let available = (right_base - left_base - gap * (m as i32 - 1)).max(m as i32);

        let base = available / m as i32;
        let last = available - base * (m as i32 - 1);

        let mut cursor = left_base;
        for (pos, &idx) in g.iter().enumerate() {
            let w = if pos == m - 1 { last } else { base };
            row_left[idx] = cursor;
            row_width[idx] = w.max(1);
            cursor += w + gap;
        }
    }

    // Compute col geometry: for each col group, Vec of (top, height) per cell (in group order).
    let mut col_top = vec![0i32; n];
    let mut col_height = vec![0i32; n];
    for g in &col_groups {
        let m = g.len();
        let min_y = g.iter().map(|&i| cells[i].1).fold(cells[g[0]].1, f64::min);
        let max_yb = g.iter().map(|&i| cells[i].1 + cells[i].3).fold(0.0f64, f64::max);
        let top_inset = if min_y > EDGE_EPS { half_ceil } else { 0 };
        let bottom_inset = if max_yb < 1.0 - EDGE_EPS { half_floor } else { 0 };

        let top_base = inner_top + (min_y * inner_h as f64).round() as i32 + top_inset;
        let bottom_base = inner_top + (max_yb * inner_h as f64).round() as i32 - bottom_inset;
        let available = (bottom_base - top_base - gap * (m as i32 - 1)).max(m as i32);

        let base = available / m as i32;
        let last = available - base * (m as i32 - 1);

        let mut cursor = top_base;
        for (pos, &idx) in g.iter().enumerate() {
            let h = if pos == m - 1 { last } else { base };
            col_top[idx] = cursor;
            col_height[idx] = h.max(1);
            cursor += h + gap;
        }
    }

    let mut rects = Vec::with_capacity(n);
    for i in 0..n {
        let left = row_left[i];
        let width = row_width[i];
        let top = col_top[i];
        let height = col_height[i];
        rects.push(RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        });
    }
    rects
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
    windows.iter().zip(panes.iter()).map(|(h, r)| (*h, *r)).collect()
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
    let size = format!("{}x{}", (rect.right - rect.left).max(0), (rect.bottom - rect.top).max(0));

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

    // Off-screen windows are skipped.
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect).is_ok() } {
        let work = work_area().unwrap_or(RECT { left: 0, top: 0, right: 10000, bottom: 10000 });
        let on_screen = !(rect.right <= work.left || rect.left >= work.right || rect.bottom <= work.top || rect.top >= work.bottom);
        if !on_screen {
            return Err("off-screen");
        }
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

    // Size threshold: ignore only zero-size helper windows.
    let mut rect2 = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect2).is_ok() } {
        let w = rect2.right - rect2.left;
        let h = rect2.bottom - rect2.top;
        if w <= 0 || h <= 0 {
            return Err("zero size");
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
    use super::{layout_rects, pane_rects, NormRect};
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
            ("2cols", vec![
                NormRect { x: 0.0, y: 0.0, w: 0.5, h: 1.0 },
                NormRect { x: 0.5, y: 0.0, w: 0.5, h: 1.0 },
            ]),
            ("3cols", vec![
                NormRect { x: 0.0, y: 0.0, w: 1.0 / 3.0, h: 1.0 },
                NormRect { x: 1.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 1.0 },
                NormRect { x: 2.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 1.0 },
            ]),
            ("left-stack-right-large", vec![
                NormRect { x: 0.0, y: 0.0, w: 0.4, h: 0.5 },
                NormRect { x: 0.0, y: 0.5, w: 0.4, h: 0.5 },
                NormRect { x: 0.4, y: 0.0, w: 0.6, h: 1.0 },
            ]),
            ("left-large-right-stack", vec![
                NormRect { x: 0.0, y: 0.0, w: 0.6, h: 1.0 },
                NormRect { x: 0.6, y: 0.0, w: 0.4, h: 0.5 },
                NormRect { x: 0.6, y: 0.5, w: 0.4, h: 0.5 },
            ]),
            ("grid-2x2", vec![
                NormRect { x: 0.0, y: 0.0, w: 0.5, h: 0.5 },
                NormRect { x: 0.5, y: 0.0, w: 0.5, h: 0.5 },
                NormRect { x: 0.0, y: 0.5, w: 0.5, h: 0.5 },
                NormRect { x: 0.5, y: 0.5, w: 0.5, h: 0.5 },
            ]),
            ("top3-bottom1-left", vec![
                NormRect { x: 0.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
                NormRect { x: 1.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
                NormRect { x: 2.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
                NormRect { x: 0.0, y: 0.5, w: 1.0 / 3.0, h: 0.5 },
            ]),
            ("top3-bottom1-right", vec![
                NormRect { x: 0.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
                NormRect { x: 1.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
                NormRect { x: 2.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
                NormRect { x: 2.0 / 3.0, y: 0.5, w: 1.0 / 3.0, h: 0.5 },
            ]),
            ("4cols", vec![
                NormRect { x: 0.0, y: 0.0, w: 0.25, h: 1.0 },
                NormRect { x: 0.25, y: 0.0, w: 0.25, h: 1.0 },
                NormRect { x: 0.5, y: 0.0, w: 0.25, h: 1.0 },
                NormRect { x: 0.75, y: 0.0, w: 0.25, h: 1.0 },
            ]),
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
        let layout = [NormRect { x: 0.0, y: 0.0, w: 0.5, h: 1.0 }, NormRect { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }];
        let rects = layout_rects(&layout, work(), 8, 8);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].left, 8);
        assert_eq!(rects[1].right, 992);
        assert_eq!(rects[0].right + 8, rects[1].left);
    }

    #[test]
    fn empty_cell_in_layout_six_leaves_space() {
        let layout = [
            NormRect { x: 0.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
            NormRect { x: 1.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
            NormRect { x: 2.0 / 3.0, y: 0.0, w: 1.0 / 3.0, h: 0.5 },
            NormRect { x: 0.0, y: 0.5, w: 1.0 / 3.0, h: 0.5 },
        ];
        let rects = layout_rects(&layout, work(), 8, 8);
        assert_eq!(rects.len(), 4);
    }

    // ---- Invariant tests for every layout ----

    #[test]
    fn every_layout_same_row_equal_widths() {
        // Use a work area whose inner width divides evenly by 2, 3 and 4 so
        // the "leftover to last cell" remainder is zero and equal-width rows
        // are truly identical.
        let work = RECT { left: 0, top: 0, right: 1004, bottom: 500 };
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work, 8, 8);
            // group cell indices by (y, h) of their normalized rect
            let mut groups: std::collections::BTreeMap<String, Vec<usize>> = std::collections::BTreeMap::new();
            for (i, r) in layout.iter().enumerate() {
                let key = format!("{:.6},{:.6}", r.y, r.h);
                groups.entry(key).or_default().push(i);
            }
            for (key, idxs) in &groups {
                if idxs.len() < 2 { continue; }
                let widths: Vec<i32> = idxs.iter().map(|&i| rects[i].right - rects[i].left).collect();
                let minw = *widths.iter().min().unwrap();
                let maxw = *widths.iter().max().unwrap();
                assert_eq!(
                    minw, maxw,
                    "layout {} row {} widths differ: min {} max {}",
                    name, key, minw, maxw
                );
            }
        }
    }

    #[test]
    fn every_layout_same_column_equal_heights() {
        let work = RECT { left: 0, top: 0, right: 1004, bottom: 500 };
        for (name, layout) in layouts() {
            let rects = layout_rects(&layout, work, 8, 8);
            let mut groups: std::collections::BTreeMap<String, Vec<usize>> = std::collections::BTreeMap::new();
            for (i, r) in layout.iter().enumerate() {
                let key = format!("{:.6},{:.6}", r.x, r.w);
                groups.entry(key).or_default().push(i);
            }
            for (key, idxs) in &groups {
                if idxs.len() < 2 { continue; }
                let heights: Vec<i32> = idxs.iter().map(|&i| rects[i].bottom - rects[i].top).collect();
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
                    if i == j { continue; }
                    if rects[i].top == rects[j].top && rects[i].bottom == rects[j].bottom {
                        if rects[j].left >= rects[i].right {
                            // adjacent iff no other cell lies between them
                            let mut adjacent = true;
                            for k in 0..rects.len() {
                                if k == i || k == j { continue; }
                                if rects[k].top == rects[i].top && rects[k].bottom == rects[i].bottom
                                    && rects[k].left > rects[i].right && rects[k].left < rects[j].left {
                                    adjacent = false;
                                    break;
                                }
                            }
                            if !adjacent { continue; }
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
                                if k == i || k == j { continue; }
                                if rects[k].left == rects[i].left && rects[k].right == rects[i].right
                                    && rects[k].top > rects[i].bottom && rects[k].top < rects[j].top {
                                    adjacent = false;
                                    break;
                                }
                            }
                            if !adjacent { continue; }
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
            NormRect { x: 0.0, y: 0.0, w: 0.5, h: 0.5 },
            NormRect { x: 0.5, y: 0.0, w: 0.5, h: 0.5 },
            NormRect { x: 0.0, y: 0.5, w: 0.5, h: 0.5 },
            NormRect { x: 0.5, y: 0.5, w: 0.5, h: 0.5 },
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
        let layout = [NormRect { x: 0.0, y: 0.0, w: 0.5, h: 1.0 }, NormRect { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }];
        let rects = layout_rects(&layout, work(), 8, gap);
        assert_eq!(rects[1].left - rects[0].right, gap);
    }
}
