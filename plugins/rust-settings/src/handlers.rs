//! rust-settings: the window's message handlers
//! (one function per arm of `proc`; shares the parent's items through `super::*`).
#![allow(unsafe_op_in_unsafe_fn)] // the arms sat inside an unsafe block

use super::*;

pub(super) unsafe fn on_mousemove(hwnd: HWND, lp: LPARAM) -> LRESULT {
        // dragging the scrollbar's thumb: the rows follow the pointer at once
        if let Some(grab) = APP.with_borrow(|a| a.sb_drag) {
            let y = (lp >> 16) as i16 as i32;
            let rc = content_rect(hwnd);
            let (dpi, max) = APP.with_borrow(|a| (a.dpi, view_max(a, rc.right, rc.bottom)));
            let to = scrollbar::scroll_at(y - grab, rc.bottom, dpi, max);
            APP.with_borrow_mut(|a| {
                a.scroll = to;
                a.hover = None;
            });
            home::FX.with_borrow_mut(|f| f.jump());
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        if let Some(src) = APP.with_borrow(|a| a.drag) {
            let (rc, dpi) = (content_rect(hwnd), APP.with_borrow(|a| a.dpi));
            let (l, r) = track(rc.right, dpi);
            audio::set_volume(src, slider_value((lp & 0xFFFF) as i16 as i32, l, r));
            InvalidateRect(hwnd, null(), 0);
        }
        if APP.with_borrow(|a| a.arr.is_some()) {
            let rc = content_rect(hwnd);
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
            APP.with_borrow_mut(|a| {
                let Some(bx) = arr_box(a, rc.right) else { return };
                let (px, py) = arr_map(&a.layout, bx).desk(x, y);
                if let Some(d) = a.arr.as_mut() {
                    d.cur = (px - d.grab.0, py - d.grab.1);
                    let m = a.layout[d.idx];
                    d.moved |= (d.cur.0 - m.x).abs() + (d.cur.1 - m.y).abs() > 60;
                }
            });
            InvalidateRect(hwnd, null(), 0);
        }
        let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
        TrackMouseEvent(&mut te);
        let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
        let rc = content_rect(hwnd);
        let over = APP.with_borrow_mut(|a| {
            let it = pick_item(a, rc.right, rc.bottom, x, y);
            let pk = a.pick.as_mut()?;
            let old = pk.hover;
            pk.hover = it.or(old);
            Some(old != pk.hover)
        });
        if over.is_some() {
            if over == Some(true) {
                InvalidateRect(hwnd, null(), 0);
            }
            return 0; // rows under an open list do not light up
        }
        let tile = tile_under(rc.right, x, y);
        let list = is_list_layout();
        let (changed, on_back) = APP.with_borrow_mut(|a| {
            let p = |v: i32| (v as f64 * (a.dpi as f64 / 96.0)) as i32;
            let show_home = a.home && !list;
            let on_layout = (list || show_home) && PtInRect(&layout_toggle_rect(rc.right, a.dpi, list, if list { 0 } else { p(a.scroll) }), POINT { x, y }) != 0;
            let nav = (list && x < p(SIDE) && !on_layout).then(|| nav_row_at(y, a.dpi, a.nav_scroll, a.pages.len())).flatten();
            // the scrollbar sits in the right margin: nothing under it lights up as a row
            let over_bar = scrollbar::over(rc.right, a.dpi, x) && view_max(a, rc.right, rc.bottom) > 0;
            let now = if over_bar {
                None
            } else if show_home {
                if on_layout { None } else { tile }
            } else if list && x < p(SIDE) {
                None
            } else if a.page == SECURITY_PAGE && security::is_home() {
                security::card_at(rc.right, a.dpi, a.scroll, x, y)
            } else {
                a.pages.get(a.page).and_then(|pg| row_at_scrolled(a, rc.right, x, y).filter(|&i| !matches!(pg.rows[i], Row::Info(..) | Row::Progress(..) | Row::Header(_) | Row::Arrange(_) | Row::Styles(_) | Row::Swatches(_) | Row::Preview(_))))
            };
            if show_home && now.is_some() {
                a.focus = None; // the pointer takes over from the arrow keys
            }
            let back_visible = !show_home && show_back(a, list);
            let b = home::back_rect(rc.right, a.dpi);
            let h_chg = std::mem::replace(&mut a.hover, now) != now;
            let n_chg = std::mem::replace(&mut a.nav_hover, nav) != nav;
            let l_chg = std::mem::replace(&mut a.layout_hover, on_layout) != on_layout;
            let s_chg = std::mem::replace(&mut a.sb_hover, over_bar) != over_bar;
            (h_chg || n_chg || l_chg || s_chg, back_visible && PtInRect(&b, POINT { x, y }) != 0)
        });
        let back = home::FX.with_borrow_mut(|f| std::mem::replace(&mut f.back_hover, on_back) != on_back);
        if changed || back {
            InvalidateRect(hwnd, null(), 0);
        }
        0
}

pub(super) unsafe fn on_lbuttondown(hwnd: HWND, lp: LPARAM) -> LRESULT {
        let rc = content_rect(hwnd);
        // an open list takes the click: an item is chosen, anywhere else only closes it
        let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
            let search = GetDlgItem(hwnd, APP_SEARCH);
            if !search.is_null() {
                let r = search_rect(rc.right, APP.with_borrow(|a| a.dpi)).0;
                if PtInRect(&r, POINT { x, y }) != 0 {
                    SetFocus(search);
                    return 0;
                }
            }
        if let Some(picked) = APP.with_borrow_mut(|a| {
            let it = pick_item(a, rc.right, rc.bottom, x, y);
            a.pick.take().map(|pk| it.map(|i| (pk.op, i)))
        }) {
            if let Some((op, i)) = picked {
                choose(hwnd, op, i);
            }
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        // a finished Wi-Fi message goes with the next click; a prompt or a running connection keeps its own
        APP.with_borrow_mut(|a| {
            if a.prompt.is_none() && a.connecting.is_none() && a.msg.take().is_some() {
                KillTimer(hwnd, MSG_TIMER);
            }
        });
        // the window's own scrollbar: the thumb is dragged, the track pages toward the click
        let (dpi, max) = APP.with_borrow(|a| (a.dpi, view_max(a, rc.right, rc.bottom)));
        if max > 0 && scrollbar::over(rc.right, dpi, x) {
            let cur = APP.with_borrow(|a| a.scroll);
            if let Some(hit) = scrollbar::part(y, rc.bottom, dpi, cur, max) {
                home::FX.with_borrow_mut(|f| f.jump());
                match hit {
                    scrollbar::Part::Thumb(grab) => {
                        APP.with_borrow_mut(|a| {
                            a.sb_drag = Some(grab);
                            a.sb_hover = true;
                            (a.hover, a.nav_hover, a.layout_hover) = (None, None, false);
                        });
                        SetCapture(hwnd);
                    }
                    scrollbar::Part::Track(up) => {
                        let page = scrollbar::page_height(rc.bottom, dpi);
                        let to = (cur + if up { -page } else { page }).clamp(0, max);
                        APP.with_borrow_mut(|a| {
                            a.scroll = to;
                            a.hover = None;
                        });
                    }
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
        }
        if let Some(i) = tile_under(rc.right, x, y) {
            home::FX.with_borrow_mut(|f| f.pressed = Some(i));
            SetCapture(hwnd);
        }
        match click(x, y, rc.right) {
            Some(Act::Do(Op::Radio)) => {
                wifi::set_radio(!RADIO.get().is_some_and(|r| r.0));
                SetTimer(hwnd, 2, 1500, None);
            }
            Some(Act::Do(Op::Hidden)) => open_prompt(hwnd, Prompt::Ssid),
            Some(Act::Do(op)) => display_or_mute(hwnd, op),
            Some(Act::Pick(op, row)) => open_pick(hwnd, op, row),
            Some(Act::Volume(v, src)) => {
                audio::set_volume(src, v);
                SetCapture(hwnd);
                APP.with_borrow_mut(|a| a.drag = Some(src));
            }
            Some(Act::Cmd(cmd)) => {
                let label = APP.with_borrow(|a| row_at_scrolled(a, rc.right, (lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32).and_then(|i| match a.pages.get(a.page)?.rows.get(i)? {
                    Row::Item(l, ..) => Some(l.clone()),
                    _ => None,
                }));
                run_cmd(hwnd, &label.unwrap_or_default(), cmd);
            }
            Some(Act::Gallery(x, slot)) => {
                let (l, r) = col(rc.right, APP.with_borrow(|a| a.dpi));
                look::pick_style(x, l, r, slot);
                InvalidateRect(hwnd, null(), 0);
            }
            Some(Act::Swatch(x)) => {
                let (l, r) = col(rc.right, APP.with_borrow(|a| a.dpi));
                look::pick_color(hwnd, x, l, r);
                InvalidateRect(hwnd, null(), 0);
            }
            Some(Act::Arr(x, y)) => {
                let started = APP.with_borrow_mut(|a| {
                    let bx = arr_box(a, rc.right)?;
                    let (px, py) = arr_map(&a.layout, bx).desk(x, y);
                    let i = a.layout.iter().position(|m| px >= m.x && px < m.x + m.w && py >= m.y && py < m.y + m.h)?;
                    let m = a.layout[i];
                    a.arr = Some(ArrDrag { idx: i, grab: (px - m.x, py - m.y), cur: (m.x, m.y), moved: false });
                    Some(())
                });
                if started.is_some() {
                    SetCapture(hwnd);
                }
            }
            Some(Act::Home) => go_home(hwnd),
            Some(Act::Page(i)) => goto(hwnd, i),
            Some(Act::ToggleLayout) => toggle_layout(hwnd, true),
            Some(Act::Flip(k, n, v)) => {
                if sys::set_hkcu_dword(k, n, v) {
                    if k == PERSONALIZE {
                        sys::announce_theme();
                    } else if k == ext::INET {
                        ext::proxy_changed();
                    }
                }
            }
            Some(Act::Menu(clsid, on)) => {
                menu::set(&clsid, on);
                refresh_page(hwnd);
            }
            Some(Act::Wifi(n)) => wifi_click(hwnd, n),
            Some(Act::Adapter(name)) => {
                EXPANDED.with_borrow_mut(|e| *e = if e.as_deref() == Some(name.as_str()) { None } else { Some(name) });
                refresh_page(hwnd);
            }
            Some(Act::SecCard(idx)) => {
                if security::click_card(hwnd, idx) {
                    APP.with_borrow_mut(|a| { (a.scroll, a.hover, a.armed) = (0, None, None); });
                    refresh_page(hwnd);
                }
            }
            None => {}
        }
        InvalidateRect(hwnd, null(), 0);
        0
}

pub(super) unsafe fn on_keydown(hwnd: HWND, wp: WPARAM) -> LRESULT {
        match wp as u16 {
            VK_ESCAPE | VK_UP | VK_DOWN | VK_RETURN if APP.with_borrow(|a| a.pick.is_some()) => {
                // keys in an open list: arrows move, Enter chooses, Esc closes
                let key = wp as u16;
                let go = APP.with_borrow_mut(|a| {
                    let pk = a.pick.as_mut()?;
                    let n = pk.items.len();
                    match key {
                        VK_UP | VK_DOWN => {
                            let h = pk.hover.map_or(0, |h| if key == VK_UP { h.saturating_sub(1) } else { (h + 1).min(n - 1) });
                            pk.hover = Some(h);
                            pk.top = pk.top.min(h).max((h + 1).saturating_sub(PICK_MAX));
                            None
                        }
                        VK_RETURN => a.pick.take().and_then(|pk| pk.hover.map(|h| (pk.op, h))),
                        _ => {
                            a.pick = None;
                            None
                        }
                    }
                });
                if let Some((op, i)) = go {
                    choose(hwnd, op, i);
                }
                InvalidateRect(hwnd, null(), 0);
            }
            VK_F if GetKeyState(VK_CONTROL as i32) < 0 && APP.with_borrow(|a| a.page == APPS_PAGE) => {
                let search = GetDlgItem(hwnd, APP_SEARCH);
                SetFocus(search);
                SendMessageW(search, EM_SETSEL, 0, -1);
            }
            VK_ESCAPE if APP.with_borrow(|a| a.page == APPS_PAGE && !a.app_query.is_empty()) => {
                let search = GetDlgItem(hwnd, APP_SEARCH);
                SetWindowTextW(search, wide("").as_ptr());
                SetFocus(search);
            }
            k @ (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RETURN | VK_SPACE) if APP.with_borrow(|a| a.home && a.pending == 0 && a.prompt.is_none()) => {
                let rc = content_rect(hwnd);
                let open = APP.with_borrow_mut(|a| {
                    let (n, cols) = (a.pages.len(), home::columns(rc.right, a.dpi));
                    let Some(at) = a.focus else {
                        a.focus = Some(a.page); // the first key only shows where the focus is
                        return matches!(k, VK_RETURN | VK_SPACE).then_some(a.page);
                    };
                    match k {
                        VK_LEFT => a.focus = Some(at.saturating_sub(1)),
                        VK_RIGHT => a.focus = Some((at + 1).min(n - 1)),
                        VK_UP => a.focus = Some(if at >= cols { at - cols } else { at }),
                        VK_DOWN => a.focus = Some((at + cols).min(n - 1)),
                        _ => return Some(at),
                    }
                    None
                });
                if let Some(i) = open {
                    open_tile(hwnd, i);
                }
                InvalidateRect(hwnd, null(), 0);
            }
            VK_BACK if APP.with_borrow(|a| !a.home && a.prompt.is_none()) => {
                if APP.with_borrow(|a| a.page == SECURITY_PAGE) && !security::is_home() {
                    security::close_view();
                    APP.with_borrow_mut(|a| { (a.scroll, a.hover, a.armed) = (0, None, None); });
                    refresh_page(hwnd);
                } else {
                    go_home(hwnd);
                }
            }
            VK_ESCAPE => {
                if APP.with_borrow(|a| a.pending > 0) {
                    finish_confirm(hwnd, false);
                } else if APP.with_borrow(|a| a.prompt.is_some()) {
                    close_prompt(hwnd);
                    InvalidateRect(hwnd, null(), 0);
                } else if APP.with_borrow(|a| !a.home && a.page == SECURITY_PAGE) && !security::is_home() {
                    security::close_view();
                    APP.with_borrow_mut(|a| { (a.scroll, a.hover, a.armed) = (0, None, None); });
                    refresh_page(hwnd);
                } else if APP.with_borrow(|a| !a.home) {
                    go_home(hwnd);
                } else {
                    DestroyWindow(hwnd);
                }
            }
            VK_RETURN if APP.with_borrow(|a| a.pending > 0) => finish_confirm(hwnd, true),
            k @ (VK_UP | VK_DOWN) => {
                let to = APP.with_borrow(|a| if k == VK_UP { a.page.saturating_sub(1) } else { (a.page + 1).min(a.pages.len() - 1) });
                goto(hwnd, to);
                InvalidateRect(hwnd, null(), 0);
            }
            // a page without a working wheel: Page Up / Page Down scroll it (the rows, the Security cards, the tiles)
            k @ (VK_PRIOR | VK_NEXT) if APP.with_borrow(|a| a.pick.is_none() && a.prompt.is_none()) => {
                let rc = content_rect(hwnd);
                let page = scrollbar::page_height(rc.bottom, APP.with_borrow(|a| a.dpi));
                clamp_scroll(hwnd, if k == VK_PRIOR { -page } else { page });
                InvalidateRect(hwnd, null(), 0);
            }
            _ => {}
        }
        0
}
