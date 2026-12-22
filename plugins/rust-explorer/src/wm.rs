//! Central WM_APP message registry, typed boxed-payload delivery, and listing epoch.
//!
//! Every `WM_APP + N` ID in rust-explorer is declared once here so IDs cannot collide across modules.
//! Boxed cross-thread and deferred UI payloads travel through `Msg<T>`, which boxes on post, reclaims
//! the allocation automatically if `PostMessageW` fails, and unboxes with the matching type on receipt.

use std::{
    marker::PhantomData,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub(crate) const WM_GO: u32 = WM_APP + 1; // address bar: Enter (wp 13) / Esc (wp 27)
pub(crate) const WM_THUMB: u32 = WM_APP + 2; // worker -> UI: wp = Box<(era, row, HBITMAP)>
pub(crate) const WM_NAV: u32 = WM_APP + 3; // wp: 1 back, 2 forward, 3 properties, 4 up, 5 address bar
pub(crate) const WM_UI: u32 = WM_APP + 4; // chrome -> window: wp = action (see Hit), lp = tab index
pub(crate) const WM_JOB: u32 = WM_APP + 5; // jobs.rs worker finished: wp = Box<jobs::JobDone>
pub(crate) const WM_SHELL_SELECT: u32 = WM_APP + 6; // shell RPC thread -> UI: wp = Box<PathBuf>
pub(crate) const WM_DIRSIZE: u32 = WM_APP + 7; // folder-size worker -> UI: wp = Box<(era, folder name, time, bytes)> (#147)
pub(crate) const WM_SELECT: u32 = WM_APP + 8; // wp = Box<String>: row to select once the window is up (/select)
pub(crate) const WM_DESKCHANGED: u32 = WM_APP + 9; // something appeared or vanished on the desktop
pub(crate) const WM_TAB: u32 = WM_APP + 10; // wp = Box<String>: "folder\0file to select" from another rust-explorer
pub(crate) const WM_RETRY: u32 = WM_APP + 11; // a rename refused for bad characters: explain and reopen its editor (#683)
pub(crate) const WM_CLIPCUE: u32 = WM_APP + 12; // posted by WM_CLIPBOARDUPDATE: read the clipboard again
pub(crate) const WM_RENAMED: u32 = WM_APP + 13; // rename finished: wp = Box<(row, name)>
pub(crate) const WM_SEARCH: u32 = WM_APP + 14; // background local/network search worker -> UI: wp = Box<finding::SearchStep>
pub(crate) const WM_IMAGE: u32 = WM_APP + 20; // preview worker -> list: wp = hover seq, lp = HBITMAP
pub(crate) const WM_DESK_RENDER: u32 = WM_APP + 30; // desktop compositor dirty-rect render trigger
pub(crate) const WM_APPS: u32 = WM_APP + 31; // appchooser worker -> window: full list is waiting in inbox
pub(crate) const WM_KEYSTEP: u32 = WM_APP + 32; // appchooser search field -> window: wp = virtual key
pub(crate) const WM_LABEL_FULL: u32 = WM_APP + 40; // thumbnail rename box: wp = Box<(Vec<u16>, usize)> whole name + stem len
pub(crate) const WM_NET: u32 = WM_APP + 41; // network share login worker -> UI: wp = Box<(path, reached)> (#23)
pub(crate) const WM_DESTHUMB: u32 = WM_APP + 42; // desktop thumbnail worker -> UI: wp = Box<desk_thumbs::ThumbResult> (#1109)
pub(crate) const WM_TAB_DRAG: u32 = WM_APP + 43; // a tab dragged from another explorer is over this window: wp = screen x, lp = screen y; result = insert slot + 1, or 0
pub(crate) const WM_TAB_DRAG_LEAVE: u32 = WM_APP + 44; // that drag left this window
pub(crate) const WM_TAB_MOVE: u32 = WM_APP + 45; // wp = Box<(slot, folder)>: the tab dropped here becomes a tab of this window
pub(crate) const WM_LOOK: u32 = WM_APP + 46; // pictures are missing on screen: tell thumbq.rs which rows those are (wp: one of them)
pub(crate) const WM_PREVIEW: u32 = WM_APP + 47; // details preview worker -> pane: picture or icon waiting in PREVIEW_DONE

/// Typed handle for a `WM_APP` message whose `WPARAM` carries an owned `Box<T>`.
pub(crate) struct Msg<T> {
    pub(crate) id: u32,
    _payload: PhantomData<fn(T) -> T>,
}

impl<T> Copy for Msg<T> {}
impl<T> Clone for Msg<T> {
    fn clone(&self) -> Self { *self }
}

impl<T> Msg<T> {
    pub(crate) const fn new(id: u32) -> Self {
        Self { id, _payload: PhantomData }
    }

    /// Posts `payload` to `hwnd` in `WPARAM`. Rejects null `hwnd` (which Win32 would post to the calling thread) and
    /// reclaims the allocation on `PostMessageW` failure, returning `Err(payload)`.
    pub(crate) fn post(self, hwnd: isize, payload: T) -> Result<(), T> {
        if hwnd == 0 {
            return Err(payload);
        }
        self.post_with(payload, |id, raw| unsafe { PostMessageW(hwnd as HWND, id, raw, 0) != 0 })
    }

    /// Core delivery seam: boxes `payload`, invokes `send(id, raw)`, and reclaims the box on failure.
    fn post_with<F: FnOnce(u32, usize) -> bool>(self, payload: T, send: F) -> Result<(), T> {
        let raw = Box::into_raw(Box::new(payload));
        if send(self.id, raw as usize) {
            Ok(())
        } else {
            Err(unsafe { *Box::from_raw(raw) })
        }
    }

    /// Reclaims the `Box<T>` posted via `self.post(...)` from the message handler's `WPARAM`.
    ///
    /// # Safety
    /// `raw` must be the exact `WPARAM` delivered by a matching `self.post` call and must be taken once.
    pub(crate) unsafe fn take(self, raw: usize) -> T {
        unsafe { *Box::from_raw(raw as *mut T) }
    }
}

pub(crate) const THUMB: Msg<(u32, usize, isize)> = Msg::new(WM_THUMB);
pub(crate) const JOB: Msg<crate::jobs::JobDone> = Msg::new(WM_JOB);
pub(crate) const SHELL_SELECT: Msg<PathBuf> = Msg::new(WM_SHELL_SELECT);
pub(crate) const DIRSIZE: Msg<(u32, String, u64, u64)> = Msg::new(WM_DIRSIZE);
pub(crate) const SELECT: Msg<String> = Msg::new(WM_SELECT);
pub(crate) const TAB: Msg<String> = Msg::new(WM_TAB);
pub(crate) const RENAMED: Msg<(usize, String)> = Msg::new(WM_RENAMED);
pub(crate) const SEARCH: Msg<crate::finding::SearchStep> = Msg::new(WM_SEARCH);
pub(crate) const LABEL_FULL: Msg<(Vec<u16>, usize)> = Msg::new(WM_LABEL_FULL);
pub(crate) const NET: Msg<(PathBuf, bool)> = Msg::new(WM_NET);
pub(crate) const DESTHUMB: Msg<crate::desk_thumbs::ThumbResult> = Msg::new(WM_DESTHUMB);

/// Wrapping generation counter shared between UI state and background workers.
pub(crate) struct Epoch(AtomicU32);

impl Epoch {
    pub(crate) const fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    pub(crate) fn current(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn bump(&self) -> u32 {
        self.0.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }

    pub(crate) fn is_live(&self, era: u32) -> bool {
        self.current() == era
    }
}

/// Active folder listing epoch; bumped on every new listing or window destroy so stale workers drop their results.
pub(crate) static LISTING: Epoch = Epoch::new();

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::{Arc, atomic::AtomicUsize};

    #[test]
    fn wm_app_ids_are_unique() {
        let ids: &[(&str, u32)] = &[
            ("WM_GO", WM_GO),
            ("WM_THUMB", WM_THUMB),
            ("WM_NAV", WM_NAV),
            ("WM_UI", WM_UI),
            ("WM_JOB", WM_JOB),
            ("WM_SHELL_SELECT", WM_SHELL_SELECT),
            ("WM_DIRSIZE", WM_DIRSIZE),
            ("WM_SELECT", WM_SELECT),
            ("WM_DESKCHANGED", WM_DESKCHANGED),
            ("WM_TAB", WM_TAB),
            ("WM_RETRY", WM_RETRY),
            ("WM_CLIPCUE", WM_CLIPCUE),
            ("WM_RENAMED", WM_RENAMED),
            ("WM_SEARCH", WM_SEARCH),
            ("WM_IMAGE", WM_IMAGE),
            ("WM_DESK_RENDER", WM_DESK_RENDER),
            ("WM_APPS", WM_APPS),
            ("WM_KEYSTEP", WM_KEYSTEP),
            ("WM_LABEL_FULL", WM_LABEL_FULL),
            ("WM_NET", WM_NET),
            ("WM_DESTHUMB", WM_DESTHUMB),
            ("WM_TAB_DRAG", WM_TAB_DRAG),
            ("WM_TAB_DRAG_LEAVE", WM_TAB_DRAG_LEAVE),
            ("WM_TAB_MOVE", WM_TAB_MOVE),
            ("WM_LOOK", WM_LOOK),
            ("WM_PREVIEW", WM_PREVIEW),
        ];
        let mut seen = HashSet::new();
        for &(name, id) in ids {
            assert!((WM_APP..0xC000).contains(&id), "{name} ({id:#x}) is outside the WM_APP range");
            assert!(seen.insert(id), "duplicate WM_APP id {id:#x} for {name}");
        }
    }

    #[test]
    fn msg_post_and_take_round_trips() {
        let mut delivered = None;
        let res = SELECT.post_with("hello.txt".to_string(), |id, raw| {
            delivered = Some((id, raw));
            true
        });
        assert!(res.is_ok());
        let (id, raw) = delivered.expect("sink should receive message");
        assert_eq!(id, WM_SELECT);
        let got = unsafe { SELECT.take(raw) };
        assert_eq!(got, "hello.txt");
    }

    #[test]
    fn msg_post_failure_reclaims_payload_without_leak() {
        struct DropCount(Arc<AtomicUsize>);
        impl Drop for DropCount {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let msg: Msg<DropCount> = Msg::new(WM_APP + 99);
        let res = msg.post_with(DropCount(drops.clone()), |_, _| false);
        assert!(res.is_err());
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        drop(res);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn msg_post_rejects_null_hwnd_and_reclaims_payload() {
        let res = SELECT.post(0, "never-leaked.txt".to_string());
        assert_eq!(res.unwrap_err(), "never-leaked.txt");
    }

    #[test]
    fn epoch_bump_invalidates_prior_era() {
        let epoch = Epoch::new();
        let e0 = epoch.current();
        assert!(epoch.is_live(e0));
        let e1 = epoch.bump();
        assert_ne!(e0, e1);
        assert!(!epoch.is_live(e0));
        assert!(epoch.is_live(e1));
    }
}
