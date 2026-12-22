//! Win7-style Start menu and tools dropdown: geometry and painting.
//! Left column: pinned apps + programs (search box at the bottom).
//! Right column: system links, the split shut-down button (power menu on its arrow) and the footer hint.
//! Tools dropdown: a narrow horizontal strip of tool icons above the bar (Search, Task View, Recycle Bin, gear).
//!
//! The geometry functions return physical pixels of the flyout window. Their `w` and `h` arguments are the panel's
//! logical size from `size(Kind::Start)`; each vertical position that depends on the panel height uses `h`, so
//! the search box, the links and the shut-down button stay inside the panel at any height and DPI scale.

use super::*;
use crate::mac::draw_icon;
use winrust_common::style::Pal;

/// The panel's width in logical px: wide enough for two columns plus margins.
pub(crate) const WIN7_W: i32 = 584;
/// The shortest panel height in logical px. `start_h()` does not go under it while the room allows it.
pub(crate) const WIN7_MIN_H: i32 = 320;
/// The tallest panel height in logical px.
pub(crate) const WIN7_MAX_H: i32 = 560;

/// Left column width: pinned + programs.
const LEFT_W: i32 = 300;
/// Gap between the two columns.
const GAP: i32 = 12;
/// Margins around the panel.
const MARGIN: i32 = 24;
/// Top margin inside the columns.
pub(crate) const TOP_MARGIN: i32 = 20;
/// Height of one row in the left column (pinned item or program row).
pub(crate) const ROW_H: i32 = 40;
/// Height of the search box at the bottom of the left column.
const SEARCH_H: i32 = 40;
/// Gap between the list area and the search box.
const SEARCH_GAP: i32 = 8;
/// Footer strip at the bottom of the panel (hint text).
const FOOTER_H: i32 = 30;
const FOOTER_PAD: i32 = 6;
/// Height of one link row in the right column.
const LINK_H: i32 = 34;
/// Top margin for the links column.
const LINK_TOP: i32 = 20;
/// Height of the shut-down split button at bottom right.
const SHUTDOWN_H: i32 = 44;
/// Width of the arrow part of the shut-down button (opens the power menu).
const SHUTDOWN_ARROW_W: i32 = 30;
/// Power menu popup: width, row height and inner padding (logical px).
const POWER_MENU_W: i32 = 184;
const POWER_ROW_H: i32 = 34;
const POWER_MENU_PAD: i32 = 4;
/// Width of the on-screen-keyboard button at the right end of the search box.
const KEYBOARD_W: i32 = 40;
/// Win7 tools dropdown strip: height, cell width and inner padding (logical px).
const TOOLS_H: i32 = 56;
const TOOL_W: i32 = 46;
const TOOL_PAD: i32 = 6;

/// Logical y of the bottom of the columns' content (above the footer).
fn content_bottom(h: i32) -> i32 { h - FOOTER_H - FOOTER_PAD }

/// Logical y of the bottom of the list area (the search box sits below it).
fn rows_bottom(h: i32) -> i32 { content_bottom(h) - if show_start_search() { SEARCH_H + SEARCH_GAP } else { 0 } }

/// Logical height of the list area: the rows the left column shows at once.
pub(crate) fn rows_avail(h: i32) -> i32 { (rows_bottom(h) - TOP_MARGIN).max(0) }

/// Largest scroll offset in logical px for `rows` rows at the panel height `h`.
pub(crate) fn max_scroll(h: i32, rows: usize) -> i32 { (rows as i32 * ROW_H - rows_avail(h)).max(0) }

/// The right column's x (physical px).
fn right_x() -> i32 { sc(MARGIN + LEFT_W + GAP) }

/// The right column's right edge (physical px).
fn right_edge(w: i32) -> i32 { sc(w - MARGIN) }

/// The row rect for the `i`th item in the left column (scrolled by `sy` logical px).
pub(crate) fn left_row(i: usize, sy: i32) -> RECT {
    let top = sc(TOP_MARGIN) + i as i32 * sc(ROW_H) - sc(sy);
    RECT { left: sc(MARGIN), top, right: sc(MARGIN + LEFT_W), bottom: top + sc(ROW_H) }
}

/// The visible part of a row rect inside the list area, or None when the row is scrolled fully out of view.
pub(crate) fn row_clip(rc: RECT, h: i32) -> Option<RECT> {
    let top = rc.top.max(sc(TOP_MARGIN));
    let bottom = rc.bottom.min(sc(rows_bottom(h)));
    (bottom > top).then_some(RECT { top, bottom, ..rc })
}

/// The x of the divider between the columns (physical px).
fn divider_x() -> i32 { sc(MARGIN + LEFT_W + GAP / 2) }

/// The search box rect at the bottom of the left column, above the footer.
fn search_rect(h: i32) -> RECT {
    let bottom = sc(content_bottom(h));
    RECT { left: sc(MARGIN), top: bottom - sc(SEARCH_H), right: sc(MARGIN + LEFT_W), bottom }
}

/// The on-screen-keyboard glyph button at the right end of the search box.
pub(crate) fn keyboard_rect(h: i32) -> RECT {
    let sr = search_rect(h);
    RECT { left: sr.right - sc(KEYBOARD_W), top: sr.top, right: sr.right, bottom: sr.bottom }
}

/// Size of the Win7 tools dropdown strip (logical px): one cell per enabled tool.
pub(crate) fn tools_size() -> (i32, i32) {
    let n = crate::tools_keys().len().max(1) as i32;
    (TOOL_PAD * 2 + n * TOOL_W, TOOLS_H)
}

/// The rect of tool `i` in the Win7 tools dropdown strip.
pub(crate) fn tool_rect(i: usize) -> RECT {
    let top = sc(TOOL_PAD);
    let left = sc(TOOL_PAD) + i as i32 * sc(TOOL_W);
    RECT { left, top, right: left + sc(TOOL_W), bottom: sc(TOOLS_H - TOOL_PAD) }
}

/// The rect for link `j` in the right column.
pub(crate) fn link_rect(j: usize, w: i32) -> RECT {
    let top = sc(LINK_TOP) + j as i32 * sc(LINK_H);
    RECT { left: right_x(), top, right: right_edge(w), bottom: top + sc(LINK_H) }
}

/// How many links fit in the right column above the shut-down button.
pub(crate) fn link_count(h: i32, total: usize) -> usize {
    let avail = shutdown_rect(WIN7_W, h).top - sc(8) - sc(LINK_TOP);
    ((avail / sc(LINK_H).max(1)).max(0) as usize).min(total)
}

/// The shut-down split button rect at bottom right, above the footer.
fn shutdown_rect(w: i32, h: i32) -> RECT {
    let bottom = sc(content_bottom(h));
    RECT { left: right_x(), top: bottom - sc(SHUTDOWN_H), right: right_edge(w), bottom }
}

/// The main part of the shut-down button (asks before it shuts down).
pub(crate) fn shutdown_main_rect(w: i32, h: i32) -> RECT {
    let rc = shutdown_rect(w, h);
    RECT { right: rc.right - sc(SHUTDOWN_ARROW_W), ..rc }
}

/// The arrow part of the shut-down button (opens the power menu).
pub(crate) fn shutdown_arrow_rect(w: i32, h: i32) -> RECT {
    let rc = shutdown_rect(w, h);
    RECT { left: rc.right - sc(SHUTDOWN_ARROW_W), ..rc }
}

/// The two buttons of the power confirmation: (Cancel, action). They take the shut-down button's place.
pub(crate) fn confirm_rects(w: i32, h: i32) -> (RECT, RECT) {
    let rc = shutdown_rect(w, h);
    let mid = (rc.left + rc.right) / 2;
    let gap = sc(2);
    (RECT { left: rc.left, right: mid - gap, ..rc }, RECT { left: mid + gap, right: rc.right, ..rc })
}

/// The power menu popup rect, right-aligned above the shut-down button, for `n` entries.
pub(crate) fn power_menu_rect(w: i32, h: i32, n: usize) -> RECT {
    let right = right_edge(w);
    let bottom = shutdown_rect(w, h).top - sc(6);
    let height = n as i32 * sc(POWER_ROW_H) + 2 * sc(POWER_MENU_PAD);
    RECT { left: right - sc(POWER_MENU_W), top: bottom - height, right, bottom }
}

/// The rect of entry `i` of the power menu.
pub(crate) fn power_menu_row(menu: RECT, i: usize) -> RECT {
    let left = menu.left + sc(POWER_MENU_PAD);
    let right = menu.right - sc(POWER_MENU_PAD);
    let top = menu.top + sc(POWER_MENU_PAD) + i as i32 * sc(POWER_ROW_H);
    RECT { left, top, right, bottom: top + sc(POWER_ROW_H) }
}

/// How many power-menu entries fit above the shut-down button at height h.
pub(crate) fn power_menu_rows(w: i32, h: i32, total: usize) -> usize {
    let avail = shutdown_rect(w, h).top - sc(6) - sc(TOP_MARGIN) - 2 * sc(POWER_MENU_PAD);
    ((avail / sc(POWER_ROW_H).max(1)).max(0) as usize).min(total)
}

/// The footer strip rect at the bottom of the panel.
fn footer_rect(w: i32, h: i32) -> RECT {
    RECT { left: sc(MARGIN), top: sc(h - FOOTER_H), right: sc(w - MARGIN), bottom: sc(h - FOOTER_PAD) }
}

/// Draw the Win7-style Start menu: two columns on a sleek dark surface.
pub(crate) unsafe fn paint_start_win7(dc: HDC, _k: Kind, w: i32, h: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, _f_semi: HFONT, f_title: HFONT) {
    let over = OVER.get();
    let q = QUERY.with_borrow(|q| q.clone());
    let p = pal();
    let q_empty = q.is_empty();

    // Sleek dark surface: near-black with a faint lift at the top. Square corners where it sits on the bar; the
    // window region clips the screen-side corners.
    let (pw, ph) = (sc(w), sc(h));
    let t = sc(1).max(1);
    fill(dc, RECT { left: 0, top: 0, right: pw, bottom: ph }, p.bg, 0);
    let lift = mix(p.bg, p.text, 0.05);
    let gh = sc(140).min(ph).max(1);
    for y in 0..gh {
        fill(dc, RECT { left: 0, top: y, right: pw, bottom: y + 1 }, mix(lift, p.bg, y as f32 / gh as f32), 0);
    }
    // a quiet border all round, a little lighter than the surface so the edge reads on dark desktops
    let line = mix(p.bg, p.text, 0.12);
    fill(dc, RECT { left: 0, top: 0, right: pw, bottom: t }, line, 0);
    fill(dc, RECT { left: 0, top: ph - t, right: pw, bottom: ph }, line, 0);
    fill(dc, RECT { left: 0, top: 0, right: t, bottom: ph }, line, 0);
    fill(dc, RECT { left: pw - t, top: 0, right: pw, bottom: ph }, line, 0);

    let sy = SCROLL_Y.get();
    // Get filtered list BEFORE locking to avoid reentrant lock deadlock
    let f = crate::fly::filtered();
    let apps = lock_apps();
    let pin_items = lock_pins().items.clone();
    // Pins show in the list only while nothing is typed: a search lists matches alone.
    let pin_n = if q_empty { pin_items.len() } else { 0 };

    // ---- Left column: pinned apps + all programs, clipped to the list area above the search box ----
    let clip = RECT { left: sc(MARGIN - 4), top: sc(TOP_MARGIN), right: sc(MARGIN + LEFT_W + 4), bottom: sc(rows_bottom(h)) };
    let saved = SaveDC(dc);
    IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    SelectObject(dc, f_txt);
    for i in 0..pin_n {
        let Some(rc) = row_clip(left_row(i, sy), h) else { continue };
        let item = &pin_items[i];
        let sel = SEL.get() == i;
        let is_hot = over == Some(Act::PinItem(i));
        draw_row(dc, rc, sel, is_hot, p);
        draw_pinned_item(dc, rc, item, apps.as_ref(), f_txt, f_glyph);
    }
    for i in 0..f.len() {
        let Some(rc) = row_clip(left_row(pin_n + i, sy), h) else { continue };
        let Some(&ai) = f.get(i) else { continue };
        let Some(app) = apps.get(ai) else { continue };
        let sel = SEL.get() == pin_n + i;
        let is_hot = over == Some(Act::App(i));
        draw_row(dc, rc, sel, is_hot, p);
        draw_app_row(dc, rc, app);
    }
    RestoreDC(dc, saved);

    // Divider between the list and the right column.
    let dx = divider_x();
    fill(dc, RECT { left: dx, top: sc(TOP_MARGIN), right: dx + sc(1).max(1), bottom: sc(content_bottom(h)) }, mix(p.bg, p.text, 0.08), 0);

    if show_start_search() {
        // ---- Search box at the bottom of the left column ----
        let sr = search_rect(h);
        let search_hot = over == Some(Act::Keyboard);
        let field_base = mix(p.bg, 0, 0.20);
        panel(dc, sr, field_base, mix(field_base, p.text, 0.14), sc(8));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E721}", RECT { left: sr.left + sc(14), top: sr.top, right: sr.left + sc(40), bottom: sr.bottom }, p.dim, DT_CENTER | DT_VCENTER);
        SelectObject(dc, f_txt);
        let field = RECT { left: sr.left + sc(52), top: sr.top, right: sr.right - sc(KEYBOARD_W), bottom: sr.bottom };
        if !ime::paint(dc, &q, field) {
            text(dc, t!("Введите для поиска", "Type to search apps", ja: "アプリを検索", pt: "Digite para pesquisar apps", zh: "输入以搜索应用", cs: "Vyhledejte aplikace", es: "Escribe para buscar aplicaciones", de: "Zum Suchen nach Apps tippen", fr: "Saisissez du texte pour rechercher des applications", tr: "Uygulama aramak için yaz", tw: "輸入以搜尋應用程式", ko: "앱 검색", uk: "Введіть для пошуку програм"), field, p.dim, DT_LEFT | DT_VCENTER);
        }
        let kr = keyboard_rect(h);
        glow(dc, 1_009_900, search_hot, sr, field_base, p.hover, sc(8));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E765}", kr, if search_hot { p.text } else { p.dim }, DT_CENTER | DT_VCENTER);
    }
    // ---- Right column: system links ----
    for (j, &li) in crate::fly::win7_links(h).iter().enumerate() {
        let rc = link_rect(j, w);
        let is_hot = over == Some(Act::Link(li as u8));
        draw_link_row(dc, rc, li, is_hot, p, f_txt, f_glyph);
    }

    // ---- Bottom right: shut-down split button, or the confirmation's two buttons in its place ----
    if asks_power() {
        let pv = CONFIRM.get().clamp(0, 4) as u8;
        let (cancel, go) = confirm_rects(w, h);
        let rest = mix(p.bg, p.hover, 0.75);
        fill(dc, cancel, rest, sc(8));
        glow(dc, 1_009_901, over == Some(Act::PowerNo), cancel, rest, p.hover, sc(8));
        SelectObject(dc, f_small);
        text(dc, crate::power_cancel(), cancel, p.text, DT_CENTER | DT_VCENTER);
        let go_base = mix(rest, p.accent, 0.45);
        fill(dc, go, go_base, sc(8));
        glow(dc, 1_009_902, over == Some(Act::PowerGo(pv)), go, go_base, p.hover, sc(8));
        text(dc, crate::power_verb(pv), go, p.text, DT_CENTER | DT_VCENTER);
    } else {
        paint_shutdown_button(dc, w, h, over, p, f_txt, f_glyph);
    }

    draw_footer(dc, w, h, f_small, over, p);

    // The power menu popup sits above the shut-down button and over the right column.
    if POWER_MENU.get() && !asks_power() {
        let pw = power_order();
        let n = power_menu_rows(w, h, pw.len());
        if n > 0 {
            let menu = power_menu_rect(w, h, n);
            surface(dc, menu, card(), sc(10));
            for (i, &pwr) in pw.iter().take(n).enumerate() {
                let rc = power_menu_row(menu, i);
                let hot = over == Some(Act::Power(pwr));
                if hot {
                    fill(dc, rc, mix(p.bg, p.accent, 0.24), sc(6));
                }
                SelectObject(dc, f_glyph);
                text(dc, power_face(pwr).0, RECT { left: rc.left + sc(8), right: rc.left + sc(38), ..rc }, if hot { p.text } else { p.dim }, DT_CENTER | DT_VCENTER);
                SelectObject(dc, f_txt);
                text(dc, crate::power_verb(pwr), RECT { left: rc.left + sc(44), right: rc.right - sc(8), ..rc }, p.text, DT_LEFT | DT_VCENTER);
            }
        }
    }

    // An open Pinned Group card sits over both columns, as it does over the tile grid in the other styles.
    if q_empty {
        paint_open_group(dc, w, h, apps.as_slice(), card(), f_small, f_txt, f_title, icon_px(), None);
    }
}

/// Draw the Win7 split shut-down button: a main part with the power glyph and label, and the arrow that opens the
/// power menu.
unsafe fn paint_shutdown_button(dc: HDC, w: i32, h: i32, over: Option<Act>, p: &Pal, f_txt: HFONT, f_glyph: HFONT) {
    let full = shutdown_rect(w, h);
    let main = shutdown_main_rect(w, h);
    let arrow = shutdown_arrow_rect(w, h);
    let base = mix(p.bg, p.hover, 0.7);
    fill(dc, full, base, sc(10));
    if over == Some(Act::Power(3)) {
        fill(dc, RECT { right: arrow.left, ..full }, mix(p.bg, p.accent, 0.30), sc(10));
    } else if over == Some(Act::PowerMenu) {
        fill(dc, RECT { left: arrow.left, ..full }, p.hover, sc(10));
    }
    // Separator between the main part and the arrow.
    let gap = sc(8);
    fill(dc, RECT { left: arrow.left, top: full.top + gap, right: arrow.left + sc(1).max(1), bottom: full.bottom - gap }, mix(p.bg, p.text, 0.16), 0);
    SelectObject(dc, f_glyph);
    text(dc, "\u{F04D}", RECT { left: main.left + sc(10), top: main.top, right: main.left + sc(40), bottom: main.bottom }, p.text, DT_CENTER | DT_VCENTER);
    SelectObject(dc, f_txt);
    text(dc, crate::power_verb(3), RECT { left: main.left + sc(46), top: main.top, right: main.right - sc(4), bottom: main.bottom }, p.text, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);
    SelectObject(dc, f_glyph);
    text(dc, "\u{E70E}", arrow, p.text, DT_CENTER | DT_VCENTER);
}

/// Draw one row of the left column: highlight when selected or hovered.
unsafe fn draw_row(dc: HDC, rc: RECT, sel: bool, hot: bool, p: &Pal) {
    if sel {
        fill(dc, rc, mix(p.bg, p.accent, 0.26), sc(6));
    } else if hot {
        fill(dc, rc, mix(p.bg, p.text, 0.08), sc(6));
    }
}

/// Draw icon + label for a pinned item row. A group row shows its own name, the first member's icon and a chevron:
/// a click on it opens the group card.
unsafe fn draw_pinned_item(dc: HDC, rc: RECT, item: &crate::start_pins::StartItem, apps: &[crate::fly::start::AppEntry], f_txt: HFONT, f_glyph: HFONT) {
    let px = icon_px();
    let icon_of = |path: &str| -> HICON {
        apps.iter().find(|a| a.path_str.eq_ignore_ascii_case(path)).map_or(null_mut(), |a| cached_icon(&a.path, px))
    };
    let label = |right: i32| RECT { left: rc.left + sc(52), top: rc.top, right: rc.right - sc(right), bottom: rc.bottom };
    match item {
        crate::start_pins::StartItem::App(path) => {
            let Some(app) = apps.iter().find(|a| a.path_str == *path) else { return };
            draw_row_icon(dc, rc, cached_icon(&app.path, px), px);
            text(dc, &app.name, label(12), pal().text, DT_LEFT | DT_VCENTER);
        }
        crate::start_pins::StartItem::Group { name, apps: members } => {
            draw_row_icon(dc, rc, members.first().map_or(null_mut(), |p| icon_of(p)), px);
            let title = if name.trim().is_empty() { t!("Группа", "Group", ja: "グループ", pt: "Grupo", zh: "组", cs: "Skupina", es: "Grupo", de: "Gruppe", fr: "Groupe", tr: "Grup", tw: "群組", ko: "그룹", uk: "Група") } else { name.as_str() };
            text(dc, title, label(30), pal().text, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);
            SelectObject(dc, f_glyph);
            text(dc, "\u{E76C}", RECT { left: rc.right - sc(30), top: rc.top, right: rc.right - sc(10), bottom: rc.bottom }, pal().dim, DT_CENTER | DT_VCENTER);
            SelectObject(dc, f_txt);
        }
    }
}

/// Draw a row's icon at the left, centred in the row.
unsafe fn draw_row_icon(dc: HDC, rc: RECT, ic: HICON, px: i32) {
    if ic.is_null() {
        return;
    }
    let isz = px.min(rc.bottom - rc.top - sc(8)).max(sc(16));
    let ix = rc.left + sc(12);
    let iy = rc.top + (rc.bottom - rc.top - isz) / 2;
    draw_icon(dc, ic, ix as f32, iy as f32, isz as f32, 0.0);
}

/// Draw an app row: icon + name.
unsafe fn draw_app_row(dc: HDC, rc: RECT, app: &crate::fly::start::AppEntry) {
    let px = icon_px();
    draw_row_icon(dc, rc, cached_icon(&app.path, px), px);
    text(dc, &app.name, RECT { left: rc.left + sc(52), top: rc.top, right: rc.right - sc(12), bottom: rc.bottom }, pal().text, DT_LEFT | DT_VCENTER);
}

/// Draw one link row in the right column: icon + label.
unsafe fn draw_link_row(dc: HDC, rc: RECT, li: usize, hot: bool, p: &Pal, f_txt: HFONT, f_glyph: HFONT) {
    let Some(&(glyph, _, label, _, _, _, _)) = i18n::style::START_LINKS.get(li) else { return };
    let ink = if hot { p.text } else { p.dim };
    if hot {
        fill(dc, rc, mix(p.bg, p.text, 0.08), sc(6));
    }
    SelectObject(dc, f_glyph);
    text(dc, glyph, RECT { left: rc.left + sc(8), top: rc.top, right: rc.left + sc(34), bottom: rc.bottom }, ink, DT_CENTER | DT_VCENTER);
    SelectObject(dc, f_txt);
    text(dc, label, RECT { left: rc.left + sc(44), top: rc.top, right: rc.right - sc(8), bottom: rc.bottom }, ink, DT_LEFT | DT_VCENTER);
}

/// The footer hint: the question while Start asks "really?", the hovered power action's name, a note, or the user name.
unsafe fn draw_footer(dc: HDC, w: i32, h: i32, f_small: HFONT, over: Option<Act>, p: &Pal) {
    let hint = if let Some(Act::Power(power)) = over {
        crate::power_verb(power).to_string()
    } else if let Some(Act::PowerGo(power)) = over {
        crate::power_verb(power).to_string()
    } else if let pv @ 0..=4 = CONFIRM.get() {
        crate::power_question(pv as u8).to_string()
    } else {
        let note = NOTE.with_borrow(|n| n.clone());
        if !note.is_empty() {
            note
        } else {
            let user = std::env::var("USERNAME").unwrap_or_default();
            if user.is_empty() {
                t!("Войдите как", "Log on as", ja: "ユーザーとしてログオン", pt: "Logar como", zh: "以此用户身份登录", cs: "Přihlásit se jako", es: "Iniciar sesión como", de: "Anmelden als", fr: "Ouvrir une session en tant que", tr: "Oturum aç", tw: "以此使用者身分登入", ko: "다음으로 로그인", uk: "Увійдіть як").to_string()
            } else {
                user
            }
        }
    };
    // Hairline above the footer strip.
    let line = sc(h - FOOTER_H);
    fill(dc, RECT { left: sc(MARGIN), top: line, right: sc(w - MARGIN), bottom: line + sc(1).max(1) }, mix(p.bg, p.text, 0.08), 0);
    SelectObject(dc, f_small);
    text(dc, &hint, footer_rect(w, h), p.dim, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);
}

/// Draw the Win7 tools dropdown: a compact dark strip of tool glyphs in one row above the bar.
pub(crate) unsafe fn paint_tools(dc: HDC, w: i32, h: i32, f_glyph: HFONT) {
    let over = OVER.get();
    let p = pal();
    fill(dc, r(0, 0, w, h), mix(p.bg, p.text, 0.18), 0);
    fill(dc, RECT { left: 1, top: 1, right: sc(w) - 1, bottom: sc(h) - 1 }, card(), 0);
    SelectObject(dc, f_glyph);
    for (i, &key) in crate::tools_keys().iter().enumerate() {
        let rc = tool_rect(i);
        let hot = over == Some(Act::Tool(key));
        if hot {
            fill(dc, rc, mix(p.bg, p.accent, 0.26), sc(8));
        }
        let glyph = match key {
            GEAR => "\u{E713}",
            SEARCH => "\u{E721}",
            TASKVIEW => "\u{E7C4}",
            TRASH => "\u{E74D}",
            _ => continue,
        };
        text(dc, glyph, rc, if hot { p.text } else { mix(p.dim, p.text, 0.45) }, DT_CENTER | DT_VCENTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_row_is_40_px_and_stacked() {
        let r0 = left_row(0, 0);
        let r1 = left_row(1, 0);
        assert_eq!(r0.top, sc(TOP_MARGIN));
        assert_eq!(r0.bottom - r0.top, sc(ROW_H));
        assert_eq!(r1.top - r0.top, sc(ROW_H));
        assert_eq!(left_row(0, 40).top, r0.top - sc(40));
    }

    #[test]
    fn search_box_sits_above_the_footer_at_every_height() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            let sr = search_rect(h);
            assert_eq!(sr.bottom, sc(h - FOOTER_H - FOOTER_PAD));
            assert_eq!(sr.bottom - sr.top, sc(SEARCH_H));
            assert_eq!(sr.left, sc(MARGIN));
            assert_eq!(sr.right, sc(MARGIN + LEFT_W));
            assert!(sr.bottom <= sc(h), "search box stays inside a {h} px panel");
            let kb = keyboard_rect(h);
            assert_eq!(kb.right, sr.right);
            assert_eq!(kb.left, sr.right - sc(KEYBOARD_W));
        }
    }

    #[test]
    fn link_rows_are_stacked_in_the_right_column() {
        let l0 = link_rect(0, WIN7_W);
        let l1 = link_rect(1, WIN7_W);
        assert_eq!(l0.top, sc(LINK_TOP));
        assert_eq!(l1.top - l0.top, sc(LINK_H));
        assert_eq!(l0.left, sc(MARGIN + LEFT_W + GAP));
        assert_eq!(l0.right, sc(WIN7_W - MARGIN));
    }

    #[test]
    fn only_links_that_clear_the_shut_down_button_are_kept() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            let n = link_count(h, 8);
            let sd = shutdown_rect(WIN7_W, h);
            if n > 0 {
                let last = link_rect(n - 1, WIN7_W);
                assert!(last.bottom <= sd.top - sc(8), "link {n} clears the button at {h} px");
            }
            let next = link_rect(n, WIN7_W);
            assert!(n == 8 || next.bottom > sd.top - sc(8));
        }
    }

    #[test]
    fn shutdown_button_is_at_bottom_right_inside_the_panel() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            let sr = shutdown_rect(WIN7_W, h);
            assert_eq!(sr.bottom, sc(h - FOOTER_H - FOOTER_PAD));
            assert_eq!(sr.bottom - sr.top, sc(SHUTDOWN_H));
            assert_eq!(sr.right, sc(WIN7_W - MARGIN));
            assert_eq!(sr.left, sc(MARGIN + LEFT_W + GAP));
            assert!(sr.top >= sc(TOP_MARGIN) && sr.bottom <= sc(h));
            let main = shutdown_main_rect(WIN7_W, h);
            let arrow = shutdown_arrow_rect(WIN7_W, h);
            assert_eq!(main.left, sr.left);
            assert_eq!(main.right, arrow.left);
            assert_eq!(arrow.right, sr.right);
            let (cancel, go) = confirm_rects(WIN7_W, h);
            assert_eq!(cancel.left, sr.left);
            assert_eq!(go.right, sr.right);
            assert!(cancel.right < go.left && cancel.bottom == sr.bottom && go.top == sr.top);
        }
    }

    #[test]
    fn rows_clip_to_the_list_area_and_scroll_to_the_last_row() {
        let h = 420;
        assert!(row_clip(left_row(0, 40), h).is_none());
        let partial = row_clip(left_row(0, 30), h).expect("half-visible row");
        assert_eq!(partial.top, sc(TOP_MARGIN));
        assert_eq!(partial.bottom, sc(TOP_MARGIN - 30 + ROW_H));
        let rows = 30;
        let max_y = max_scroll(h, rows);
        assert!(max_y > 0);
        assert_eq!(left_row(rows - 1, max_y).bottom, sc(rows_bottom(h)));
        assert_eq!(max_scroll(h, 2), 0);
    }

    #[test]
    fn power_menu_opens_inside_the_panel_above_the_button() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            for n in [4usize, 5] {
                let menu = power_menu_rect(WIN7_W, h, n);
                let sd = shutdown_rect(WIN7_W, h);
                assert!(menu.left >= 0 && menu.top >= 0 && menu.right <= sc(WIN7_W) && menu.bottom <= sc(h));
                assert_eq!(menu.right, sd.right);
                assert!(menu.bottom <= sd.top - sc(6));
                let last = power_menu_row(menu, n - 1);
                assert!(last.bottom <= menu.bottom && last.left >= menu.left && last.right <= menu.right);
                assert_eq!(power_menu_row(menu, 0).top, menu.top + sc(POWER_MENU_PAD));
                assert_eq!(power_menu_rows(WIN7_W, h, n), n, "all power entries fit at {h} px");
            }
        }
    }

    #[test]
    fn a_tiny_panel_cuts_the_power_menu_to_fit() {
        let h = 200;
        let n = power_menu_rows(WIN7_W, h, 5);
        assert!((1..5).contains(&n));
        let menu = power_menu_rect(WIN7_W, h, n);
        assert!(menu.top >= sc(TOP_MARGIN) && menu.bottom <= shutdown_rect(WIN7_W, h).top - sc(6));
    }

    #[test]
    fn tools_dropdown_is_a_single_row_of_cells() {
        let r0 = tool_rect(0);
        let r1 = tool_rect(1);
        assert_eq!(r1.left, r0.right);
        assert_eq!(r1.top, r0.top);
        assert_eq!(r1.bottom, r0.bottom);
        let (w, h) = tools_size();
        assert_eq!(w, TOOL_PAD * 2 + crate::tools_keys().len().max(1) as i32 * TOOL_W);
        assert_eq!(h, TOOLS_H);
    }
}

