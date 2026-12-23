//! rust-settings: the window's own scrollbar, drawn by `draw` as a slim rounded thumb inside the right edge of the
//! rounded frame. (The native WS_VSCROLL bar lived in a non-client strip outside the glass rim and squared off the
//! window's corner.) `a.scroll` stays the one scroll position in logical px; `geom` turns it into the thumb's place and
//! the pointer handlers drag the thumb, page on the track and light the bar up.

#[cfg(test)]
use super::*;

/// The client height in logical px: one page of the bar, and of Page Up / Page Down.
pub(super) fn page_height(ch: i32, dpi: i32) -> i32 {
    (ch * 96 / dpi.max(1)).max(1)
}

/// The bar's vertical geometry in content-area device px: (track top, track bottom, thumb top, thumb height) for the view
/// scrolled `scroll` logical px into `max` logical px of content. A view that fits gets a thumb as long as the track.
pub(super) fn geom(ch: i32, dpi: i32, scroll: i32, max: i32) -> (i32, i32, i32, i32) {
    let p = |v: i32| (v as i64 * dpi.max(1) as i64 / 96) as i32;
    let (top, bottom) = (p(8), (ch - p(8)).max(p(9)));
    let track = (bottom - top).max(1);
    let page = page_height(ch, dpi);
    let want = (track as i64 * page as i64 / (max + page).max(1) as i64) as i32;
    let th = want.clamp(p(30).min(track), track);
    let wy = (track - th).max(0);
    let ty = top + if max > 0 { (wy as i64 * scroll.clamp(0, max) as i64 / max as i64) as i32 } else { 0 };
    (top, bottom, ty, th)
}

/// The scroll position (logical px, inside 0..=max) for a thumb whose top sits at `ty` device px.
pub(super) fn scroll_at(ty: i32, ch: i32, dpi: i32, max: i32) -> i32 {
    if max <= 0 {
        return 0;
    }
    let (top, bottom, _, th) = geom(ch, dpi, 0, max);
    let wy = (bottom - top - th).max(1);
    (((ty - top) as i64 * max as i64 / wy as i64) as i32).clamp(0, max)
}

/// The right edge of the bar's thumb (content-area device px): 10 logical px in from the window edge, inside the resize
/// border (the outer `SM_CXFRAME + SM_CXPADDEDBORDER` px stay the system's grab area for resizing the window).
pub(super) fn edge(cw: i32, dpi: i32) -> i32 {
    cw - (10 * dpi.max(1) / 96)
}

/// Whether `x` (content-area device px) is in the bar's column near the right edge; it sits in the right margin where no
/// row is drawn. The column ends inside the resize border so a press on the thumb is not taken for a window resize.
pub(super) fn over(cw: i32, dpi: i32, x: i32) -> bool {
    x >= cw - (24 * dpi.max(1) / 96) && x < cw - (9 * dpi.max(1) / 96)
}

/// What of the bar is at `y`: the thumb (with the pointer's grab offset: `y` minus the thumb's top) or the track above
/// (`true`: toward the start) or below (`false`) the thumb.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Part {
    Thumb(i32),
    Track(bool),
}

/// The part of the bar at `y` device px, or None when the view fits (no bar) or `y` is outside the track.
pub(super) fn part(y: i32, ch: i32, dpi: i32, scroll: i32, max: i32) -> Option<Part> {
    if max <= 0 {
        return None;
    }
    let (top, bottom, ty, th) = geom(ch, dpi, scroll, max);
    if y < top || y >= bottom {
        return None;
    }
    let slack = (th / 4).max(6 * dpi / 96); // a little forgiveness above and below the thumb
    if y >= ty - slack && y < ty + th + slack {
        Some(Part::Thumb(y - ty))
    } else {
        Some(Part::Track(y < ty))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_follows_the_scroll_and_stays_inside_the_track() {
        for dpi in [96, 120, 144, 192] {
            for rows in [0, 3, 9, 20, 600] {
                for h in [300, 620, 1080] {
                    let ch = h * dpi / 96;
                    let max = max_scroll(rows, h);
                    let (top, bottom, t0, th) = geom(ch, dpi, 0, max);
                    assert!(top >= 0 && bottom <= ch, "inside the content");
                    assert_eq!(t0, top, "at the start the thumb touches the track's top");
                    assert!(th >= (30 * dpi / 96).min(bottom - top) && th <= bottom - top, "the thumb has a usable length");
                    let (_, _, tend, _) = geom(ch, dpi, max, max);
                    assert_eq!(tend + th, bottom, "at the end the thumb touches the track's bottom");
                    // no position sticks out, and a later scroll never puts the thumb higher
                    let mut last = -1;
                    let mut prev = i32::MIN;
                    for k in 0..=10 {
                        let s = max * k / 10;
                        let (_, _, ty, _) = geom(ch, dpi, s, max);
                        assert!(ty >= t0 && ty + th <= bottom && ty >= last, "dpi {dpi}, {h}px, {rows} rows");
                        last = ty;
                        // the scroll position of the thumb's top comes back to the same place (within a step)
                        let back = scroll_at(ty, ch, dpi, max);
                        assert!((back - s).abs() <= ((max + 9) / 10).max(1), "dpi {dpi}, {h}px, {rows} rows: {s} -> {back}");
                        assert!(back >= prev);
                        prev = back;
                    }
                    if max == 0 {
                        assert_eq!(th, bottom - top, "a view that fits gets the whole track");
                        assert_eq!(scroll_at(ch / 2, ch, dpi, 0), 0);
                    }
                }
            }
        }
        assert_eq!((page_height(620 * 144 / 96, 144), page_height(0, 96)), (620, 1));
    }

    #[test]
    fn the_pointer_grabs_the_thumb_and_pages_on_the_track() {
        let (ch, dpi, max) = (620, 96, 1000);
        let (_, _, ty, th) = geom(ch, dpi, 500, max);
        assert_eq!(part(ty + 5, ch, dpi, 500, max), Some(Part::Thumb(5)));
        assert_eq!(part(ty - 80, ch, dpi, 500, max), Some(Part::Track(true)));
        assert_eq!(part(ty + th + 80, ch, dpi, 500, max), Some(Part::Track(false)));
        assert_eq!(part(2, ch, dpi, 500, max), None);
        assert_eq!(part(ch - 2, ch, dpi, 500, max), None);
        assert_eq!(part(100, 620, 96, 0, 0), None, "a view that fits has no bar");
        // a dragged thumb lands where the thumb's top is, at the ends too
        assert!((scroll_at(ty, ch, dpi, max) - 500).abs() <= 3);
        assert_eq!((scroll_at(0, ch, dpi, max), scroll_at(ch, ch, dpi, max)), (0, max));
        // the column is the right edge; the rows' margins and the left are not the bar
        assert!(over(940, 96, 930) && over(940, 96, 916));
        assert!(!over(940, 96, 915) && !over(940, 96, 931) && !over(940, 96, 100), "the outermost px are the resize border");
        assert!(over(1410, 144, 1396) && over(1410, 144, 1374) && !over(1410, 144, 1373) && !over(1410, 144, 1397), "scaled with the display");
    }
}
