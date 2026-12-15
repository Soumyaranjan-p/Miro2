//! Manual tiling test harness (not part of the app).
//!
//! Raises the windows whose process name matches each command-line pattern
//! to the top of the z-order (in pattern order), then applies the 2x2 grid
//! through the real tiling engine and prints target vs actual rects.
//!
//! Usage:
//!   cargo run --example tiling_test -- claude brave windowsterminal windowsterminal
//!   cargo run --example tiling_test -- --layout 2cols claude brave
//!   cargo run --example tiling_test -- --restore
//!
//! Stop the Miro app first so its notch window is not enumerated as a
//! tileable window by the harness process.

use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    HWND_TOP, IsIconic, IsZoomed, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos, ShowWindow,
};
use windows::core::BOOL;

use miro_lib::tiling::{NormRect, apply_debug, restore};

fn layout_by_name(name: &str) -> Option<Vec<NormRect>> {
    let r = |x: f64, y: f64, w: f64, h: f64| NormRect { x, y, w, h };
    let layout = match name {
        "2x2" | "grid-2x2" => vec![
            r(0.0, 0.0, 0.5, 0.5),
            r(0.5, 0.0, 0.5, 0.5),
            r(0.0, 0.5, 0.5, 0.5),
            r(0.5, 0.5, 0.5, 0.5),
        ],
        "2cols" => vec![r(0.0, 0.0, 0.5, 1.0), r(0.5, 0.0, 0.5, 1.0)],
        "3cols" => vec![
            r(0.0, 0.0, 1.0 / 3.0, 1.0),
            r(1.0 / 3.0, 0.0, 1.0 / 3.0, 1.0),
            r(2.0 / 3.0, 0.0, 1.0 / 3.0, 1.0),
        ],
        "4cols" => vec![
            r(0.0, 0.0, 0.25, 1.0),
            r(0.25, 0.0, 0.25, 1.0),
            r(0.5, 0.0, 0.25, 1.0),
            r(0.75, 0.0, 0.25, 1.0),
        ],
        _ => return None,
    };
    Some(layout)
}

#[derive(Clone)]
struct Found {
    hwnd: HWND,
    pid: u32,
    process: String,
    title: String,
}

fn process_name(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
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
        let _ = CloseHandle(handle);
        if !ok {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..size as usize]);
        path.rsplit('\\').next().unwrap_or(&path).to_string()
    }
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

struct Collector {
    found: Vec<Found>,
    self_pid: u32,
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let collector = unsafe { &mut *(lparam.0 as *mut Collector) };
    // Visibility is not required: Claude's main window reports invisible to
    // this probe yet is the window the user sees. The engine shows hidden
    // windows before tiling anyway.
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 || pid == collector.self_pid {
        return BOOL(1);
    }
    let process = process_name(pid);
    if process.eq_ignore_ascii_case("miro.exe") {
        return BOOL(1);
    }
    let title = window_title(hwnd);
    if title.trim().is_empty() {
        return BOOL(1);
    }
    // Skip stub windows (e.g. Windows Terminal's 198x56 shell window).
    let mut rect = windows::Win32::Foundation::RECT::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rect) }.is_ok()
        && !unsafe { IsIconic(hwnd).as_bool() }
        && (rect.right - rect.left < 300 || rect.bottom - rect.top < 200)
    {
        return BOOL(1);
    }
    collector.found.push(Found {
        hwnd,
        pid,
        process,
        title,
    });
    BOOL(1)
}

fn main() {
    // Physical pixels, matching the DPI-aware apps being tiled; without
    // this every rect the harness (and the engine inside it) sees is
    // virtualized to logical pixels and the grid lands at the wrong scale.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--restore") {
        match restore() {
            Ok(count) => println!("restored {count} window(s)"),
            Err(err) => println!("restore failed: {err}"),
        }
        return;
    }

    let restore_test = args.iter().any(|a| a == "--restore-test");
    let mut layout_name = "grid-2x2".to_string();
    let mut patterns: Vec<String> = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--layout" {
            if let Some(name) = iter.next() {
                layout_name = name.clone();
            }
        } else if let Some(name) = arg.strip_prefix("--layout=") {
            layout_name = name.to_string();
        } else if arg.starts_with("--") {
            // other flags (--restore-test) handled above
        } else {
            patterns.push(arg.to_lowercase());
        }
    }

    let Some(layout) = layout_by_name(&layout_name) else {
        eprintln!("unknown layout {layout_name} (try grid-2x2, 2cols, 3cols, 4cols)");
        std::process::exit(2);
    };
    if patterns.is_empty() {
        eprintln!("usage: tiling_test [--layout <name>] <process-pattern>...");
        std::process::exit(2);
    }

    let mut collector = Collector {
        found: Vec::new(),
        self_pid: std::process::id(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(collect),
            LPARAM(&mut collector as *mut Collector as isize),
        );
    }

    // Pick, per pattern, the first still-unused matching window in z-order.
    let mut picked: Vec<Found> = Vec::new();
    let mut used: Vec<isize> = Vec::new();
    for pattern in &patterns {
        match collector.found.iter().find(|w| {
            !used.contains(&(w.hwnd.0 as isize))
                && w.process.to_lowercase().contains(pattern.as_str())
        }) {
            Some(w) => {
                used.push(w.hwnd.0 as isize);
                picked.push(w.clone());
                println!(
                    "pattern {pattern:<18} -> {} | {} | pid {}",
                    w.process, w.title, w.pid
                );
            }
            None => eprintln!("pattern {pattern:<18} -> NO MATCHING WINDOW"),
        }
    }
    if picked.is_empty() {
        eprintln!("nothing to tile");
        std::process::exit(1);
    }

    // Raise in reverse so pattern order becomes z-order (front first).
    for w in picked.iter().rev() {
        unsafe {
            if IsIconic(w.hwnd).as_bool() {
                let _ = ShowWindow(w.hwnd, SW_RESTORE);
            }
            let _ = ShowWindow(w.hwnd, SW_SHOW);
            let _ = SetWindowPos(
                w.hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    sleep(Duration::from_millis(400));

    if restore_test {
        // Record originals, tile twice (2x2 then 2cols then 3cols), then
        // restore once: every window must come back to its original rect
        // and maximized/minimized state, however many layouts ran between.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        struct Orig {
            hwnd: isize,
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            maximized: bool,
        }
        let read = |hwnd: HWND| {
            let mut rect = windows::Win32::Foundation::RECT::default();
            let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
            Orig {
                hwnd: hwnd.0 as isize,
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
                maximized: unsafe { IsZoomed(hwnd).as_bool() },
            }
        };
        let originals: Vec<Orig> = picked.iter().map(|w| read(w.hwnd)).collect();
        for name in ["grid-2x2", "2cols", "3cols"] {
            let lay = layout_by_name(name).unwrap();
            match apply_debug(&lay, 8) {
                Ok((a, _)) => println!(
                    "[restore-test] applied {name}: moved={} found={}",
                    a.moved, a.found
                ),
                Err(e) => {
                    eprintln!("[restore-test] apply {name} failed: {e}");
                    std::process::exit(1);
                }
            }
            sleep(Duration::from_millis(300));
        }
        match restore() {
            Ok(n) => println!("[restore-test] restore() -> {n} window(s)"),
            Err(e) => {
                eprintln!("[restore-test] restore failed: {e}");
                std::process::exit(1);
            }
        }
        sleep(Duration::from_millis(600));
        let mut all_ok = true;
        for (w, orig) in picked.iter().zip(originals.iter()) {
            let now = read(w.hwnd);
            let ok = now == *orig;
            all_ok &= ok;
            println!(
                "[restore-test] {} | {} | orig ({},{})-({},{}) max={} -> now ({},{})-({},{}) max={} | {}",
                w.process,
                short_title(&w.title, 30),
                orig.left,
                orig.top,
                orig.right,
                orig.bottom,
                orig.maximized,
                now.left,
                now.top,
                now.right,
                now.bottom,
                now.maximized,
                if ok { "PASS" } else { "FAIL" }
            );
        }
        println!(
            "[restore-test] {}",
            if all_ok { "ALL PASS" } else { "FAILURES ABOVE" }
        );
        std::process::exit(if all_ok { 0 } else { 1 });
    }

    let (applied, placements) = match apply_debug(&layout, 8) {
        Ok(out) => out,
        Err(err) => {
            eprintln!("apply failed: {err}");
            std::process::exit(1);
        }
    };

    println!();
    println!(
        "panes={} found={} moved={} unfit={:?}",
        applied.panes, applied.found, applied.moved, applied.unfit
    );
    println!(
        "{:<4} {:<22} {:<34} {:<26} {:<26} {:<8} {:<12} {}",
        "#", "app", "title", "target (L,T)-(R,B)", "actual (L,T)-(R,B)", "resized", "min", "status"
    );
    for p in &placements {
        println!(
            "{:<4} {:<22} {:<34} ({:>4},{:>4})-({:>4},{:>4}) ({:>4},{:>4})-({:>4},{:>4}) {:<8} {:>4}x{:<7} {} hung={} cloaked={} resp={:?}ms black={:?}%->{}%",
            p.index,
            app_of(&picked, p),
            short_title(&p.title, 33),
            p.target.left,
            p.target.top,
            p.target.right,
            p.target.bottom,
            p.actual.left,
            p.actual.top,
            p.actual.right,
            p.actual.bottom,
            p.resized,
            p.min_width,
            p.min_height,
            p.status,
            p.hung,
            p.cloaked,
            p.responded_ms,
            p.black_start_pct,
            p.black_end_pct
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".into()),
        );
    }
}

fn short_title(title: &str, max: usize) -> String {
    if title.chars().count() <= max {
        title.to_string()
    } else {
        format!(
            "{}…",
            title
                .chars()
                .take(max.saturating_sub(1))
                .collect::<String>()
        )
    }
}

fn app_of(picked: &[Found], p: &miro_lib::tiling::PlacementDebug) -> String {
    picked
        .iter()
        .find(|w| w.hwnd.0 as isize == p.hwnd)
        .map(|w| short_title(&w.process, 21))
        .unwrap_or_else(|| short_title(&p.title, 21))
}
