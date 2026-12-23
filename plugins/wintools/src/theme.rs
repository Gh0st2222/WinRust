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
    static BARS: RefCell<Vec<(isize, isize)>> = const { RefCell::new(Vec::new()) }; // window -> its menu (drawn in the row under the title bar)
    static ROWHOT: RefCell<Vec<(isize, i32)>> = const { RefCell::new(Vec::new()) }; // window -> the menu row item under the pointer
    static ROWON: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) }; // windows whose menu row has the keyboard
}

/// The menu row under the title bar (owned by the title bar module, which measures and paints the strip).
static ROW: winrust_common::titlebar::Row = winrust_common::titlebar::Row { height: row_height, paint: row_paint, hover: row_hover, click: row_click };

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
    // the WinRust title bar in the window's top strip, with the menu row under it (toasts and other caption-less popups are left alone)
    winrust_common::titlebar::hook_row(main, Some(&ROW));
}

// ---- the menu row under the title bar ----
// Windows' own menu bar takes Windows' caption metrics and colours, so it cannot sit under our title bar. The
// owner-drawn menus are the same; only the bar is painted here, as a row of the title bar, and a click drops the
// popup menu down from the item.

const ROW_H: i32 = 30; // logical px

fn bar_of(h: HWND) -> HMENU {
    BARS.with_borrow(|v| v.iter().find(|e| e.0 == h as isize).map_or(null_mut(), |e| e.1 as HMENU))
}

/// Takes the window's menu bar for the row under the title bar (instead of `SetMenu`).
pub fn set_menu(h: HWND, bar: HMENU) {
    menu_bg(bar);
    BARS.with_borrow_mut(|v| {
        v.retain(|e| e.0 != h as isize);
        v.push((h as isize, bar as isize));
    });
    winrust_common::titlebar::relayout(h);
    winrust_common::titlebar::repaint(h);
}

/// The window's menu bar (as given to `set_menu`).
pub fn menu_of(h: HWND) -> HMENU {
    bar_of(h)
}

/// Takes the row away again (a tool that opens its menus from its own buttons).
pub fn clear_menu(h: HWND) {
    BARS.with_borrow_mut(|v| v.retain(|e| e.0 != h as isize));
    winrust_common::titlebar::relayout(h);
    winrust_common::titlebar::repaint(h);
}

fn row_height(h: HWND) -> i32 {
    if bar_of(h).is_null() { 0 } else { px(ROW_H) }
}

struct RowItem {
    pos: i32,  // menu position
    idx: usize, // label index
    x: i32,
    w: i32,
    name: String,
}

/// The items of the row from the left: label text, offset and width in device pixels.
fn row_items(h: HWND, dc: HDC) -> Vec<RowItem> {
    let bar = bar_of(h);
    let mut out = Vec::new();
    if bar.is_null() || dc.is_null() {
        return out;
    }
    unsafe {
        let old = SelectObject(dc, ui_font());
        let mut x = px(6);
        for pos in 0..GetMenuItemCount(bar) {
            let mut mi: MENUITEMINFOW = std::mem::zeroed();
            mi.cbSize = size_of::<MENUITEMINFOW>() as u32;
            mi.fMask = MIIM_DATA;
            if GetMenuItemInfoW(bar, pos as u32, 1, &mut mi) == 0 {
                continue;
            }
            let label = MENU.with_borrow(|m| m.get(mi.dwItemData).cloned().unwrap_or_default());
            let name = label.split('\t').next().unwrap_or("").to_string();
            let (cx, _) = winrust_common::dwrite::measure_text(dc, &name, 0, DT_SINGLELINE | DT_NOPREFIX);
            let w = cx + px(22);
            out.push(RowItem { pos, idx: mi.dwItemData, x, w, name });
            x += w;
        }
        SelectObject(dc, old);
    }
    out
}

fn row_paint(h: HWND, dc: HDC, r: RECT) {
    let p = pal();
    let items = row_items(h, dc);
    let hot = ROWHOT.with_borrow(|v| v.iter().find(|e| e.0 == h as isize).map_or(-1, |e| e.1));
    unsafe {
        let old = SelectObject(dc, ui_font());
        for it in &items {
            let rc = RECT { left: r.left + it.x, top: r.top, right: r.left + it.x + it.w, bottom: r.bottom };
            if it.idx as i32 == hot {
                fill(dc, &rc, p.hover);
            }
            label(dc, &it.name, RECT { left: rc.left + px(11), ..rc }, p.text, DT_LEFT);
        }
        SelectObject(dc, old);
    }
}

fn row_hover(h: HWND, x: i32, y: i32) {
    let _ = y;
    let idx = if x < 0 {
        -1
    } else {
        let dc = unsafe { GetDC(h) };
        let items = row_items(h, dc);
        unsafe { ReleaseDC(h, dc) };
        items.iter().find(|it| x >= it.x && x < it.x + it.w).map_or(-1, |it| it.idx as i32)
    };
    row_set_hot(h, idx);
}

/// Puts the row's highlight on label `idx` (-1 none); repaints the row when it changed.
fn row_set_hot(h: HWND, idx: i32) {
    let changed = ROWHOT.with_borrow_mut(|v| {
        if let Some(e) = v.iter_mut().find(|e| e.0 == h as isize) {
            let was = e.1;
            e.1 = idx;
            was != idx
        } else {
            if idx >= 0 {
                v.push((h as isize, idx));
            }
            idx >= 0
        }
    });
    if changed {
        winrust_common::titlebar::repaint(h);
    }
}

/// Drops the item's popup menu down at screen point `(sx, sy)` and sends the picked command to `h`.
fn row_open(h: HWND, it: &RowItem, sx: i32, sy: i32) {
    let sub = unsafe { GetSubMenu(bar_of(h), it.pos) };
    if sub.is_null() {
        return;
    }
    let cmd = unsafe { TrackPopupMenu(sub, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD, sx, sy, 0, h, null()) };
    if cmd != 0 {
        unsafe { PostMessageW(h, WM_COMMAND, cmd as usize, 0) };
    }
}

fn row_click(h: HWND, x: i32, _cy: i32) {
    let dc = unsafe { GetDC(h) };
    let items = row_items(h, dc);
    unsafe { ReleaseDC(h, dc) };
    let Some(it) = items.iter().find(|it| x >= it.x && x < it.x + it.w) else { return };
    // the popup drops from the item's left edge at the bottom of the row (the client origin is the row's bottom edge)
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { ClientToScreen(h, &mut pt) };
    menu_off(h);
    row_open(h, it, pt.x + it.x, pt.y);
    winrust_common::titlebar::repaint(h);
}

// ---- the keyboard on the menu row ----
// F10 or Alt gives the row the keyboard, as a native menu bar does: Left / Right move over the items, Down, Enter or
// Space opens the highlighted item's popup (which then takes its own arrow keys and Enter), Esc or Alt leaves. The
// menu labels carry no access keys, so there are no Alt+letter shortcuts to press.

/// Leaves the keyboard's menu mode on `h`.
fn menu_off(h: HWND) {
    let had = ROWON.with_borrow_mut(|v| {
        let had = v.contains(&(h as isize));
        v.retain(|e| *e != h as isize);
        had
    });
    if had {
        row_set_hot(h, -1);
    }
}

fn row_on(h: HWND) {
    ROWON.with_borrow_mut(|v| {
        if !v.contains(&(h as isize)) {
            v.push(h as isize);
        }
    });
}

fn row_dc<T>(h: HWND, f: impl FnOnce(&[RowItem]) -> T) -> T {
    let dc = unsafe { GetDC(h) };
    let items = row_items(h, dc);
    unsafe { ReleaseDC(h, dc) };
    f(&items)
}

/// Gives the row the keyboard and highlights its first item.
fn menu_on(h: HWND) {
    let first = row_dc(h, |it| it.first().map(|i| i.idx as i32));
    if let Some(idx) = first {
        row_on(h);
        row_set_hot(h, idx);
    }
}

/// Moves the highlight `dir` items along, wrapping at the ends.
fn row_step(h: HWND, dir: i32) {
    let cur = ROWHOT.with_borrow(|v| v.iter().find(|e| e.0 == h as isize).map_or(-1, |e| e.1));
    let next = row_dc(h, |it| {
        let n = it.len() as i32;
        if n == 0 {
            return -1;
        }
        match it.iter().position(|i| i.idx as i32 == cur) {
            Some(p) => it[(p as i32 + dir).rem_euclid(n) as usize].idx as i32,
            None => it[0].idx as i32,
        }
    });
    if next >= 0 {
        row_set_hot(h, next);
    }
}

/// Opens the highlighted item's popup below the row.
fn row_pick(h: HWND) {
    let cur = ROWHOT.with_borrow(|v| v.iter().find(|e| e.0 == h as isize).map_or(-1, |e| e.1));
    let it = row_dc(h, |it| it.iter().find(|i| i.idx as i32 == cur).map(|i| (i.pos, i.x)));
    let Some((pos, x)) = it else { return };
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { ClientToScreen(h, &mut pt) };
    let it = RowItem { pos, idx: 0, x, w: 0, name: String::new() };
    menu_off(h);
    row_open(h, &it, pt.x + x, pt.y);
    winrust_common::titlebar::repaint(h);
}

/// The keyboard for the menu row, called from the message pump before a key is translated or sent on. `h` is the
/// message's window (a child control may hold the focus: the row belongs to the top-level window). True when the
/// key was used here.
pub fn menu_key(h: HWND, m: &MSG) -> bool {
    let top = unsafe { GetAncestor(h, GA_ROOT) };
    if top.is_null() || bar_of(top).is_null() {
        return false;
    }
    let vk = m.wParam as u16;
    let on = ROWON.with_borrow(|v| v.contains(&(top as isize)));
    let alt = m.lParam & (1 << 29) != 0; // the context bit: Alt was held for this key
    match m.message {
        WM_SYSKEYDOWN if vk == VK_MENU || (vk == VK_F10 && !alt) => {
            if on {
                menu_off(top);
            } else {
                menu_on(top);
            }
            true
        }
        WM_SYSKEYUP if vk == VK_MENU => on, // the Alt release that belongs to the press which opened the row
        WM_KEYDOWN | WM_SYSKEYDOWN if on => match vk {
            VK_LEFT => {
                row_step(top, -1);
                true
            }
            VK_RIGHT => {
                row_step(top, 1);
                true
            }
            VK_DOWN | VK_RETURN | VK_SPACE | VK_UP => {
                row_pick(top);
                true
            }
            VK_ESCAPE => {
                menu_off(top);
                true
            }
            _ => {
                menu_off(top);
                false
            }
        },
        WM_KEYUP | WM_SYSKEYUP if on => true,
        _ => false,
    }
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
    let bar = bar_of(main);
    if !bar.is_null() {
        menu_bg(bar);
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
            WM_ACTIVATE if (wp & 0xffff) as u32 == 0 => {
                menu_off(h);
                winrust_common::glass::refresh(h);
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
            WM_NCDESTROY => {
                BARS.with_borrow_mut(|v| v.retain(|e| e.0 != h as isize));
                ROWHOT.with_borrow_mut(|v| v.retain(|e| e.0 != h as isize));
                ROWON.with_borrow_mut(|v| v.retain(|e| *e != h as isize));
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}
