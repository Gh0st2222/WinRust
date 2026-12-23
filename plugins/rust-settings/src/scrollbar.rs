//! rust-settings: the window's native vertical scrollbar. `a.scroll` stays the one scroll position: the bar's range comes from
//! `view_max` and the client height, its thumb from `a.scroll`, and its notifications (WM_VSCROLL) move `a.scroll`.
//! The bar counts in logical px like `a.scroll`, so the thumb's position is the scroll position itself.

use super::*;
use windows_sys::Win32::UI::Controls::{STATE_SYSTEM_INVISIBLE, SetScrollInfo, ShowScrollBar};

/// The client height in logical px: one page of the bar, and of Page Up / Page Down.
pub(super) fn page_height(ch: i32, dpi: i32) -> i32 {
    (ch * 96 / dpi.max(1)).max(1)
}

/// Whether the view needs the bar, decided at `full`, the client width without it. The home grid and the Security cards only
/// get taller in a narrower window (fewer columns), so a view that does not fit at `full` still does not once the bar takes
/// its width: the bar cannot flip back and forth at a column breakpoint, and it does not stay where the view fits without it.
pub(super) fn needs_bar(a: &App, full: i32, ch: i32) -> bool {
    view_max(a, full, ch) > 0
}

/// Clamps `a.scroll` to the view in a client area `cw` x `ch` (device px) and returns the bar for it: its last position is the
/// view's limit, and a view that fits gets a page as long as the whole range, which Windows hides.
pub(super) fn fit(a: &mut App, cw: i32, ch: i32) -> SCROLLINFO {
    let (max, page) = (view_max(a, cw, ch), page_height(ch, a.dpi));
    a.scroll = a.scroll.clamp(0, max);
    SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_PAGE | SIF_POS, nMin: 0, nMax: max + page - 1, nPage: page as u32, nPos: a.scroll, nTrackPos: 0 }
}

/// Where a WM_VSCROLL `code` moves the view from `pos` (logical px, kept inside 0..=max); `track` is the thumb's position for
/// the two thumb codes. None for SB_ENDSCROLL and the rest: the notification before it has already moved the view.
pub(super) fn bar_target(code: i32, pos: i32, page: i32, max: i32, track: i32) -> Option<i32> {
    let to = match code {
        SB_LINEUP => pos - ROW_H,
        SB_LINEDOWN => pos + ROW_H,
        SB_PAGEUP => pos - page,
        SB_PAGEDOWN => pos + page,
        SB_TOP => 0,
        SB_BOTTOM => max,
        SB_THUMBTRACK | SB_THUMBPOSITION => track,
        _ => return None,
    };
    Some(to.clamp(0, max))
}

/// The released thumb's full position. SB_THUMBPOSITION carries only its low 16 bits and SIF_TRACKPOS is documented only for
/// SB_THUMBTRACK, so `near` is what GetScrollInfo reports: the drag position, or the thumb position every SB_THUMBTRACK set.
/// Of the positions in 0..=max with these low bits, the one nearest `near`.
pub(super) fn released_at(low: u16, near: i32, max: i32) -> i32 {
    let near = near.clamp(0, max);
    let base = (near & !0xFFFF) | i32::from(low);
    [base - 0x1_0000, base, base + 0x1_0000].into_iter().filter(|v| (0..=max).contains(v)).min_by_key(|v| (v - near).abs()).unwrap_or(near)
}

/// The thumb position `bar_target` gets: `track` is SIF_TRACKPOS (None when GetScrollInfo failed), `low` the 16 bits of
/// wParam, `pos` the view's position now, which the last SB_THUMBTRACK set. None skips a drag step Windows gave no position
/// for instead of jumping to the top; a release without one is widened around `pos`, the last full position applied.
pub(super) fn thumb_pos(code: i32, track: Option<i32>, low: u16, pos: i32, max: i32) -> Option<i32> {
    match code {
        SB_THUMBTRACK => track,
        SB_THUMBPOSITION => Some(released_at(low, track.unwrap_or(pos), max)),
        _ => Some(pos), // the other codes do not use it
    }
}

/// Shows the bar while the view does not fit and sets its range, page and thumb from `a.scroll` (which it clamps).
/// Call it outside every borrow of APP: showing or hiding the bar changes the client width and sends WM_SIZE before it returns.
pub(super) unsafe fn sync(hwnd: HWND) {
    unsafe {
        let mut rc = content_rect(hwnd);
        if IsIconic(hwnd) != 0 || rc.right <= 0 || rc.bottom <= 0 {
            return; // nothing on screen to measure: the bar and the position wait for the window to come back
        }
        let mut sb: SCROLLBARINFO = std::mem::zeroed();
        sb.cbSize = size_of::<SCROLLBARINFO>() as u32;
        let shown = GetScrollBarInfo(hwnd, OBJID_VSCROLL, &mut sb) != 0 && sb.rgstate[0] & STATE_SYSTEM_INVISIBLE == 0;
        let full = rc.right + if shown { sb.rcScrollBar.right - sb.rcScrollBar.left } else { 0 };
        let need = APP.with_borrow(|a| needs_bar(a, full, rc.bottom));
        if need != shown {
            ShowScrollBar(hwnd, SB_VERT, i32::from(need));
            rc = content_rect(hwnd); // the width the view has now
        }
        let info = APP.with_borrow_mut(|a| fit(a, rc.right, rc.bottom));
        // an unchanged bar is not redrawn: this runs on every frame of an animation
        let mut now = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_PAGE | SIF_POS, ..Default::default() };
        if GetScrollInfo(hwnd, SB_VERT, &mut now) == 0 || (now.nMax, now.nPage, now.nPos) != (info.nMax, info.nPage, info.nPos) {
            SetScrollInfo(hwnd, SB_VERT, &info, 1);
        }
    }
}

/// WM_VSCROLL: the bar's arrows, its track, its thumb and its right-click menu.
pub(super) unsafe fn on_vscroll(hwnd: HWND, wp: WPARAM) -> LRESULT {
    unsafe {
        let code = (wp & 0xFFFF) as i32;
        let thumb = matches!(code, SB_THUMBTRACK | SB_THUMBPOSITION);
        // the 32-bit position: the 16 bits of wParam end at 65535 px, and a long Apps page goes further
        let mut si = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_TRACKPOS, ..Default::default() };
        let tracked = thumb && GetScrollInfo(hwnd, SB_VERT, &mut si) != 0;
        let rc = content_rect(hwnd);
        let moved = APP.with_borrow_mut(|a| {
            let max = view_max(a, rc.right, rc.bottom);
            let track = thumb_pos(code, tracked.then_some(si.nTrackPos), (wp >> 16) as u16, a.scroll, max)?;
            let to = bar_target(code, a.scroll, page_height(rc.bottom, a.dpi), max, track)?;
            // the page moves under an open list's row: the list closes, as on Esc
            (a.scroll, a.hover, a.pick) = (to, None, None);
            Some(())
        });
        if moved.is_some() {
            if thumb {
                home::FX.with_borrow_mut(|f| f.jump());
            }
            sync(hwnd); // the thumb sits where the view is, also once released
            InvalidateRect(hwnd, null(), 0);
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's state at `dpi`: as many pages as `pages()` makes, all empty but the first with `rows` rows.
    fn app(rows: usize, dpi: i32) -> App {
        let mut pages: Vec<Page> = (0..PAGE_KEYS.len()).map(|_| Page { title: String::new(), rows: Vec::new() }).collect();
        pages[0].rows = (0..rows).map(|i| Row::Header(i.to_string())).collect();
        App { pages, dpi, ..App::default() }
    }

    #[test]
    fn the_thumb_ends_where_the_rows_end_at_every_scale() {
        for dpi in [96, 120, 144, 192] {
            for rows in [0, 3, 9, 20, 600] {
                for h in [300, 620, 1080] {
                    let (cw, ch) = (940 * dpi / 96, h * dpi / 96);
                    let mut a = App { scroll: i32::MAX, ..app(rows, dpi) };
                    let max = max_scroll(rows, ch * 96 / dpi);
                    assert_eq!(view_max(&a, cw, ch), max);
                    let si = fit(&mut a, cw, ch);
                    assert_eq!(si.nPage as i32, page_height(ch, dpi));
                    assert_eq!(si.nMax - si.nPage as i32 + 1, max, "the last thumb position is the last scroll position");
                    assert_eq!((a.scroll, si.nPos), (max, max));
                    // Windows hides a bar whose page holds its whole range
                    assert_eq!(si.nPage as i32 > si.nMax - si.nMin, max == 0);
                }
            }
        }
        assert_eq!((page_height(620 * 144 / 96, 144), page_height(0, 96)), (620, 1));
    }

    #[test]
    fn content_that_fits_exactly_has_no_bar_and_one_pixel_more_has_one_pixel_of_range() {
        let rows = 10;
        let content = ROWS_TOP + ROW_H * rows as i32 + 24;
        for dpi in [96, 192] {
            let mut a = app(rows, dpi);
            let (exact, short) = (content * dpi / 96, (content - 1) * dpi / 96);
            assert!(!needs_bar(&a, 940, exact));
            let si = fit(&mut a, 940, exact);
            assert!(si.nPage as i32 > si.nMax);
            assert!(needs_bar(&a, 940, short));
            let si = fit(&mut a, 940, short);
            assert_eq!(si.nMax - si.nPage as i32 + 1, 1);
        }
        let mut empty = App { scroll: 40, ..app(0, 96) };
        assert!(!needs_bar(&empty, 940, 620));
        assert_eq!((fit(&mut empty, 940, 620).nPos, empty.scroll), (0, 0));
    }

    #[test]
    fn the_position_stays_inside_shorter_content_and_a_taller_window() {
        let mut a = app(40, 96);
        a.scroll = view_max(&a, 940, 620);
        a.pages[0].rows.truncate(12); // a refresh read fewer rows
        let si = fit(&mut a, 940, 620);
        assert_eq!((a.scroll, si.nPos), (max_scroll(12, 620), max_scroll(12, 620)));
        let si = fit(&mut a, 940, 1000); // the window grew: everything fits
        assert_eq!(a.scroll, 0);
        assert!(si.nPage as i32 > si.nMax);
    }

    #[test]
    fn arrows_track_and_thumb_stay_inside_the_range() {
        let (page, max) = (600, 2000);
        let at = |code, pos, track| bar_target(code, pos, page, max, track);
        assert_eq!(at(SB_LINEDOWN, 100, 0), Some(100 + ROW_H));
        assert_eq!(at(SB_LINEUP, 10, 0), Some(0));
        assert_eq!(at(SB_PAGEDOWN, 100, 0), Some(700));
        assert_eq!(at(SB_PAGEDOWN, 1900, 0), Some(max));
        assert_eq!(at(SB_PAGEUP, 500, 0), Some(0));
        assert_eq!(at(SB_TOP, 1500, 0), Some(0));
        assert_eq!(at(SB_BOTTOM, 0, 0), Some(max));
        assert_eq!(at(SB_THUMBTRACK, 0, 1234), Some(1234));
        assert_eq!(at(SB_THUMBTRACK, 0, 9999), Some(max));
        assert_eq!(at(SB_THUMBPOSITION, 0, -5), Some(0));
        assert_eq!(at(SB_ENDSCROLL, 700, 0), None);
    }

    #[test]
    fn a_long_page_is_dragged_and_released_past_65535_px() {
        let mut a = app(1500, 96); // the Apps page of a full system
        let (cw, ch) = (940, 620);
        let (max, page) = (view_max(&a, cw, ch), page_height(ch, 96));
        assert!(max > i32::from(u16::MAX));
        let si = fit(&mut a, cw, ch);
        assert_eq!(si.nMax - si.nPage as i32 + 1, max);
        assert_eq!(bar_target(SB_THUMBTRACK, 0, page, max, 70_000), Some(70_000));
        // on release only the low 16 bits come with the message: they are widened, not cut
        for end in [0, 1234, 65_535, 65_536, 70_000, max] {
            let low = (end & 0xFFFF) as u16;
            assert_eq!(released_at(low, end, max), end, "released where the drag ended");
            assert_eq!(bar_target(SB_THUMBPOSITION, 0, page, max, released_at(low, end, max)), Some(end));
        }
        // the nearest one, across a 64K boundary either way
        assert_eq!(released_at(5, 65_530, max), 65_541);
        assert_eq!(released_at(65_530, 65_541, max), 65_530);
        // a short page: the 16 bits are the whole position
        assert_eq!(released_at(1234, 0, 2000), 1234);
    }

    #[test]
    fn a_failed_track_position_never_jumps_to_the_top() {
        let max = 100_000;
        // a drag step without SIF_TRACKPOS is skipped: the view stays where it is
        assert_eq!(thumb_pos(SB_THUMBTRACK, None, 0, 70_000, max), None);
        assert_eq!(thumb_pos(SB_THUMBTRACK, Some(70_000), 4464, 1_000, max), Some(70_000));
        // a release with or without it lands where the drag ended, past 65535 px too
        for end in [0, 1234, 65_535, 65_536, 70_000, max] {
            let low = (end & 0xFFFF) as u16;
            assert_eq!(thumb_pos(SB_THUMBPOSITION, Some(end), low, 0, max), Some(end));
            assert_eq!(thumb_pos(SB_THUMBPOSITION, None, low, end, max), Some(end), "the last position applied");
        }
        // a short page: the 16 bits are the whole position even when the last one applied is elsewhere
        assert_eq!(thumb_pos(SB_THUMBPOSITION, None, 1234, 0, 2000), Some(1234));
        // the other codes do not use it
        let track = thumb_pos(SB_LINEDOWN, None, 0, 100, max).unwrap();
        assert_eq!(bar_target(SB_LINEDOWN, 100, 600, max, track), Some(100 + ROW_H));
    }

    #[test]
    fn the_grid_and_the_security_cards_get_the_bar_only_when_they_do_not_fit_beside_it() {
        // 14 tiles fit in four columns at 810 px, not in the three left beside a 17 px bar: no bar
        let home = App { home: true, ..app(0, 96) };
        assert!(!needs_bar(&home, 810, 680) && view_max(&home, 810 - 17, 680) > 0);
        // 8 cards fit in four columns at 770 px (two rows), not in two columns (four rows)
        let sec = App { page: SECURITY_PAGE, ..app(0, 96) };
        assert!(!needs_bar(&sec, 770, 560) && view_max(&sec, 770 - 17, 560) > 0);
        // around every column breakpoint and at every scale the bar keeps the state it was given at the full width, so it
        // cannot flip back and forth while the window is resized
        for dpi in [96, 120, 144, 192] {
            let bar = 17 * dpi / 96;
            for mut a in [App { home: true, ..app(0, dpi) }, App { page: SECURITY_PAGE, ..app(0, dpi) }] {
                for w in (300..2000).step_by(3) {
                    for h in [400, 560, 620, 680, 900] {
                        let (full, ch) = (w * dpi / 96, h * dpi / 96);
                        let need = needs_bar(&a, full, ch);
                        let si = fit(&mut a, if need { full - bar } else { full }, ch);
                        assert_eq!(si.nPage as i32 <= si.nMax - si.nMin, need, "dpi {dpi}, {w} x {h}, home {}", a.home);
                    }
                }
            }
        }
    }
}
