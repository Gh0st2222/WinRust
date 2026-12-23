//! The desktop behind the liquid glass, taken with DXGI Desktop Duplication.
//!
//! A GDI copy of the screen (`GetDC(null)` + BitBlt) can hand back stale or blank pixels for GPU-composited content:
//! Wallpaper Engine's live wallpaper, video, hardware overlays, flip-model windows. The glass made from that copy then
//! showed an old or fake background. Desktop Duplication returns the composed image the monitor is showing. When it is
//! not available (no card, remote session, output lost) `capture` answers None and the caller keeps its GDI copy.

use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};

struct Out {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    frames: Option<IDXGIOutputDuplication>, // None: lost (a display mode change, the secure desktop), retried later
    desktop: RECT,                          // the monitor in screen pixels
    last: Option<ID3D11Texture2D>,          // the monitor as it was last composed (the pointer is not part of it)
    staging: Option<(u32, u32, ID3D11Texture2D)>,
    tried: Instant,
}

struct State {
    outs: Vec<Out>,
    built: bool,
    dead: bool,    // no duplication in this session: do not try again
    fresh: bool,   // the next capture needs a frame taken after this moment (a window was hidden from capture)
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { outs: Vec::new(), built: false, dead: false, fresh: false }) };
}

/// The next `capture` must wait for a frame composed after now: the caller has just changed what a capture shows
/// (the bar hides itself from captures while its own backdrop is taken).
pub(crate) fn fresh() {
    STATE.with(|s| s.borrow_mut().fresh = true);
}

/// The composed desktop of `(left, top, w, h)`, row by row (BGRA in a u32 each), or None when duplication is unavailable.
pub(crate) fn capture(left: i32, top: i32, w: i32, h: i32) -> Option<Vec<u32>> {
    if w <= 0 || h <= 0 {
        return None;
    }
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.dead {
            return None;
        }
        if !st.built {
            st.built = true;
            match build() {
                Some(o) => st.outs = o,
                None => {
                    st.dead = true;
                    return None;
                }
            }
        }
        let fresh = std::mem::take(&mut st.fresh);
        let mut dst = vec![0u32; (w * h) as usize];
        let (al, at, ar, ab) = (left, top, left + w, top + h);
        let mut covered = false;
        for o in st.outs.iter_mut() {
            let (ix0, iy0) = (al.max(o.desktop.left), at.max(o.desktop.top));
            let (ix1, iy1) = (ar.min(o.desktop.right), ab.min(o.desktop.bottom));
            if ix0 >= ix1 || iy0 >= iy1 {
                continue;
            }
            let want_new = fresh || o.last.is_none();
            // The first frame after DuplicateOutput is the whole screen as it is; some drivers announce an empty one
            // first. After `fresh` the frame must be newer than the change, or the copy would still show the old one.
            let mut got = false;
            for _ in 0..(if want_new { 8 } else { 1 }) {
                if unsafe { update(o, if want_new { 60 } else { 0 }) } {
                    got = true;
                    break;
                }
            }
            if o.last.is_none() || (want_new && !got) {
                continue;
            }
            let (pw, ph) = ((ix1 - ix0) as u32, (iy1 - iy0) as u32);
            if let Some(px) = unsafe { read(o, (ix0 - o.desktop.left) as u32, (iy0 - o.desktop.top) as u32, pw, ph) } {
                let (off_x, off_y) = ((ix0 - al) as usize, (iy0 - at) as usize);
                let w = w as usize;
                for y in 0..ph as usize {
                    let row = &px[y * pw as usize..(y + 1) * pw as usize];
                    dst[(off_y + y) * w + off_x..(off_y + y) * w + off_x + pw as usize].copy_from_slice(row);
                }
                covered = true;
            }
        }
        covered.then_some(dst)
    })
}

fn hit(r: &RECT, area: &RECT) -> bool {
    r.left < area.right && r.right > area.left && r.top < area.bottom && r.bottom > area.top
}

/// True when the desktop inside `(left, top, w, h)` changed since the last look (DXGI dirty / moved rectangles);
/// the new frame is taken into the cache so the next capture needs no second frame. Costs almost nothing while the
/// desktop rests: AcquireNextFrame just answers WAIT_TIMEOUT then.
/// `exclude`: a rect (the bar itself) whose own changes do not count: only what shows around it does.
pub(crate) fn changed_in(left: i32, top: i32, w: i32, h: i32, exclude: Option<(i32, i32, i32, i32)>) -> bool {
    if w <= 0 || h <= 0 {
        return false;
    }
    let inside = |r: &RECT| -> bool {
        match exclude {
            Some((ex, ey, ew, eh)) => r.left >= ex && r.top >= ey && r.right <= ex + ew && r.bottom <= ey + eh,
            None => false,
        }
    };
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.dead {
            return false;
        }
        if !st.built {
            st.built = true;
            match build() {
                Some(o) => st.outs = o,
                None => {
                    st.dead = true;
                    return false;
                }
            }
        }
        let area = RECT { left, top, right: left + w, bottom: top + h };
        let mut changed = false;
        for o in st.outs.iter_mut() {
            if !hit(&area, &o.desktop) {
                continue;
            }
            if o.frames.is_none() {
                if o.tried.elapsed() > Duration::from_millis(250) {
                    o.tried = Instant::now();
                    let (mw, mh) = ((o.desktop.right - o.desktop.left) as u32, (o.desktop.bottom - o.desktop.top) as u32);
                    o.frames = unsafe { o.output.DuplicateOutput(&o.device) }.ok().filter(|f| {
                        let d = unsafe { f.GetDesc().ModeDesc };
                        (d.Width, d.Height) == (mw, mh)
                    });
                }
                continue;
            }
            let frames = o.frames.clone().unwrap();
            let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            let Err(e) = (unsafe { frames.AcquireNextFrame(0, &mut info, &mut res) }) else {
                if info.LastPresentTime != 0 {
                    let mut touched = true;
                    let local = RECT { left: area.left - o.desktop.left, top: area.top - o.desktop.top, right: area.right - o.desktop.left, bottom: area.bottom - o.desktop.top };
                    if info.TotalMetadataBufferSize > 0 {
                        let mut rects: Vec<RECT> = vec![RECT::default(); info.TotalMetadataBufferSize as usize / size_of::<RECT>() + 2];
                        let mut got = 0u32;
                        if unsafe { frames.GetFrameDirtyRects((rects.len() * size_of::<RECT>()) as u32, rects.as_mut_ptr(), &mut got) }.is_ok() && got > 0 {
                            let n = (got as usize / size_of::<RECT>()).min(rects.len());
                            touched = rects[..n].iter().any(|r| !inside(r) && (hit(r, &local) || hit(r, &area)));
                        }
                        if !touched {
                            let mut moves: Vec<DXGI_OUTDUPL_MOVE_RECT> = vec![DXGI_OUTDUPL_MOVE_RECT::default(); info.TotalMetadataBufferSize as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>() + 2];
                            let mut mgot = 0u32;
                            if unsafe { frames.GetFrameMoveRects((moves.len() * size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32, moves.as_mut_ptr(), &mut mgot) }.is_ok() && mgot > 0 {
                                let n = (mgot as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()).min(moves.len());
                                touched = moves[..n].iter().any(|mv| {
                                    let d = mv.DestinationRect;
                                    let src = RECT { left: mv.SourcePoint.x, top: mv.SourcePoint.y, right: mv.SourcePoint.x + (d.right - d.left), bottom: mv.SourcePoint.y + (d.bottom - d.top) };
                                    !inside(&d) && (hit(&d, &local) || hit(&d, &area)) || !inside(&src) && (hit(&src, &local) || hit(&src, &area))
                                });
                            }
                        }
                    }
                    if let Some(t) = res.and_then(|r: IDXGIResource| r.cast::<ID3D11Texture2D>().ok()) {
                        let (mw, mh) = ((o.desktop.right - o.desktop.left) as u32, (o.desktop.bottom - o.desktop.top) as u32);
                        let fits = o.last.as_ref().is_some_and(|l| {
                            let mut d = D3D11_TEXTURE2D_DESC::default();
                            unsafe { l.GetDesc(&mut d) };
                            (d.Width, d.Height) == (mw, mh)
                        });
                        if !fits {
                            o.last = unsafe { plain_texture(&o.device, mw, mh) }.ok();
                        }
                        if let Some(last) = &o.last {
                            let all = D3D11_BOX { left: 0, top: 0, front: 0, right: mw, bottom: mh, back: 1 };
                            unsafe { o.ctx.CopySubresourceRegion(last, 0, 0, 0, 0, &t, 0, Some(&all)) };
                        }
                    }
                    changed |= touched;
                }
                if unsafe { frames.ReleaseFrame() }.is_err() {
                    o.frames = None;
                    o.tried = Instant::now();
                }
                continue;
            };
            if e.code() != DXGI_ERROR_WAIT_TIMEOUT {
                o.frames = None;
                o.tried = Instant::now();
            }
        }
        changed
    })
}

unsafe fn create_device(adapter: &IDXGIAdapter1) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    // looked up by hand: the bar must not load Direct3D at every start
    let dll = unsafe { LoadLibraryExW(crate::wide("d3d11.dll").as_ptr(), std::ptr::null_mut(), 0x800) };
    if dll.is_null() {
        return None;
    }
    type Create = unsafe extern "system" fn(*mut std::ffi::c_void, i32, isize, u32, *const i32, u32, u32, *mut Option<ID3D11Device>, *mut i32, *mut Option<ID3D11DeviceContext>) -> windows::core::HRESULT;
    let create: Create = unsafe { std::mem::transmute(GetProcAddress(dll, c"D3D11CreateDevice".as_ptr().cast())?) };
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let level = D3D_FEATURE_LEVEL_11_0.0;
    let (mut device, mut ctx) = (None, None);
    unsafe { create(adapter.as_raw(), D3D_DRIVER_TYPE_UNKNOWN.0, 0, flags.0, &level, 1, D3D11_SDK_VERSION, &mut device, std::ptr::null_mut(), &mut ctx) }
        .ok()
        .ok()?;
    Some((device?, ctx?))
}

fn build() -> Option<Vec<Out>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut outs = Vec::new();
    for a in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else { break };
        for o in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else { break };
            let Ok(d) = (unsafe { output.GetDesc() }) else { continue };
            let m = d.DesktopCoordinates;
            if m.right <= m.left || m.bottom <= m.top {
                continue;
            }
            let Ok(output1) = output.cast::<IDXGIOutput1>() else { continue };
            let Some((device, ctx)) = (unsafe { create_device(&adapter) }) else { continue };
            let frames = unsafe { output1.DuplicateOutput(&device) }.ok();
            outs.push(Out { device, ctx, output: output1, frames, desktop: m, last: None, staging: None, tried: Instant::now() });
        }
    }
    (!outs.is_empty()).then_some(outs)
}

/// Takes what changed on the screen into `last`. False when nothing did.
unsafe fn update(o: &mut Out, wait_ms: u32) -> bool {
    let Some(frames) = o.frames.clone() else {
        if o.tried.elapsed() > Duration::from_millis(250) {
            o.tried = Instant::now();
            let (mw, mh) = ((o.desktop.right - o.desktop.left) as u32, (o.desktop.bottom - o.desktop.top) as u32);
            // another display mode: the output may be a different size now, so the old picture stays until it fits again
            o.frames = unsafe { o.output.DuplicateOutput(&o.device) }.ok().filter(|f| {
                let d = unsafe { f.GetDesc().ModeDesc };
                (d.Width, d.Height) == (mw, mh)
            });
        }
        return false;
    };
    let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
    if let Err(e) = unsafe { frames.AcquireNextFrame(wait_ms, &mut info, &mut res) } {
        if e.code() != DXGI_ERROR_WAIT_TIMEOUT {
            o.frames = None;
            o.tried = Instant::now();
        }
        return false;
    }
    let mut new = false;
    // LastPresentTime 0: only the pointer moved
    if info.LastPresentTime != 0 {
        if let Some(t) = res.and_then(|r: IDXGIResource| r.cast::<ID3D11Texture2D>().ok()) {
            let (mw, mh) = ((o.desktop.right - o.desktop.left) as u32, (o.desktop.bottom - o.desktop.top) as u32);
            let fits = o.last.as_ref().is_some_and(|l| {
                let mut d = D3D11_TEXTURE2D_DESC::default();
                unsafe { l.GetDesc(&mut d) };
                (d.Width, d.Height) == (mw, mh)
            });
            if !fits {
                o.last = unsafe { plain_texture(&o.device, mw, mh) }.ok();
            }
            if let Some(last) = &o.last {
                let all = D3D11_BOX { left: 0, top: 0, front: 0, right: mw, bottom: mh, back: 1 };
                unsafe { o.ctx.CopySubresourceRegion(last, 0, 0, 0, 0, &t, 0, Some(&all)) };
                new = true;
            }
        }
    }
    if unsafe { frames.ReleaseFrame() }.is_err() {
        o.frames = None;
        o.tried = Instant::now();
    }
    new
}

/// A piece of `last` read back to the CPU.
unsafe fn read(o: &mut Out, sx: u32, sy: u32, w: u32, h: u32) -> Option<Vec<u32>> {
    let last = o.last.as_ref()?;
    let staging = match &o.staging {
        Some((sw, sh, t)) if *sw == w && *sh == h => t.clone(),
        _ => {
            let t = unsafe { staging_texture(&o.device, w, h) }.ok()?;
            o.staging = Some((w, h, t.clone()));
            t
        }
    };
    let part = D3D11_BOX { left: sx, top: sy, front: 0, right: sx + w, bottom: sy + h, back: 1 };
    unsafe { o.ctx.CopySubresourceRegion(&staging, 0, 0, 0, 0, last, 0, Some(&part)) };
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { o.ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }.ok()?;
    let mut out = vec![0u32; (w * h) as usize];
    let (pitch, src) = (mapped.RowPitch as usize, mapped.pData as *const u8);
    for y in 0..h as usize {
        unsafe { std::ptr::copy_nonoverlapping(src.add(y * pitch) as *const u32, out.as_mut_ptr().add(y * w as usize), w as usize) };
    }
    unsafe { o.ctx.Unmap(&staging, 0) };
    Some(out)
}

fn desc(w: u32, h: u32, usage: D3D11_USAGE, cpu: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: usage,
        BindFlags: 0,
        CPUAccessFlags: cpu,
        MiscFlags: 0,
    }
}

unsafe fn plain_texture(device: &ID3D11Device, w: u32, h: u32) -> Result<ID3D11Texture2D> {
    let mut t = None;
    unsafe { device.CreateTexture2D(&desc(w, h, D3D11_USAGE_DEFAULT, 0), None, Some(&mut t))? };
    t.ok_or_else(windows::core::Error::empty)
}

unsafe fn staging_texture(device: &ID3D11Device, w: u32, h: u32) -> Result<ID3D11Texture2D> {
    let mut t = None;
    unsafe { device.CreateTexture2D(&desc(w, h, D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32), None, Some(&mut t))? };
    t.ok_or_else(windows::core::Error::empty)
}
