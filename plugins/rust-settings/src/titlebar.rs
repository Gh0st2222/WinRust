//! The title bar, drawn by the app. In Oxid it is the same frosted glass as the rest of the window (the shared glass
//! module); in the other styles it is the style's caption colour. Windows' own caption is taken out (WM_NCCALCSIZE),
//! so dragging, snapping and double-click maximise stay Windows' (WM_NCHITTEST answers HTCAPTION for the bar).

use super::*;
use std::cell::Cell;

const TB_H: i32 = 36; // logical px

/// (height in device px, dpi)
pub(super) fn scale() -> (i32, i32) {
    let dpi = APP.with_borrow(|a| a.dpi).max(96);
    ((TB_H * dpi + 48) / 96, dpi)
}

/// Height of the title bar in device pixels.
pub(super) fn height() -> i32 {
    scale().0
}

thread_local! {
    /// Caption button under the pointer: 0 none, 1 minimise, 2 maximise / restore, 3 close.
    static HOT: Cell<i32> = const { Cell::new(0) };
}

fn buttons(cw: i32, dpi: i32) -> [(i32, i32, i32); 3] {
    let w = (46 * dpi + 48) / 96;
    [(1, cw - 3 * w, cw - 2 * w), (2, cw - 2 * w, cw - w), (3, cw - w, cw)]
}

/// Which caption button is at `(x, y)` (window pixels): 0 none, 1 minimise, 2 maximise / restore, 3 close.
pub(super) fn hit(x: i32, y: i32, cw: i32) -> i32 {
    let (h, dpi) = scale();
    if y < 0 || y >= h {
        return 0;
    }
    buttons(cw, dpi).into_iter().find(|&(_, l, r)| x >= l && x < r).map_or(0, |(k, ..)| k)
}

/// Hover over the bar: `at` is the pointer in window pixels, None when it is not on the bar.
pub(super) fn hover(hwnd: HWND, at: Option<(i32, i32)>) {
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let now = at.map_or(0, |(x, y)| hit(x, y, rc.right));
    let changed = HOT.with(|h| {
        let was = h.get();
        h.set(now);
        was != now
    });
    if changed {
        let bar = RECT { left: 0, top: 0, right: rc.right, bottom: height() };
        unsafe { InvalidateRect(hwnd, &bar, 0) };
    }
}

/// A click on the bar: on a button it acts at once and true is returned (the content never sees it).
pub(super) fn click(hwnd: HWND, x: i32, y: i32) -> bool {
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let cmd = match hit(x, y, rc.right) {
        1 => SC_MINIMIZE,
        2 => if unsafe { IsZoomed(hwnd) } != 0 { SC_RESTORE } else { SC_MAXIMIZE },
        3 => SC_CLOSE,
        _ => return false,
    };
    unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0) };
    true
}

/// Right click on the bar: the window menu at the pointer.
pub(super) fn menu(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let m = GetSystemMenu(hwnd, 0);
        if m.is_null() {
            return;
        }
        let mut pt = POINT { x, y };
        ClientToScreen(hwnd, &mut pt);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
        if cmd != 0 {
            PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0);
        }
    }
}

/// Paints the bar into `dc` over `w` x `h` (device pixels). `glass`: the pixels already hold the frosted backdrop
/// (Oxid); otherwise the style's caption colour fills the bar.
pub(super) unsafe fn paint(hwnd: HWND, dc: HDC, w: i32, h: i32, t: &Theme, fonts: [isize; 6], glass: bool) {
    unsafe {
        set_text_clip(RECT { left: 0, top: 0, right: w, bottom: h });
        if !glass {
            // the caption colour Windows' own caption had: one surface with the sidebar, accent ring on Oxid
            let (cap, _) = winrust_common::style::frame_ink(t.side, t.sep);
            let b = CreateSolidBrush(cap);
            let r = RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(dc, &r, b);
            DeleteObject(b as _);
        }
        let (_, dpi) = scale();
        let s = |v: i32| (v * dpi + 48) / 96;
        // the app icon and the window title
        let isz = s(16);
        let icon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as HICON;
        if !icon.is_null() {
            DrawIconEx(dc, s(12), (h - isz) / 2, icon, isz, isz, 0, null_mut(), DI_NORMAL);
        }
        let title: &str = t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tr: "Ayarlar", tw: "設定", uk: "Параметри");
        text(dc, fonts[3], title, RECT { left: s(38), top: 0, right: w - s(150), bottom: h }, t.fg, DT_LEFT);
        // the caption buttons: minimise, maximise / restore, close
        let gf = CreateFontW(-s(10), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
        let hot = HOT.with(|x| x.get());
        for (k, l, r) in buttons(w, dpi) {
            let rect = RECT { left: l, top: 0, right: r, bottom: h };
            let (back, ink) = if k == 3 {
                if hot == 3 { (Some(rgb(196, 43, 28)), rgb(255, 255, 255)) } else { (None, t.fg) }
            } else if hot == k {
                (Some(mix(t.bg, t.fg, 0.10)), t.fg)
            } else {
                (None, t.fg)
            };
            if let Some(c) = back {
                let b = CreateSolidBrush(c);
                FillRect(dc, &rect, b);
                DeleteObject(b as _);
            }
            let glyph = match k {
                1 => "\u{E921}",
                2 => if IsZoomed(hwnd) != 0 { "\u{E923}" } else { "\u{E922}" },
                _ => "\u{E8BB}",
            };
            text(dc, gf as isize, glyph, rect, ink, DT_CENTER);
        }
        flush_text(dc);
        DeleteObject(gf as _);
    }
}
