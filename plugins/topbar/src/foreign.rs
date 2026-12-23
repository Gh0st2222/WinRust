//! The style reaches the programs WinRust does not draw: their DWM frame (dark caption, border and
//! caption colour) follows the current style, and on Oxid the border takes the accent. A thread walks
//! the top-level windows once a second and dresses the ones that appeared; a style change re-dresses
//! them all. `0` in %ProgramData%\WinRust\foreign-look.txt switches it off and puts Windows' own
//! colours back (DWMWA_COLOR_DEFAULT); the switch itself never writes over a program's choice.
use super::*;
use std::collections::HashSet;

/// Programs whose windows dress themselves: they call `apply_frame` and would only fight this.
const OWN: &[&str] = &[
    "topbar.exe", "reshell.exe", "oxid-settings.exe", "rs.exe", "rs-launcher.exe", "rs-shell.exe",
    "rs-wallpaper.exe", "rs-du.exe", "debloat.exe", "rust-explorer.exe", "rust-settings.exe",
    "rust-shortcuts.exe", "rtaskmgr-win32.exe", "wintools.exe", "wiztree.exe", "photoview.exe",
    "purge.exe", "winrust.exe", "plugin-launcher.exe",
];

/// Classes that are part of the desktop or the shell, not app windows.
const SKIP_CLASS: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "XamlExplorerHostIslandWindow"];

pub fn spawn() {
    std::thread::spawn(|| loop {
        unsafe { apply() };
        std::thread::sleep(std::time::Duration::from_secs(1));
    });
}

/// Whether the foreign look is on: the switch file is read once a pass, `0` turns it off.
fn on() -> bool {
    let read = winrust_common::style::data_file("foreign-look.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim() != "0");
    read.unwrap_or(true)
}

/// The colours of the pass: (dark caption, border, caption), from the current style.
fn ink() -> (u32, u32, u32) {
    let s = style();
    let p = pal();
    if s.glass() {
        (!s.light() as u32, p.accent, winrust_common::style::mix(p.bg, p.accent, 0.14))
    } else {
        (!s.light() as u32, p.line, p.bg)
    }
}

unsafe fn apply() {
    use std::sync::Mutex;
    static STATE: Mutex<Option<(HashSet<isize>, (u32, u32, u32))>> = Mutex::new(None);
    if !on() {
        // the windows we dressed go back to Windows' own colours
        if let Some((done, _)) = STATE.lock().unwrap().take() {
            for w in done {
                undress(w as HWND);
            }
        }
        return;
    }
    let key = ink();
    {
        let mut st = STATE.lock().unwrap();
        let same = matches!(st.as_ref(), Some((_, a)) if *a == key);
        if !same {
            *st = Some((HashSet::new(), key)); // a style change: every window is dressed again
        }
    }
    let mut st = STATE.lock().unwrap();
    let (done, _) = st.as_mut().unwrap();
    let mut seen: HashSet<isize> = HashSet::new();
    let mut ctx = (&mut seen, &mut *done, key);
    EnumWindows(Some(dress), &mut ctx as *mut _ as isize);
    done.clone_from(&seen); // the ones that closed drop out, the new ones are in
}

/// Everything a window needs before it counts as a dressed app window.
unsafe extern "system" fn dress(w: HWND, lp: isize) -> i32 {
    let (seen, done, key) = &mut *(lp as *mut (&mut HashSet<isize>, &mut HashSet<isize>, (u32, u32, u32)));
    if !dressable(w) {
        return 1;
    }
    seen.insert(w as isize);
    if done.contains(&(w as isize)) {
        return 1;
    }
    set(w, 20, key.0); // immersive dark mode
    set(w, 34, key.1); // the border, the accent ring on Oxid
    set(w, 35, key.2); // the caption
    done.insert(w as isize);
    1
}

/// Windows' own colours back: the default border and caption, light mode.
unsafe fn undress(w: HWND) {
    set(w, 20, 0);
    set(w, 34, 0xFFFF_FFFF); // DWMWA_COLOR_DEFAULT
    set(w, 35, 0xFFFF_FFFF);
}

unsafe fn set(w: HWND, attr: u32, v: u32) {
    DwmSetWindowAttribute(w, attr, &v as *const u32 as _, 4);
}

/// A visible, uncloaked, framed top-level window of another program.
unsafe fn dressable(w: HWND) -> bool {
    if IsWindowVisible(w) == 0 {
        return false;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(w, 14, &mut cloaked as *mut _ as *mut _, 4);
    if cloaked != 0 {
        return false;
    }
    let exs = GetWindowLongW(w, GWL_EXSTYLE) as u32;
    if exs & WS_EX_TOOLWINDOW != 0 {
        return false;
    }
    let st = GetWindowLongW(w, GWL_STYLE) as u32;
    if st & (WS_CAPTION | WS_THICKFRAME) == 0 {
        return false;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(w, cls.as_mut_ptr(), 64).max(0) as usize;
    let class = String::from_utf16_lossy(&cls[..n]);
    if SKIP_CLASS.iter().any(|c| class.starts_with(c)) {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    match winrust_common::proc::exe_name(pid) {
        Some(exe) => !OWN.iter().any(|o| exe.eq_ignore_ascii_case(o)),
        None => false, // a protected process's windows keep their own frame
    }
}
