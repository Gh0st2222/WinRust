//! One pending or visible tooltip across the primary bar, other bars and overflow.
use super::*;

pub(crate) const TIMER: usize = 88;
const OPEN: u32 = WM_USER + 6; // NIN_POPUPOPEN
const CLOSE: u32 = WM_USER + 7; // NIN_POPUPCLOSE

#[derive(Clone, Copy, PartialEq)]
struct Owner { hwnd: HWND, uid: u32, guid: [u8; 16], cb: u32, ver: u32 }
impl Owner {
    fn of(icon: &TIcon) -> Self { Self { hwnd: icon.hwnd, uid: icon.uid, guid: icon.guid, cb: icon.cb, ver: icon.ver } }
    unsafe fn post(self, event: u32) {
        if self.cb != 0 { post_icon(self.hwnd, self.uid, self.cb, self.ver, event); }
    }
}

#[derive(Clone, Copy)]
struct Hover { window: HWND, owner: Option<Owner>, system: i32, custom: bool, visible: bool }
thread_local! { static ACTIVE: Cell<Option<Hover>> = const { Cell::new(None) }; }

pub(crate) fn color() -> u32 { mix(pal().hover, pal().text, 0.14) }

fn use_popup(version: u32, cb: u32, standard: bool) -> bool { version >= 4 && cb != 0 && !standard }

pub(crate) unsafe fn start(window: HWND, index: Option<usize>, system: i32) {
    let bar = BAR.load(Relaxed) as HWND;
    if let Some(old) = ACTIVE.get() { leave(old.window); }
    let owner = index.and_then(|i| TAPPS.with_borrow(|icons| icons.get(i).map(Owner::of)));
    if let Some(app) = owner { app.post(WM_MOUSEMOVE); }
    if owner.is_none() && system == NONE { return; }
    ACTIVE.set(Some(Hover { window, owner, system, custom: false, visible: false }));
    SetTimer(bar, TIMER, 350, None);
}

pub(crate) unsafe fn leave(window: HWND) {
    let Some(active) = ACTIVE.get().filter(|v| v.window == window) else { return };
    ACTIVE.set(None);
    let bar = BAR.load(Relaxed) as HWND;
    KillTimer(bar, TIMER);
    if active.custom {
        if let Some(app) = active.owner { app.post(CLOSE); }
    } else if active.visible { hide_tip(bar); }
}

pub(crate) unsafe fn refresh() {
    let Some(active) = ACTIVE.get() else { return };
    if let Some(app) = active.owner {
        let remains = TAPPS.with_borrow(|icons| icons.iter().any(|i| !i.hidden && Owner::of(i) == app));
        if !remains { leave(active.window); }
    }
}

pub(crate) unsafe fn show(bar: HWND) {
    KillTimer(bar, TIMER);
    let Some(mut active) = ACTIVE.get() else { return };
    let mut pt: POINT = zeroed();
    let mut r: RECT = zeroed();
    GetCursorPos(&mut pt);
    if IsWindowVisible(active.window) == 0 || GetWindowRect(active.window, &mut r) == 0 || PtInRect(&r, pt) == 0 {
        leave(active.window);
        return;
    }
    let text = if let Some(app) = active.owner {
        let info = TAPPS.with_borrow(|icons| icons.iter().find(|i| !i.hidden && Owner::of(i) == app)
            .map(|i| (i.standard_tip, i.tip.clone(), i.key.clone())));
        let Some((standard, tip, name)) = info else { leave(active.window); return };
        if use_popup(app.ver, app.cb, standard) {
            app.post(OPEN);
            active.custom = true;
            ACTIVE.set(Some(active));
            return;
        }
        if tip.trim().is_empty() { name } else { tip }
    } else { tip_text(active.system) };
    active.visible = crate::popups::show_tip_at(text, pt.x, false, Some(pt));
    ACTIVE.set(Some(active));
}

pub(crate) fn position(m: RECT, pt: POINT, w: i32, h: i32, gap: i32) -> (i32, i32) {
    let x = (pt.x - w/2).clamp(m.left + 4, (m.right - w - 4).max(m.left+4));
    let above = pt.y - gap - h;
    let y = if above >= m.top + 4 { above } else { pt.y + gap };
    (x, y.clamp(m.top + 4, (m.bottom - h - 4).max(m.top+4)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_and_bounds() {
        assert!(use_popup(4, 1050, false));
        assert!(!use_popup(4, 1050, true));
        assert!(!use_popup(3, 1050, false));
        let screen = RECT { left: -1600, top: -200, right: 0, bottom: 800 };
        assert_eq!(position(screen, POINT { x: -3, y: -195 }, 200, 50, 22), (-204,-173));
        assert_eq!(position(screen, POINT { x: -1598, y: 790 }, 200, 50, 22), (-1596,718));
    }
}
