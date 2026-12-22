//! The magnifier and eyedropper read the original, never the darkened overlay.
use super::*;

pub(super) fn enabled() -> bool { crate::opt(crate::Opt::ShotLens) != 0 }

fn value(c: u32, rgb: bool) -> String {
    let (r, g, b) = (c & 255, (c >> 8) & 255, (c >> 16) & 255);
    if rgb { format!("RGB({r}, {g}, {b})") } else { format!("#{r:02X}{g:02X}{b:02X}") }
}

fn adjust(r: Rect, bounds: Rect, (dx, dy): (i32, i32), ctrl: bool, shift: bool) -> Rect {
    if ctrl {
        Rect { left: (r.left + dx).clamp(bounds.left, r.right - 3), top: (r.top + dy).clamp(bounds.top, r.bottom - 3), ..r }
    } else if shift {
        Rect { right: (r.right + dx).clamp(r.left + 3, bounds.right), bottom: (r.bottom + dy).clamp(r.top + 3, bounds.bottom), ..r }
    } else { ui::apply_move(r, (0, 0), (dx, dy), bounds) }
}

pub(super) unsafe fn nudge(hw: HWND, key: u16, ctrl: bool, shift: bool) {
    let d = match key { VK_LEFT => (-1, 0), VK_RIGHT => (1, 0), VK_UP => (0, -1), _ => (0, 1) };
    let moved = ST.with_borrow_mut(|state| {
        let s = state.as_mut()?;
        let r = s.sel.filter(|r| s.drag.is_none() && r.w() >= 3 && r.h() >= 3)?;
        let next = adjust(r, Rect { left: 0, top: 0, right: s.w, bottom: s.h }, d, ctrl, shift);
        s.sel = Some(next);
        if !ctrl && !shift {
            let offset = |p: &mut (i32, i32)| { p.0 += next.left - r.left; p.1 += next.top - r.top; };
            for item in &mut s.strokes {
                match item {
                    Stroke::Pen(pts) => pts.iter_mut().for_each(offset),
                    Stroke::Rect(a,b) | Stroke::Arrow(a,b) | Stroke::Blur(a,b) => { offset(a); offset(b); }
                }
            }
        }
        Some(())
    });
    if moved.is_none() {
        let mut p: POINT = zeroed();
        GetCursorPos(&mut p);
        SetCursorPos(p.x + d.0, p.y + d.1);
    }
    InvalidateRect(hw, null(), 0);
}

unsafe fn sample(s: &St, f: impl FnOnce(POINT, i32, i32, HDC, u32)) {
    let mut p: POINT = zeroed();
    if GetCursorPos(&mut p) == 0 { return; }
    let (x, y) = (p.x - s.vx, p.y - s.vy);
    if !(0..s.w).contains(&x) || !(0..s.h).contains(&y) { return; }
    let src = CreateCompatibleDC(null_mut());
    let old = SelectObject(src, s.orig);
    let color = GetPixel(src, x, y);
    if color != CLR_INVALID { f(p, x, y, src, color); }
    SelectObject(src, old);
    DeleteDC(src);
}

pub(super) unsafe fn copy_color(hw: HWND) -> bool {
    let mut copied = false;
    ST.with_borrow(|slot| if let Some(s) = slot {
        sample(s, |_, _, _, _, c| {
            copied = crate::hist::set_text(hw, &value(c, crate::opt(crate::Opt::ColorRgb) != 0));
        });
    });
    copied
}

pub(super) unsafe fn paint(dc: HDC, s: &St) {
    if !enabled() || s.video || s.mode != Mode::Region || s.tool.is_some() || s.hover_top.is_some() || s.hover_sel.is_some() { return; }
    sample(s, |p, x, y, src, c| {
        if current_top_bar(s).bar.contains((x,y)) || current_sel_bar(s).is_some_and(|sb| sb.bar.contains((x,y))) { return; }
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as _;
        GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info);
        let m = info.rcMonitor;
        let px = |n: i32| (n as f32 * s.scale).round() as i32;
        let k = px(9).max(5);
        let (w, h) = (px(172), k * 11 + px(68));
        let axis = |n: i32, end: i32, size: i32| if n + size + px(22) > end { n - size - px(18) } else { n + px(18) };
        let (l, t) = (axis(x, m.right - s.vx, w), axis(y, m.bottom - s.vy, h));
        let r = Rect { left: l, top: t, right: l+w, bottom: t+h };
        draw_rrect(dc, r, rgb(22,25,31), Some(rgb(88,97,110)), px(9));
        let (cx, cy) = (l + (w - k) / 2, t + px(7) + 5*k);
        let (sx, sy) = ((x-8).max(0), (y-5).max(0));
        let (sw, sh) = ((x+9).min(s.w)-sx, (y+6).min(s.h)-sy);
        SetStretchBltMode(dc, COLORONCOLOR);
        StretchBlt(dc, cx+(sx-x)*k, cy+(sy-y)*k, sw*k, sh*k, src, sx, sy, sw, sh, SRCCOPY);
        let mut center = RECT { left: cx, top: cy, right: cx+k, bottom: cy+k };
        FrameRect(dc, &center, GetStockObject(WHITE_BRUSH) as _);
        InflateRect(&mut center, 1, 1);
        FrameRect(dc, &center, GetStockObject(BLACK_BRUSH) as _);
        let old = SelectObject(dc, s.f_dim);
        SetTextColor(dc, rgb(246,248,255));
        SetBkMode(dc, TRANSPARENT as i32);
        let mut tr = RECT { left: l, top: cy+6*k+px(4), right: l+w, bottom: t+h };
        let use_rgb = crate::opt(crate::Opt::ColorRgb) != 0;
        let mut txt = crate::wide(&format!("X {}   Y {}\n{}   ·   C\n{}", p.x, p.y, value(c, use_rgb), value(c, !use_rgb)));
        DrawTextW(dc, txt.as_mut_ptr(), -1, &mut tr, DT_CENTER | DT_NOPREFIX);
        SelectObject(dc, old);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixel_and_edges() {
        assert_eq!(value(0x562A01, false), "#012A56");
        assert_eq!(value(0x562A01, true), "RGB(1, 42, 86)");
        let b = Rect { left: 0, top: 0, right: 100, bottom: 100 };
        let r = Rect { left: 5, top: 2, right: 100, bottom: 55 };
        assert_eq!(adjust(r, b, (1,0), false, false), r);
        assert_eq!(adjust(r, b, (0,-1), true, false).top, 1);
        assert_eq!(adjust(r, b, (-1,0), false, true).right, 99);
    }
}
