//! The WinRust title bar for apps that keep their own layout: app icon, window title, minimise / maximise / close.
//!
//! The bar lives in the window's non-client strip, so the client area keeps its place below it and an app's own
//! layout and child controls need no change. `WM_NCCALCSIZE` puts the client edge below the bar, `WM_NCPAINT` paints
//! the bar (Windows' own caption is not drawn), `WM_NCHITTEST` makes the strip drag the window, and the buttons work
//! on the client messages Windows sends for them. Dragging, snapping, double-click maximise and the right-click
//! window menu stay Windows' own.

use crate::style::{frame_ink, icon_face, mix, msg, pal, rgb, ui_face};
use std::cell::RefCell;
use std::mem::size_of;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, FillRect, GetMonitorInfoW, GetWindowDC, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MonitorFromWindow, ReleaseDC, SetBkMode, SetTextColor, SelectObject, TRANSPARENT,
};
#[cfg(feature = "glass")]
use windows_sys::Win32::Graphics::Gdi::SetViewportOrgEx;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DrawIconEx, GCLP_HICONSM, GWL_STYLE, GetClassLongPtrW, GetClientRect, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, HTCAPTION, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HICON, ICON_BIG, ICON_SMALL, IsIconic, IsZoomed,
    NCCALCSIZE_PARAMS, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SM_CXFRAME, SM_CXPADDEDBORDER, SM_CXVSCROLL, SM_CYHSCROLL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_GETICON, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCMOUSELEAVE, WM_NCPAINT, WM_THEMECHANGED, WS_CAPTION, WS_HSCROLL, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME, WS_VSCROLL,
};

// WM_MOUSELEAVE lives in Win32::UI::Controls in windows-sys; the same value as the header
const WM_MOUSELEAVE: u32 = 0x02A3;

const TB_H: i32 = 36; // logical px
const SUBCLASS_ID: usize = 0x5442; // 'TB'
// caption buttons a window has, from its style
const F_MIN: u8 = 1;
const F_MAX: u8 = 2;
const F_CLOSE: u8 = 4;

/// A strip the app draws directly under the title bar (the WinRust apps' own menu row: Windows' menu bar keeps
/// Windows' caption metrics and colours, so it cannot sit under this bar). Its height is 0 when the window has none.
pub struct Row {
    /// Height in device pixels at the time of the call.
    pub height: fn(HWND) -> i32,
    /// Paints the row into `dc` over `r` (window pixels; the background is already filled with the style's colour).
    pub paint: fn(HWND, HDC, RECT),
    /// The pointer is at `(x, y)` of the row (window pixels); `x` is -1 when it is not on the row.
    pub hover: fn(HWND, i32, i32),
    /// A click at `(x, y)` (client pixels, negative y: the row sits above the client edge) was taken by the row.
    pub click: fn(HWND, i32, i32),
}

thread_local! {
    /// Caption button under the pointer for each hooked window: 0 none, 1 minimise, 2 maximise / restore, 3 close.
    static HOT: RefCell<Vec<(isize, u8)>> = const { RefCell::new(Vec::new()) };
    /// The row under the title bar of each hooked window that has one.
    static ROWS: RefCell<Vec<(isize, &'static Row)>> = const { RefCell::new(Vec::new()) };
}

/// The width of the window's own vertical scrollbar and the height of its horizontal one (0 without the style bit):
/// those scrollbars are non-client and stay where Windows draws them, right of / below the client area.
fn scrollbars(h: HWND, dpi: i32) -> (i32, i32) {
    let s = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let v = if s & WS_VSCROLL != 0 { unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, dpi as u32) } } else { 0 };
    let hz = if s & WS_HSCROLL != 0 { unsafe { GetSystemMetricsForDpi(SM_CYHSCROLL, dpi as u32) } } else { 0 };
    (v, hz)
}

fn row_of(h: HWND) -> Option<&'static Row> {
    ROWS.with_borrow(|v| v.iter().find(|&&(k, _)| k == h as isize).map(|&(_, r)| r))
}

fn row_h(h: HWND) -> i32 {
    row_of(h).map_or(0, |r| (r.height)(h).max(0))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Logical (96 dpi) pixels to device pixels.
fn sp(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}

fn dpi(h: HWND) -> i32 {
    let d = unsafe { GetDpiForWindow(h) } as i32;
    if d < 96 { 96 } else { d }
}

/// Height of the title bar in device pixels.
pub fn height(hwnd: HWND) -> i32 {
    sp(TB_H, dpi(hwnd))
}

/// The caption buttons a window's style turns on.
fn flags(h: HWND) -> u8 {
    let s = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let mut f = 0;
    if s & WS_MINIMIZEBOX != 0 {
        f |= F_MIN;
    }
    if s & WS_MAXIMIZEBOX != 0 {
        f |= F_MAX;
    }
    if s & WS_SYSMENU != 0 {
        f |= F_CLOSE;
    }
    f
}

/// The caption buttons that are on, placed right to left from the window's right edge: `(kind, left, right)`,
/// kind 1 minimise, 2 maximise / restore, 3 close. `w` is the bar width in device pixels.
pub fn buttons(w: i32, dpi: i32, flags: u8) -> ([(u8, i32, i32); 3], usize) {
    let bw = sp(46, dpi);
    let mut out = [(0u8, 0, 0); 3];
    let mut n = 0;
    for (k, on) in [(3u8, F_CLOSE), (2, F_MAX), (1, F_MIN)] {
        if flags & on != 0 {
            let r = w - n as i32 * bw;
            out[n] = (k, r - bw, r);
            n += 1;
        }
    }
    (out, n)
}

/// Which caption button is at `(x, y)` (bar pixels): 0 none, 1 minimise, 2 maximise / restore, 3 close.
pub fn hit(x: i32, y: i32, w: i32, dpi: i32, flags: u8) -> u8 {
    if y < 0 || y >= sp(TB_H, dpi) {
        return 0;
    }
    let (bs, n) = buttons(w, dpi, flags);
    bs[..n].iter().find(|&&(_, l, r)| x >= l && x < r).map_or(0, |&(k, ..)| k)
}

/// Where the bar is in window pixels: `(left, top, width)`. Edge to edge, or the work area when the window is
/// maximised (a maximised window's frame reaches past the screen edge).
unsafe fn geom(h: HWND, wr: &RECT) -> (i32, i32, i32) {
    if unsafe { IsZoomed(h) } != 0 {
        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        if !mon.is_null() && unsafe { GetMonitorInfoW(mon, &mut mi) } != 0 {
            return (mi.rcWork.left - wr.left, mi.rcWork.top - wr.top, mi.rcWork.right - mi.rcWork.left);
        }
    }
    (0, 0, wr.right - wr.left)
}

fn hot_of(h: HWND) -> u8 {
    HOT.with_borrow(|v| v.iter().find(|&&(k, _)| k == h as isize).map_or(0, |&(_, b)| b))
}

/// Repaints the bar and the row (e.g. after the row's own hover state changed).
pub fn repaint(hwnd: HWND) {
    unsafe { paint(hwnd) };
}

/// Stores the button under the pointer; true when it changed.
fn set_hot(h: HWND, b: u8) -> bool {
    HOT.with_borrow_mut(|v| {
        if let Some(e) = v.iter_mut().find(|e| e.0 == h as isize) {
            let was = e.1;
            e.1 = b;
            was != b
        } else {
            if b != 0 {
                v.push((h as isize, b));
            }
            b != 0
        }
    })
}

/// Hover over a caption button: repaints the bar when the button changed and asks for the leave notice.
unsafe fn hover(h: HWND, hot: u8) {
    if set_hot(h, hot) {
        unsafe { paint(h) };
    }
    if hot != 0 {
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
        unsafe { TrackMouseEvent(&mut t) };
    }
}

/// Oxid: paints the bar and the row under it as frosted glass like the body below - panes of the window's one glass
/// picture (so there is no seam). They are painted in client pixels: the DC origin moves to the client origin (client
/// y is negative above the client edge) for the blits, and back for the text. True when the glass was painted.
#[cfg(feature = "glass")]
unsafe fn glass_panes(h: HWND, dc: HDC, x0: i32, y0: i32, tb: i32, rh: i32, bw: i32) -> bool {
    if !crate::style::style().glass() {
        return false;
    }
    unsafe {
        SetViewportOrgEx(dc, x0, y0 + tb + rh, std::ptr::null_mut());
        crate::glass::paint(h, dc, RECT { left: 0, top: -(tb + rh), right: bw, bottom: -rh });
        if rh > 0 {
            crate::glass::paint(h, dc, RECT { left: 0, top: -rh, right: bw, bottom: 0 });
        }
        SetViewportOrgEx(dc, 0, 0, std::ptr::null_mut());
    }
    true
}

/// Without the `glass` feature of the common crate the bar is a solid strip in the caption colour.
#[cfg(not(feature = "glass"))]
unsafe fn glass_panes(_: HWND, _: HDC, _: i32, _: i32, _: i32, _: i32, _: i32) -> bool {
    false
}

/// Paints the bar into the window DC. Only the bar rectangle is written; the client area is the app's.
unsafe fn paint(h: HWND) {
    unsafe {
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut wr);
        let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
        if ww <= 0 || wh <= 0 {
            return;
        }
        let dpi = dpi(h);
        let tb = sp(TB_H, dpi);
        let (x0, y0, bw) = geom(h, &wr);
        let dc = GetWindowDC(h);
        if dc.is_null() {
            return;
        }
        let p = pal();
        let s = |v: i32| sp(v, dpi);
        let rh = row_h(h);
        let glass = glass_panes(h, dc, x0, y0, tb, rh, bw);
        // the caption colour of the style: the surface colour, accented on Oxid
        let cap = frame_ink(p.bg, p.line).0;
        let strip = RECT { left: x0, top: y0 + tb, right: x0 + bw, bottom: y0 + tb + rh };
        if !glass {
            let b = CreateSolidBrush(cap);
            FillRect(dc, &RECT { left: x0, top: y0, right: x0 + bw, bottom: y0 + tb }, b);
            DeleteObject(b);
            if rh > 0 {
                let rb = CreateSolidBrush(p.bg);
                FillRect(dc, &strip, rb);
                DeleteObject(rb);
            }
        }
        // the app's row under the bar (its menu row): the app draws its items in window pixels
        if rh > 0 {
            if let Some(row) = row_of(h) {
                (row.paint)(h, dc, strip);
            }
        }
        // the app icon and the window title
        let isz = s(16);
        let mut icon = SendMessageW(h, WM_GETICON, ICON_SMALL as usize, 0) as HICON;
        if icon.is_null() {
            icon = GetClassLongPtrW(h, GCLP_HICONSM) as HICON;
        }
        if icon.is_null() {
            icon = SendMessageW(h, WM_GETICON, ICON_BIG as usize, 0) as HICON;
        }
        if !icon.is_null() {
            DrawIconEx(dc, x0 + s(12), y0 + (tb - isz) / 2, icon, isz, isz, 0, std::ptr::null_mut(), DI_NORMAL);
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        SetBkMode(dc, TRANSPARENT as i32);
        let tf = CreateFontW(-s(13), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide(ui_face()).as_ptr());
        let old = SelectObject(dc, tf as _);
        SetTextColor(dc, p.text);
        let mut tr = RECT { left: x0 + s(38), top: y0, right: x0 + bw - s(150), bottom: y0 + tb };
        DrawTextW(dc, buf.as_ptr(), n as i32, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        // the caption buttons: minimise, maximise / restore, close
        let gf = CreateFontW(-s(10), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(icon_face()).as_ptr());
        let (bs, bn) = buttons(bw, dpi, flags(h));
        let hot = hot_of(h);
        for &(k, l, r) in &bs[..bn] {
            let rect = RECT { left: x0 + l, top: y0, right: x0 + r, bottom: y0 + tb };
            let (back, ink) = if k == 3 {
                if hot == 3 { (Some(rgb(196, 43, 28)), rgb(255, 255, 255)) } else { (None, p.text) }
            } else if hot == k {
                (Some(mix(if glass { p.bg } else { cap }, p.text, if glass { 0.14 } else { 0.10 })), p.text)
            } else {
                (None, p.text)
            };
            if let Some(c) = back {
                let hb = CreateSolidBrush(c);
                FillRect(dc, &rect, hb);
                DeleteObject(hb);
            }
            SelectObject(dc, gf as _);
            SetTextColor(dc, ink);
            let glyph: &str = match k {
                1 => "\u{E921}",
                2 => if IsZoomed(h) != 0 { "\u{E923}" } else { "\u{E922}" },
                _ => "\u{E8BB}",
            };
            let g: Vec<u16> = glyph.encode_utf16().collect();
            let mut gr = rect;
            DrawTextW(dc, g.as_ptr(), g.len() as i32, &mut gr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        SelectObject(dc, old);
        DeleteObject(gf as _);
        DeleteObject(tf as _);
        ReleaseDC(h, dc);
    }
}

/// Forces the frame to be measured again (e.g. after the row's height changed) and repaints the bar.
pub fn relayout(hwnd: HWND) {
    unsafe {
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// Gives the window the WinRust title bar. Call it right after `CreateWindowExW`; a window without `WS_CAPTION`
/// (a toast, a layered popup) is left alone.
pub fn hook(hwnd: HWND) {
    hook_row(hwnd, None);
}

/// As `hook`, and the window gets a row drawn under the bar (see `Row`).
pub fn hook_row(hwnd: HWND, row: Option<&'static Row>) {
    unsafe {
        let s = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if s & WS_CAPTION != WS_CAPTION {
            return;
        }
        if SetWindowSubclass(hwnd, Some(bar_proc), SUBCLASS_ID, 0) == 0 {
            return;
        }
        ROWS.with_borrow_mut(|v| {
            v.retain(|e| e.0 != hwnd as isize);
            if let Some(r) = row {
                v.push((hwnd as isize, r));
            }
        });
        // the client edge was computed before the hook: ask for it again, now through our WM_NCCALCSIZE
        relayout(hwnd);
    }
}

unsafe extern "system" fn bar_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        match m {
            WM_NCCALCSIZE if wp != 0 => {
                DefSubclassProc(h, m, wp, lp);
                let p = &mut *(lp as *mut NCCALCSIZE_PARAMS);
                // the bar and the row under it push the client edge down; the window's own scrollbars keep their strip
                // right of / below the client area
                let tb = height(h) + row_h(h);
                let (v, hz) = scrollbars(h, dpi(h));
                if IsZoomed(h) != 0 {
                    // the bar sits at the top of the work area; the client is the work area below it
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = size_of::<MONITORINFO>() as u32;
                    let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                    if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
                        p.rgrc[0] = RECT { left: mi.rcWork.left, top: mi.rcWork.top + tb, right: mi.rcWork.right - v, bottom: mi.rcWork.bottom - hz };
                    }
                } else if IsIconic(h) == 0 {
                    // restored: the client is the whole window below the bar, edge to edge (the corners stay round)
                    p.rgrc[0] = RECT { left: p.rgrc[1].left, top: p.rgrc[1].top + tb, right: p.rgrc[1].right - v, bottom: p.rgrc[1].bottom - hz };
                }
                0
            }
            WM_NCPAINT => {
                // Windows' caption is never drawn: the bar is painted here. A window's own scrollbars are non-client:
                // the window proc paints those first (the bar covers the native caption it draws under it)
                let (v, hz) = scrollbars(h, dpi(h));
                if v > 0 || hz > 0 {
                    DefSubclassProc(h, m, wp, lp);
                }
                paint(h);
                0
            }
            WM_NCACTIVATE => {
                let r = DefSubclassProc(h, m, wp, lp);
                paint(h);
                r
            }
            WM_NCHITTEST => {
                let (sx, sy) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                let mut wr: RECT = std::mem::zeroed();
                GetWindowRect(h, &mut wr);
                let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
                let (x, y) = (sx - wr.left, sy - wr.top);
                let d = dpi(h);
                let tb = sp(TB_H, d);
                let (x0, y0, bw) = geom(h, &wr);
                let rh = row_h(h);
                // the window's own scrollbar strips (non-client, drawn by the window proc): its hit test answers them
                let (v, hz) = scrollbars(h, d);
                if (v > 0 && x >= ww - v && y >= y0 + tb + rh) || (hz > 0 && y >= wh - hz && x < ww - v) {
                    return DefSubclassProc(h, m, wp, lp);
                }
                let mut out: LRESULT = -1;
                let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
                if IsZoomed(h) == 0 && style & WS_THICKFRAME != 0 {
                    // the resize edges and corners, as on any resizable window
                    let b = GetSystemMetrics(SM_CXFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                    let (l, r, t, bt) = (x < b, x >= ww - b, y < b, y >= wh - b);
                    out = if l && t {
                        HTTOPLEFT as LRESULT
                    } else if r && t {
                        HTTOPRIGHT as LRESULT
                    } else if l && bt {
                        HTBOTTOMLEFT as LRESULT
                    } else if r && bt {
                        HTBOTTOMRIGHT as LRESULT
                    } else if l {
                        HTLEFT as LRESULT
                    } else if r {
                        HTRIGHT as LRESULT
                    } else if t {
                        HTTOP as LRESULT
                    } else if bt {
                        HTBOTTOM as LRESULT
                    } else {
                        -1
                    };
                }
                let mut hot = 0;
                if out == -1 {
                    let bx = x - x0;
                    if bx >= 0 && bx < bw && y >= 0 && y < tb + rh {
                        if y < tb {
                            hot = hit(bx, y, bw, d, flags(h));
                            out = if hot != 0 { HTCLIENT as LRESULT } else { HTCAPTION as LRESULT };
                        } else {
                            // the app's row under the bar
                            out = HTCLIENT as LRESULT;
                            if let Some(row) = row_of(h) {
                                (row.hover)(h, bx, y - tb);
                            }
                        }
                    } else if let Some(row) = row_of(h) {
                        (row.hover)(h, -1, -1);
                    }
                }
                hover(h, hot);
                if out == -1 { DefSubclassProc(h, m, wp, lp) } else { out }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                // a button's click arrives as a client click in the bar (client y is negative there)
                let (cx, cy) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                let tb = height(h);
                let rh = row_h(h);
                if cy < 0 && cy >= -(tb + rh) {
                    if cy >= -rh {
                        // the row under the bar
                        if m == WM_LBUTTONDOWN {
                            if let Some(row) = row_of(h) {
                                (row.click)(h, cx, cy);
                            }
                        }
                    } else if m == WM_LBUTTONDOWN {
                        let mut cr: RECT = std::mem::zeroed();
                        GetClientRect(h, &mut cr);
                        let cmd = match hit(cx, cy + tb + rh, cr.right, dpi(h), flags(h)) {
                            1 => SC_MINIMIZE,
                            2 => if IsZoomed(h) != 0 { SC_RESTORE } else { SC_MAXIMIZE },
                            3 => SC_CLOSE,
                            _ => 0,
                        };
                        if cmd != 0 {
                            PostMessageW(h, 0x0112 /* WM_SYSCOMMAND */, cmd as usize, 0);
                        }
                    }
                    0
                } else {
                    DefSubclassProc(h, m, wp, lp)
                }
            }
            WM_LBUTTONUP => {
                let cy = ((lp >> 16) & 0xFFFF) as i16 as i32;
                let tb = height(h) + row_h(h);
                if cy < 0 && cy >= -tb { 0 } else { DefSubclassProc(h, m, wp, lp) }
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                hover(h, 0);
                DefSubclassProc(h, m, wp, lp)
            }
            WM_THEMECHANGED => {
                let r = DefSubclassProc(h, m, wp, lp);
                paint(h);
                r
            }
            WM_NCDESTROY => {
                HOT.with_borrow_mut(|v| v.retain(|e| e.0 != h as isize));
                ROWS.with_borrow_mut(|v| v.retain(|e| e.0 != h as isize));
                RemoveWindowSubclass(h, Some(bar_proc), SUBCLASS_ID);
                DefSubclassProc(h, m, wp, lp)
            }
            _ if m == msg() => {
                let r = DefSubclassProc(h, m, wp, lp);
                paint(h);
                r
            }
            _ => DefSubclassProc(h, m, wp, lp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_sit_at_the_right_edge() {
        let (b, n) = buttons(900, 96, F_MIN | F_MAX | F_CLOSE);
        assert_eq!(n, 3);
        assert_eq!(&b[..n], &[(3, 854, 900), (2, 808, 854), (1, 762, 808)]);
        // a dialog has only close
        let (b, n) = buttons(420, 96, F_CLOSE);
        assert_eq!(&b[..n], &[(3, 374, 420)]);
        // 150 %: 46 logical px = 69 device px
        let (b, n) = buttons(1350, 144, F_MIN | F_MAX | F_CLOSE);
        assert_eq!(&b[..n], &[(3, 1281, 1350), (2, 1212, 1281), (1, 1143, 1212)]);
    }

    #[test]
    fn hit_finds_the_button_only_in_the_bar() {
        assert_eq!(hit(870, 10, 900, 96, F_MIN | F_MAX | F_CLOSE), 3);
        assert_eq!(hit(820, 10, 900, 96, F_MIN | F_MAX | F_CLOSE), 2);
        assert_eq!(hit(780, 10, 900, 96, F_MIN | F_MAX | F_CLOSE), 1);
        assert_eq!(hit(760, 10, 900, 96, F_MIN | F_MAX | F_CLOSE), 0); // just left of minimise
        assert_eq!(hit(854, 10, 900, 96, F_MIN | F_MAX | F_CLOSE), 3);
        assert_eq!(hit(808, 10, 900, 96, F_MIN | F_MAX | F_CLOSE), 2);
        assert_eq!(hit(780, 36, 900, 96, F_MIN | F_MAX | F_CLOSE), 0); // below the bar
        assert_eq!(hit(780, -1, 900, 96, F_MIN | F_MAX | F_CLOSE), 0);
        // 150 %: the bar is 54 px high
        assert_eq!(hit(1300, 53, 1350, 144, F_MIN | F_MAX | F_CLOSE), 3);
        assert_eq!(hit(1300, 54, 1350, 144, F_MIN | F_MAX | F_CLOSE), 0);
        assert_eq!(hit(1200, 20, 1350, 144, F_MIN | F_MAX | F_CLOSE), 1);
        // a dialog without maximise has no maximise button
        assert_eq!(hit(395, 10, 420, 96, F_CLOSE), 3);
        assert_eq!(hit(300, 10, 420, 96, F_CLOSE), 0);
    }
}
