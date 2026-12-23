//! Paints every window in the style picked in the bar's menu (common::style), live. One subclass per top-level window,
//! so the tools themselves know nothing about colours. Message boxes and file dialogs are Windows' own and stay so.
use crate::{draw, gui::*};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Graphics::{Gdi::*},
    UI::Shell::{DefSubclassProc, SetWindowSubclass},
};
use winrust_common::style::{self, pal};

thread_local! {
    static BG: Cell<(u32, isize)> = const { Cell::new((0, 0)) };
    static FONT: Cell<isize> = const { Cell::new(0) };
    static MENU: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; // labels of the owner-drawn menu items
}

/// The interface face of the current style (for hand-painted text drawn with draw::Font).
pub fn ui_face() -> &'static str {
    style::ui_face()
}

/// The interface font of the current style.
pub fn ui_font() -> HFONT {
    FONT.with(|f| {
        if f.get() == 0 {
            f.set(font(style::ui_face(), 9) as isize);
        }
        f.get() as HFONT
    })
}

/// One brush for the colour in use. Menus keep the handle, so it is replaced only when the colour changes:
/// the old one is not deleted (a handful per style switch), another window may still paint with it.
fn brush() -> HBRUSH {
    let colour = pal().bg;
    let (made_for, brush) = BG.get();
    if brush != 0 && made_for == colour {
        return brush as HBRUSH;
    }
    let brush = unsafe { CreateSolidBrush(colour) };
    BG.set((colour, brush as isize));
    brush
}

/// The darker band behind notepad's tabs; the title bar takes it too.
pub fn strip() -> u32 {
    let p = pal();
    crate::anim::mix(p.bg, 0, if style::style().light() { 0.06 } else { 0.3 })
}

/// Popup menus opened by hand get the window colour behind their items.
pub fn menu_bg(m: HMENU) {
    let mut mi: MENUINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = size_of::<MENUINFO>() as u32;
    mi.fMask = MIM_BACKGROUND | MIM_APPLYTOSUBMENUS;
    mi.hbrBack = brush();
    unsafe { SetMenuInfo(m, &mi) };
}

fn fill(dc: HDC, r: &RECT, colour: u32) {
    unsafe {
        let b = CreateSolidBrush(colour);
        FillRect(dc, r, b);
        DeleteObject(b);
    }
}

fn label(dc: HDC, s: &str, r: RECT, colour: u32, format: u32) {
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        winrust_common::dwrite::draw_text(dc, s, r, colour, format | DT_SINGLELINE | DT_VCENTER);
    }
}

/// Opts the process into the dark classic controls (uxtheme!SetPreferredAppMode, an undocumented export that
/// dark Win32 apps use). Without it the DarkMode_* theme names below fall back to the light theme: the controls
/// keep a dark interior from WM_CTLCOLOR but draw white scrollbars and light borders. Call before the first window
/// is created; `light` picks the light variant again for the light styles.
pub fn preferred_mode(light: bool) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe {
        let m = GetModuleHandleW(w("uxtheme.dll").as_ptr());
        if m.is_null() {
            return;
        }
        // ordinals: 135 SetPreferredAppMode (1 allow dark, 2 force dark, 3 force light), 136 FlushMenuThemes
        if let Some(set) = GetProcAddress(m, 135 as *const u8) {
            let f: unsafe extern "system" fn(u32) -> u32 = std::mem::transmute(set);
            f(if light { 3 } else { 2 });
        }
        if let Some(flush) = GetProcAddress(m, 136 as *const u8) {
            let f: unsafe extern "system" fn() = std::mem::transmute(flush);
            f();
        }
    }
}

/// Call once the controls exist.
pub fn attach(main: HWND) {
    hook(main);
    apply(main);
}

/// Before a menu is set: Windows measures its items right away.
pub fn hook(main: HWND) {
    unsafe { SetWindowSubclass(main, Some(window_proc), 1, 0) };
}

pub fn add_menu_label(s: &str) -> usize {
    MENU.with_borrow_mut(|m| {
        m.push(s.to_string());
        m.len() - 1
    })
}

/// RichEdit takes its colours through messages of its own.
pub fn colour(edit: HWND) {
    use crate::richedit::*;
    let p = pal();
    send(edit, EM_SETBKGNDCOLOR, 0, p.bg as isize);
    let mut f: CHARFORMATW = unsafe { std::mem::zeroed() };
    f.cbSize = size_of::<CHARFORMATW>() as u32;
    f.dwMask = CFM_COLOR;
    f.crTextColor = p.text;
    let dirty = send(edit, EM_GETMODIFY, 0, 0);
    for scope in [SCF_DEFAULT, SCF_ALL] {
        send(edit, EM_SETCHARFORMAT, scope as usize, &f as *const _ as isize);
    }
    send(edit, EM_SETMODIFY, dirty as usize, 0);
}

/// uxtheme ordinal 133: marks one window as dark-mode capable so SetWindowTheme's DarkMode_* names take effect.
unsafe fn allow_dark(h: HWND) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let m = unsafe { GetModuleHandleW(w("uxtheme.dll").as_ptr()) };
    if m.is_null() {
        return;
    }
    if let Some(f) = unsafe { GetProcAddress(m, 133 as *const u8) } {
        let f: unsafe extern "system" fn(HWND, i32) -> i32 = unsafe { std::mem::transmute(f) };
        unsafe { f(h, 1) };
    }
}

/// A control's client edge (WS_EX_CLIENTEDGE) is drawn by Windows in its light system colours in every theme, and a
/// dark theme does not touch it. After the control has painted its own frame and scrollbars, the outer edge is
/// covered with the style's hairline; the scrollbars inside it stay as the control drew them.
unsafe extern "system" fn child_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    let r = unsafe { DefSubclassProc(h, msg, wp, lp) };
    if msg == WM_NCPAINT || msg == WM_NCACTIVATE {
        let line = pal().line;
        unsafe {
            let mut wr: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut wr);
            let (w, ht) = (wr.right - wr.left, wr.bottom - wr.top);
            let (ex, ey) = (GetSystemMetrics(SM_CXEDGE).max(1), GetSystemMetrics(SM_CYEDGE).max(1));
            let dc = GetWindowDC(h);
            if !dc.is_null() && w > 2 * ex && ht > 2 * ey {
                for edge in [
                    RECT { left: 0, top: 0, right: w, bottom: ey },
                    RECT { left: 0, top: ht - ey, right: w, bottom: ht },
                    RECT { left: 0, top: ey, right: ex, bottom: ht - ey },
                    RECT { left: w - ex, top: ey, right: w, bottom: ht - ey },
                ] {
                    fill(dc, &edge, line);
                }
                ReleaseDC(h, dc);
            }
        }
    }
    r
}

unsafe extern "system" fn style_child(h: HWND, _: LPARAM) -> i32 {
    let p = pal();
    unsafe { allow_dark(h) };
    let mut name = [0u16; 64];
    unsafe { GetClassNameW(h, name.as_mut_ptr(), 64) };
    let class = from_w(&name).to_ascii_lowercase();
    let theme = match (class.as_str(), style::style().light()) {
        ("edit" | "combobox", false) => "DarkMode_CFD",
        (_, false) => "DarkMode_Explorer",
        _ => "Explorer",
    };
    unsafe { SetWindowTheme(h, w(theme).as_ptr(), null()) };
    // the client edge Windows draws around a control stays light even in dark mode: the style's hairline goes over it
    if unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_CLIENTEDGE != 0 {
        unsafe { SetWindowSubclass(h, Some(child_proc), 3, 0) };
    }
    match class.as_str() {
        "richedit50w" => colour(h),
        "syslistview32" => {
            send(h, LVM_SETBKCOLOR, 0, p.bg as isize);
            send(h, LVM_SETTEXTBKCOLOR, 0, p.bg as isize);
            send(h, LVM_SETTEXTCOLOR, 0, p.text as isize);
            unsafe { SetWindowSubclass(h, Some(header_proc), 2, 0) };
        }
        "systreeview32" => {
            send(h, TVM_SETBKCOLOR, 0, p.bg as isize);
            send(h, TVM_SETTEXTCOLOR, 0, p.text as isize);
        }
        _ => {}
    }
    1
}

struct Fonts {
    old: isize,
    new: isize,
}

unsafe extern "system" fn swap_font(h: HWND, lp: LPARAM) -> i32 {
    let f = unsafe { &*(lp as *const Fonts) };
    if send(h, WM_GETFONT, 0, 0) == f.old {
        send(h, WM_SETFONT, f.new as usize, 1);
    }
    1
}

/// (Re)colours the window, its title bar, menu and controls.
fn apply(main: HWND) {
    let p = pal();
    unsafe {
        // the frame: dark title bar, corner preference, border and caption colours (the last three are Windows 11 only)
        let caption = if GetPropW(main, w("wr-strip").as_ptr()).is_null() { p.bg } else { strip() };
        // on Oxid the caption takes the accent tint, like every other window
        winrust_common::style::apply_frame(main, Some(style::frame_ink(caption, p.line).0), None);
        allow_dark(main);
        EnumChildWindows(main, Some(style_child), 0);
        let bar = GetMenu(main);
        if !bar.is_null() {
            let mut mi: MENUINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MENUINFO>() as u32;
            mi.fMask = MIM_BACKGROUND | MIM_APPLYTOSUBMENUS;
            mi.hbrBack = brush();
            SetMenuInfo(bar, &mi);
            DrawMenuBar(main);
        }
        RedrawWindow(main, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
    }
}

fn restyle(main: HWND) {
    style::reload();
    preferred_mode(style::style().light());
    let old = FONT.get();
    if old != 0 {
        FONT.set(0);
        let f = Fonts { old, new: ui_font() as isize };
        unsafe {
            EnumChildWindows(main, Some(swap_font), &f as *const Fonts as isize);
            DeleteObject(old as HFONT);
        }
    }
    apply(main);
    crate::gui::apply_icon(main);
}

fn draw_menu(d: &DRAWITEMSTRUCT) {
    let p = pal();
    let text = MENU.with_borrow(|m| m.get(d.itemData).cloned()).unwrap_or_default();
    let hot = d.itemState & (ODS_SELECTED | ODS_HOTLIGHT) != 0;
    fill(d.hDC, &d.rcItem, if hot { p.hover } else { p.bg });
    if text.is_empty() {
        let mid = (d.rcItem.top + d.rcItem.bottom) / 2;
        return fill(d.hDC, &RECT { top: mid, bottom: mid + 1, ..d.rcItem }, p.line);
    }
    let (name, key) = text.split_once('\t').unwrap_or((&text, ""));
    let r = RECT { left: d.rcItem.left + px(8), right: d.rcItem.right - px(8), ..d.rcItem };
    unsafe { SelectObject(d.hDC, ui_font()) };
    label(d.hDC, name, r, p.text, DT_LEFT);
    label(d.hDC, key, r, p.dim, DT_RIGHT);
}

fn measure_menu(h: HWND, m: &mut MEASUREITEMSTRUCT) {
    let text = MENU.with_borrow(|v| v.get(m.itemData).cloned()).unwrap_or_default();
    let expanded = text.replace('\t', "    ");
    let (cx, cy) = unsafe {
        let dc = GetDC(h);
        let old = SelectObject(dc, ui_font());
        let sz = winrust_common::dwrite::measure_text(dc, &expanded, 0, DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        sz
    };
    m.itemWidth = (cx + px(16)) as u32;
    m.itemHeight = if text.is_empty() { px(9) } else { cy + px(8) } as u32;
}

/// Push buttons are drawn whole; other custom-draw notifications are left to the control.
fn draw_button(c: &NMCUSTOMDRAW) -> Option<LRESULT> {
    let mut name = [0u16; 16];
    unsafe { GetClassNameW(c.hdr.hwndFrom, name.as_mut_ptr(), 16) };
    if !from_w(&name).eq_ignore_ascii_case("button") || c.dwDrawStage != CDDS_PREPAINT {
        return None;
    }
    let p = pal();
    let h = c.hdr.hwndFrom;
    let kind = unsafe { GetPropW(h, w("wr-kind").as_ptr()) } as usize;
    let pressed = c.uItemState & CDIS_SELECTED != 0;
    let level = crate::anim::hover(h, c.uItemState & CDIS_HOT != 0);
    let active = !unsafe { GetPropW(h, w("wr-active").as_ptr()) }.is_null();
    let st = style::style();
    let radius = if st.square() { 0 } else { px(if st.flat() { 6 } else { 12 }) };
    let mix = crate::anim::mix;
    let caption = text(h);
    unsafe { SelectObject(c.hdc, send(h, WM_GETFONT, 0, 0) as HFONT) };
    match kind {
        KIND_TAB => {
            let s = strip();
            fill(c.hdc, &c.rc, s);
            // the active tab runs on into the window below it
            if active {
                draw::round(c.hdc, &RECT { bottom: c.rc.bottom + radius, ..c.rc }, radius, p.bg, None);
            } else if level > 0.0 {
                draw::round(c.hdc, &RECT { bottom: c.rc.bottom - px(4), ..c.rc }, radius, mix(s, p.bg, level * 0.8), None);
            }
            let ink = if active { p.text } else { mix(p.dim, p.text, level) };
            label(c.hdc, &caption, RECT { left: c.rc.left + px(12), right: c.rc.right - px(30), ..c.rc }, ink, DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS);
            if active || level > 0.0 {
                draw::glyph(c.hdc, "\u{E8BB}", RECT { left: c.rc.right - px(30), right: c.rc.right - px(8), ..c.rc }, p.dim, 7);
            }
        }
        KIND_FLAT | KIND_FLAT_STRIP => {
            let base = if kind == KIND_FLAT_STRIP { strip() } else { p.bg };
            fill(c.hdc, &c.rc, base);
            let t = if pressed { 1.0 } else { level };
            if t > 0.0 {
                draw::round(c.hdc, &c.rc, radius, mix(base, p.hover, t), None);
            }
            label(c.hdc, &caption, c.rc, p.text, DT_CENTER | DT_NOPREFIX);
        }
        KIND_ACCENT => {
            fill(c.hdc, &c.rc, p.bg);
            let ink = draw::on(p.accent);
            draw::round(c.hdc, &c.rc, radius, mix(p.accent, ink, if pressed { 0.25 } else { level * 0.14 }), None);
            label(c.hdc, &caption, c.rc, ink, DT_CENTER | DT_NOPREFIX);
        }
        _ => {
            let border = if c.uItemState & CDIS_FOCUS != 0 { p.accent } else { p.line };
            let back = if pressed { p.active } else { mix(p.bg, p.active, level) };
            let border = if level > 0.0 { mix(border, p.accent, level * 0.6) } else { border };
            fill(c.hdc, &c.rc, p.bg);
            draw::round(c.hdc, &c.rc, radius, back, Some(border));
            label(c.hdc, &caption, c.rc, p.text, DT_CENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
            if active {
                fill(c.hdc, &RECT { left: c.rc.left + px(8), right: c.rc.right - px(8), top: c.rc.bottom - px(3), bottom: c.rc.bottom - px(1) }, p.accent);
            }
        }
    }
    Some(CDRF_SKIPDEFAULT as LRESULT)
}

/// On the list view: its header reports custom draw to the list, not to the main window.
unsafe extern "system" fn header_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_NOTIFY && unsafe { (*(lp as *const NMHDR)).code } == NM_CUSTOMDRAW {
        let c = unsafe { &*(lp as *const NMCUSTOMDRAW) };
        match c.dwDrawStage {
            CDDS_PREPAINT => {
                return (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as LRESULT;
            }
            // the header paints its own background right of the last column: cover it afterwards
            CDDS_POSTPAINT => {
                let mut r = c.rc;
                unsafe { GetClientRect(c.hdr.hwndFrom, &mut r) };
                for i in 0..send(c.hdr.hwndFrom, HDM_GETITEMCOUNT, 0, 0) {
                    let mut item: RECT = unsafe { std::mem::zeroed() };
                    send(c.hdr.hwndFrom, HDM_GETITEMRECT, i as usize, &mut item as *mut _ as isize);
                    r.left = r.left.max(item.right);
                }
                if r.left < r.right {
                    fill(c.hdc, &r, pal().bg);
                }
            }
            CDDS_ITEMPREPAINT => {
                let p = pal();
                let mut b = [0u16; 128];
                let mut it: HDITEMW = unsafe { std::mem::zeroed() };
                it.mask = HDI_TEXT;
                it.pszText = b.as_mut_ptr();
                it.cchTextMax = 128;
                send(c.hdr.hwndFrom, HDM_GETITEMW, c.dwItemSpec, &mut it as *mut _ as isize);
                fill(c.hdc, &c.rc, p.bg);
                fill(c.hdc, &RECT { left: c.rc.right - 1, ..c.rc }, p.line);
                fill(c.hdc, &RECT { top: c.rc.bottom - 1, ..c.rc }, p.line);
                label(c.hdc, &from_w(&b), RECT { left: c.rc.left + px(6), ..c.rc }, p.dim, DT_LEFT | DT_END_ELLIPSIS);
                return CDRF_SKIPDEFAULT as LRESULT;
            }
            _ => {}
        }
    }
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

unsafe extern "system" fn window_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == style::msg() {
        restyle(h);
        return 0;
    }
    unsafe {
        match msg {
            WM_ERASEBKGND => {
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(h, &mut r);
                if style::style().glass() {
                    // Oxid: the frosted desktop behind the window is the background
                    winrust_common::glass::paint(h, wp as HDC, r);
                } else {
                    FillRect(wp as HDC, &r, brush());
                }
                return 1;
            }
            WM_ACTIVATE | WM_MOVE | WM_SIZE => {
                winrust_common::glass::refresh(h);
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
                SetTextColor(wp as HDC, pal().text);
                SetBkColor(wp as HDC, pal().bg);
                return brush() as LRESULT;
            }
            WM_MEASUREITEM if (*(lp as *const MEASUREITEMSTRUCT)).CtlType == ODT_MENU => {
                measure_menu(h, &mut *(lp as *mut MEASUREITEMSTRUCT));
                return 1;
            }
            WM_DRAWITEM if (*(lp as *const DRAWITEMSTRUCT)).CtlType == ODT_MENU => {
                draw_menu(&*(lp as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_NOTIFY if (*(lp as *const NMHDR)).code == NM_CUSTOMDRAW => {
                if let Some(r) = draw_button(&*(lp as *const NMCUSTOMDRAW)) {
                    return r;
                }
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}
