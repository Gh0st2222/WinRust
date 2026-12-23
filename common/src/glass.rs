//! Frosted glass behind an app window of the Oxid style.
//!
//! The apps paint their client area with GDI/GDI+ on an opaque surface, so a window cannot be per-pixel transparent
//! (DWM's acrylic erases GDI-painted content). Instead the desktop behind the window is copied, blurred and tinted and
//! painted as the window's background; the app's own drawing goes on top of it. The dock's glass (rust-glass in
//! topbar) adds refraction and rim light; here the blur is cheap on purpose: a background thread copies the desktop
//! behind each glass window every tick and the UI thread only blits the ready picture when it changed.
//!
//! Capture: DXGI Desktop Duplication (the composed desktop, as the monitor shows it: GPU windows, live wallpapers),
//! falling back to a GDI copy of the screen when duplication is not available.
#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::RECT as WRECT,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{ClientToScreen, *},
    System::{
        LibraryLoader::{GetProcAddress, LoadLibraryExW},
        Performance::QueryPerformanceCounter,
    },
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::{
            GA_ROOT, GWL_EXSTYLE, GetAncestor, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
            SetWindowDisplayAffinity, WM_NCDESTROY, WS_EX_TOPMOST,
        },
    },
};

// ---- capture: DXGI Desktop Duplication ----

struct Out {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    frames: Option<IDXGIOutputDuplication>, // None: lost (a display mode change, the secure desktop), retried later
    desktop: WRECT,
    last: Option<ID3D11Texture2D>,
    staging: Option<(u32, u32, ID3D11Texture2D)>,
    tried: Instant,
}

struct State {
    outs: Vec<Out>,
    built: bool,
    dead: bool,
    fresh: Option<i64>, // the next capture needs a frame presented after this QPC moment (a window was hidden from capture)
}

// One duplication per process: a second DuplicateOutput on the same output fails (E_INVALIDARG), so the UI thread
// (paint / refresh) and the background watch share this state.
static STATE: std::sync::OnceLock<std::sync::Mutex<State>> = std::sync::OnceLock::new();

fn state() -> &'static std::sync::Mutex<State> {
    STATE.get_or_init(|| std::sync::Mutex::new(State { outs: Vec::new(), built: false, dead: false, fresh: None }))
}

/// The next capture must return a frame presented after now: frames composed before a WDA toggle still show the window.
fn fresh() {
    let mut c = 0i64;
    unsafe { QueryPerformanceCounter(&mut c) };
    if let Ok(mut s) = state().lock() {
        s.fresh = Some(c);
    }
}

fn dbg(s: String) {
    use std::io::Write;
    if let Some(f) = std::env::var_os("WR_GLASS_DEBUG") {
        if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let _ = writeln!(o, "{s}");
        }
    }
}

/// The composed desktop of `(left, top, w, h)`, row by row (BGRA in a u32 each), or None when duplication is unavailable.
/// `poll`: a backdrop watch (see `worker`) - the frame that leaves a just-hidden window out arrives at the next
/// composition (~16 ms), so the watch waits for it with a short blocking wait (the background thread can afford it);
/// otherwise up to half a second.
fn capture(left: i32, top: i32, w: i32, h: i32, poll: bool) -> Option<Vec<u32>> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut guard = state().lock().ok()?;
    {
        let st = &mut *guard;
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
        let fresh_at = st.fresh.take();
        let mut dst = vec![0u32; (w * h) as usize];
        let (al, at, ar, ab) = (left, top, left + w, top + h);
        let mut covered = false;
        for o in st.outs.iter_mut() {
            let (ix0, iy0) = (al.max(o.desktop.left), at.max(o.desktop.top));
            let (ix1, iy1) = (ar.min(o.desktop.right), ab.min(o.desktop.bottom));
            if ix0 >= ix1 || iy0 >= iy1 {
                continue;
            }
            let want_new = fresh_at.is_some() || o.last.is_none();
            // The first frame after DuplicateOutput is the whole screen as it is; some drivers announce an empty one
            // first. After `fresh` the frame must be newer than the change, or the copy would still show the old one.
            let mut got = false;
            if want_new && poll {
                // wait for a frame presented after the WDA toggle: the queued one may still show the window
                let t0 = std::time::Instant::now();
                while t0.elapsed() < Duration::from_millis(60) {
                    if unsafe { update(o, 25, fresh_at) } {
                        got = true;
                        break;
                    }
                }
            } else {
                for _ in 0..(if want_new { 8 } else { 1 }) {
                    if unsafe { update(o, if want_new { 60 } else { 0 }, fresh_at) } {
                        got = true;
                        break;
                    }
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
    }
}

unsafe fn create_device(adapter: &IDXGIAdapter1) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let dll_name: Vec<u16> = "d3d11.dll\0".encode_utf16().collect();
    let dll = unsafe { LoadLibraryExW(dll_name.as_ptr(), std::ptr::null_mut(), 0x800) };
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
            let frames = match unsafe { output1.DuplicateOutput(&device) } {
                Ok(f) => Some(f),
                Err(e) => {
                    dbg(format!("dup build fail {e:?}"));
                    None
                }
            };
            outs.push(Out { device, ctx, output: output1, frames, desktop: m, last: None, staging: None, tried: Instant::now() });
        }
    }
    (!outs.is_empty()).then_some(outs)
}

unsafe fn update(o: &mut Out, wait_ms: u32, min_present: Option<i64>) -> bool {
    let Some(frames) = o.frames.clone() else {
        if o.tried.elapsed() > Duration::from_millis(250) {
            o.tried = Instant::now();
            let (mw, mh) = ((o.desktop.right - o.desktop.left) as u32, (o.desktop.bottom - o.desktop.top) as u32);
            o.frames = match unsafe { o.output.DuplicateOutput(&o.device) } {
                Ok(f) => {
                    let d = unsafe { f.GetDesc().ModeDesc };
                    ((d.Width, d.Height) == (mw, mh)).then_some(f)
                }
                Err(e) => {
                    dbg(format!("dup retry fail {e:?}"));
                    None
                }
            };
        }
        return false;
    };
    let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
    if let Err(e) = unsafe { frames.AcquireNextFrame(wait_ms, &mut info, &mut res) } {
        dbg(format!("acq err wait={wait_ms} {e:?}"));
        if e.code() != DXGI_ERROR_WAIT_TIMEOUT {
            o.frames = None;
            o.tried = Instant::now();
        }
        return false;
    }
    let mut new = false;
    // LastPresentTime 0: only the pointer moved; a frame older than the WDA toggle still shows the window
    if info.LastPresentTime != 0 && min_present.is_none_or(|t| info.LastPresentTime >= t) {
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

/// A GDI copy of the screen, for when duplication is not there.
unsafe fn grab_gdi(left: i32, top: i32, w: i32, h: i32) -> Vec<u32> {
    let sdc = unsafe { GetDC(std::ptr::null_mut()) };
    if sdc.is_null() {
        return vec![0; (w * h) as usize];
    }
    let dc = unsafe { CreateCompatibleDC(sdc) };
    let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..unsafe { std::mem::zeroed() } };
    let mut bits = std::ptr::null_mut();
    let bmp = unsafe { CreateDIBSection(sdc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0) };
    let px = if !dc.is_null() && !bmp.is_null() && !bits.is_null() {
        let old = unsafe { SelectObject(dc, bmp) };
        unsafe { BitBlt(dc, 0, 0, w, h, sdc, left, top, SRCCOPY) };
        unsafe { GdiFlush() };
        let px = unsafe { std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec() };
        unsafe { SelectObject(dc, old) };
        px
    } else {
        vec![0; (w * h) as usize]
    };
    if !bmp.is_null() {
        unsafe { DeleteObject(bmp) };
    }
    if !dc.is_null() {
        unsafe { DeleteDC(dc) };
    }
    unsafe { ReleaseDC(std::ptr::null_mut(), sdc) };
    px
}

// ---- the frosted picture ----

/// Blur (box blur twice, at 1/8 size) and tint `src` with the style's background and a faint accent light from the
/// top. Integer arithmetic: this runs whenever the desktop behind the window changes, so it has to stay a couple of
/// milliseconds for a full window. Returns `w * h` opaque pixels.
/// `top0`/`hh`: the pane's first row and the height of the whole glass it belongs to (the title bar and the body of one
/// window share the light-from-the-top gradient, so the two panes meet without a seam).
fn frost_span(src: &[u32], w: usize, h: usize, top0: i32, hh: i32) -> Vec<u32> {
    let p = crate::style::pal();
    let light = crate::style::style().light();
    let (bg, accent) = (p.bg, p.accent);
    const S: usize = 8;
    let (sw, sh) = (w.div_ceil(S).max(1), h.div_ceil(S).max(1));
    let mut small = vec![[0u32; 3]; sw * sh];
    for sy in 0..sh {
        for sx in 0..sw {
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for y in sy * S..((sy + 1) * S).min(h) {
                for x in sx * S..((sx + 1) * S).min(w) {
                    let c = src[y * w + x];
                    r += c >> 16 & 255;
                    g += c >> 8 & 255;
                    b += c & 255;
                    n += 1;
                }
            }
            if n > 0 {
                small[sy * sw + sx] = [r / n, g / n, b / n];
            }
        }
    }
    const RAD: i32 = 2;
    let span = (2 * RAD + 1) as u32;
    for _ in 0..2 {
        let mut tmp = small.clone();
        for y in 0..sh {
            for x in 0..sw {
                let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
                for dx in -RAD..=RAD {
                    let xx = (x as i32 + dx).clamp(0, sw as i32 - 1) as usize;
                    let c = small[y * sw + xx];
                    r += c[0];
                    g += c[1];
                    b += c[2];
                }
                tmp[y * sw + x] = [r / span, g / span, b / span];
            }
        }
        let mut tmp2 = tmp.clone();
        for y in 0..sh {
            for x in 0..sw {
                let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
                for dy in -RAD..=RAD {
                    let yy = (y as i32 + dy).clamp(0, sh as i32 - 1) as usize;
                    let c = tmp[yy * sw + x];
                    r += c[0];
                    g += c[1];
                    b += c[2];
                }
                tmp2[y * sw + x] = [r / span, g / span, b / span];
            }
        }
        small = tmp2;
    }
    // COLORREF is 0x00BBGGRR
    let base = [(bg >> 16 & 255) as i32, (bg >> 8 & 255) as i32, (bg & 255) as i32];
    let lit = [(accent >> 16 & 255) as i32, (accent >> 8 & 255) as i32, (accent & 255) as i32];
    let tint = if light { 92 } else { 66 }; // of 256: how much of the blurred desktop shows through the style's background
    let tint_i = 256 - tint;
    // bilinear taps: (index, index+1, weight 0..256) per output column and row
    let taps = |n: usize, sn: usize| -> Vec<(usize, usize, i32)> {
        (0..n)
            .map(|i| {
                let f = ((i as i32 * 2 + 1) * 256 - S as i32 * 256) / (2 * S as i32);
                let f = f.clamp(0, (sn as i32 - 1) * 256);
                let i0 = (f >> 8) as usize;
                (i0, (i0 + 1).min(sn - 1), f & 255)
            })
            .collect()
    };
    let xs = taps(w, sw);
    let ys = taps(h, sh);
    let mut out = vec![0u32; w * h];
    for (y, &(y0, y1, wy)) in ys.iter().enumerate() {
        let (r0, r1) = (y0 * sw, y1 * sw);
        let t = 256 - (((top0 as i64 + y as i64) * 256 / hh.max(1) as i64).clamp(0, 256)) as i32;
        let glow = t * t * 14 / (256 * 256); // of 256: a faint accent light from the top
        let glow_i = 256 - glow;
        let dst = &mut out[y * w..(y + 1) * w];
        for (x, &(x0, x1, wx)) in xs.iter().enumerate() {
            let (a, b, c, d) = (small[r0 + x0], small[r0 + x1], small[r1 + x0], small[r1 + x1]);
            let mut px = 0xFF00_0000u32;
            for k in 0..3 {
                let top = a[k] as i32 * (256 - wx) + b[k] as i32 * wx;
                let bot = c[k] as i32 * (256 - wx) + d[k] as i32 * wx;
                let s = (top * (256 - wy) + bot * wy) >> 16; // 0..255
                let v = (base[k] * tint_i + s * tint) >> 8;
                let v = (v * glow_i + lit[k] * glow) >> 8;
                px |= (v.clamp(0, 255) as u32) << (16 - 8 * k);
            }
            dst[x] = px;
        }
    }
    out
}

#[derive(Default, Clone)]
struct Entry {
    w: i32, // the window's size when `px` was made
    h: i32,
    rx: i32, // where the window was then (screen pixels)
    ry: i32,
    px: Vec<u32>, // the frosted picture of the whole window (one blur, one light gradient from its top)
    src: Vec<u32>, // the desktop copy the frosted picture was made from
    stale: bool,
    top: isize, // the top-level window (hidden from captures while its backdrop is copied); the cache key
}

thread_local! {
    static CACHE: RefCell<HashMap<isize, Entry>> = RefCell::new(HashMap::new());
    static SCRATCH: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) }; // pane rows cut from the window picture
}

/// The backdrop of `hwnd` changed (the window moved, came to the front, the desktop behind it changed). With real-time
/// glass the watch copies the screen again in the background; otherwise the next `paint` copies it.
pub fn refresh(hwnd: HWND) {
    CACHE.with_borrow_mut(|c| {
        for e in c.values_mut() {
            if e.top == hwnd as isize {
                e.stale = true;
            }
        }
    });
}

/// Paints the frosted desktop behind `hwnd` into `dc` over `r` (device pixels, in the client area).
/// The first call also puts the window under the real-time watch (see `worker`): the backdrop behind it is copied
/// again in the background and, when it changed, frosted and repainted - the UI thread never waits for a copy.
/// The glass picture belongs to the whole top-level window: its title bar, the row under it and the body are
/// rectangles of that one picture (one blur, one light gradient from the window's top), so they meet without a seam.
/// `r` is in client pixels; for a bar above the client edge its y is negative.
pub unsafe fn paint(hwnd: HWND, dc: HDC, r: RECT) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return;
    }
    if !crate::style::glass_cfg().liquid {
        // the glass is switched off: a plain surface in the style's background colour, and no watch
        let p = crate::style::pal();
        let flat = 0xFF00_0000 | (p.bg & 255) << 16 | (p.bg & 0xFF00) | (p.bg >> 16 & 255);
        let px = vec![flat; (w * h) as usize];
        let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..unsafe { std::mem::zeroed() } };
        unsafe { SetDIBitsToDevice(dc, r.left, r.top, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as *const _, &bi, DIB_RGB_COLORS) };
        return;
    }
    let top = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let top = if top.is_null() { hwnd } else { top };
    let key = top as isize;
    unsafe { live(key, top) };
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.len() > 16 {
            cache.retain(|_, e| unsafe { IsWindow(e.top as HWND) != 0 });
        }
        let mut wr: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(top, &mut wr) };
        let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
        if ww <= 0 || wh <= 0 {
            return;
        }
        let n = (ww * wh) as usize;
        let e = cache.entry(key).or_default();
        e.top = key;
        // a freshly frosted picture of the whole window from the watch
        if let Some((pw, ph, px)) = RESULT.get().and_then(|m| m.lock().ok()).and_then(|mut m| m.remove(&key)) {
            if pw == ww && ph == wh && px.len() == n {
                e.w = ww;
                e.h = wh;
                e.px = px;
                e.stale = false;
            }
        }
        // With real-time glass the UI thread never copies the screen: while the watch has not delivered the picture for
        // the window's new place or size yet, the old one is moved/stretched (a drag or resize step takes a few ms, not
        // the ~40 ms of a synchronous capture, and the window keeps up with the pointer). Only the first paint of a
        // window copies at once; without real-time glass `refresh` copies on the next paint.
        let first = e.px.len() != n;
        if !crate::style::glass_cfg().live || first {
            if e.stale || first || e.w != ww || e.h != wh || e.rx != wr.left || e.ry != wr.top {
                e.w = ww;
                e.h = wh;
                e.rx = wr.left;
                e.ry = wr.top;
                let p = crate::style::pal();
                let flat = 0xFF00_0000 | (p.bg & 255) << 16 | (p.bg & 0xFF00) | (p.bg >> 16 & 255);
                match window_frost(top, false) {
                    // the same desktop behind the window as last time: the frosted picture already stands
                    Some((nw, nh, src, full)) if nw == ww && nh == wh && full.len() == n => {
                        if e.src != src || e.px.len() != n {
                            e.px = full;
                            e.src = src;
                        }
                    }
                    _ => {
                        e.px = vec![flat; n];
                        e.src.clear();
                    }
                }
                e.stale = false;
            }
        } else if e.w != ww || e.h != wh {
            // a step of a resize: stretch the old picture until the watch frosts the new backdrop
            e.px = resample(&e.px, e.w, e.h, ww, wh);
            e.w = ww;
            e.h = wh;
            e.rx = wr.left;
            e.ry = wr.top;
            e.src.clear();
            e.stale = false;
        } else {
            e.rx = wr.left;
            e.ry = wr.top;
            e.stale = false; // the watch looks behind the window's new place on its next tick
        }
        // the painted rect's place in the window picture
        let mut pt = POINT { x: r.left, y: r.top };
        unsafe { ClientToScreen(hwnd, &mut pt) };
        let (ox, oy) = (pt.x - wr.left, pt.y - wr.top);
        if ox < 0 || oy < 0 || ox + w > ww || oy + h > wh {
            return;
        }
        let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..unsafe { std::mem::zeroed() } };
        if ox == 0 && oy == 0 && w == ww && h == wh {
            // the whole window is one pane: blit the picture as it is
            unsafe { SetDIBitsToDevice(dc, r.left, r.top, w as u32, h as u32, 0, 0, 0, h as u32, e.px.as_ptr() as *const _, &bi, DIB_RGB_COLORS) };
            return;
        }
        // a pane (title bar, row, body): its rows out of the window picture, into a reusable buffer
        SCRATCH.with(|s| {
            let mut px = s.borrow_mut();
            px.clear();
            px.reserve((w * h) as usize);
            for y in 0..h {
                let a = ((oy + y) * ww + ox) as usize;
                px.extend_from_slice(&e.px[a..a + w as usize]);
            }
            unsafe { SetDIBitsToDevice(dc, r.left, r.top, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as *const _, &bi, DIB_RGB_COLORS) };
        });
    });
}

/// Copies the desktop behind the whole window `top` (its window rect: the title bar sits above the client area)
/// and frosts it once, with one light gradient from the window's top: `(width, height, desktop copy, frosted)`.
fn window_frost(top: HWND, poll: bool) -> Option<(i32, i32, Vec<u32>, Vec<u32>)> {
    let mut wr: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(top, &mut wr) };
    let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
    if ww <= 0 || wh <= 0 {
        return None;
    }
    let src = capture_rect(top, wr.left, wr.top, ww, wh, poll)?;
    let full = frost_span(&src, ww as usize, wh as usize, 0, wh);
    Some((ww, wh, src, full))
}

/// Draws the Oxid glass rim over a finished frame: a soft light edge that follows the window's rounded corners (the
/// dock's glass edge), brighter at the top, with a faint inner glow. Other styles and maximized windows keep their
/// own frame.
pub unsafe fn rim(hwnd: HWND, dc: HDC, r: RECT) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    if crate::style::style() != crate::style::Style::Mac || unsafe { IsZoomed(hwnd) } != 0 {
        return;
    }
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w < 8.0 || h < 8.0 {
        return;
    }
    let p = crate::style::pal();
    let dpi = (unsafe { GetDeviceCaps(dc, LOGPIXELSX as i32) }).max(96) as f32;
    let s = |v: f32| v * dpi / 96.0;
    let rad = if crate::style::glass_cfg().round == 0 { 0.0 } else { (s(8.0) - 0.75).max(0.0) };
    let (x, y, w, h) = (r.left as f32 + 0.5, r.top as f32 + 0.5, w - 1.0, h - 1.0);
    let argb = |c: u32, a: f32| ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    let mix = |a: u32, b: u32, t: f32| -> u32 {
        let ch = |sh: u32| (((a >> sh & 255) as f32 * (1.0 - t) + (b >> sh & 255) as f32 * t) as u32) & 255;
        ch(0) | ch(8) << 8 | ch(16) << 16
    };
    unsafe {
        let mut g: *mut GpGraphics = std::ptr::null_mut();
        if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
            return;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let mut path: *mut GpPath = std::ptr::null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = rad * 2.0;
        if d > 0.5 {
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(path);
        } else {
            GdipAddPathRectangle(path, x, y, w, h);
        }
        // the faint inner glow first, so the light edge stays crisp on top of it
        let mut glow: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen1(argb(p.accent, 0.10), s(3.2), UnitPixel, &mut glow);
        GdipDrawPath(g, glow, path);
        GdipDeletePen(glow);
        // the light edge: a vertical gradient, brighter at the top like light on the dock's glass
        let top = argb(mix(p.accent, p.text, 0.55), 0.62);
        let bot = argb(mix(p.accent, p.bg, 0.25), 0.30);
        let mut br: *mut GpLineGradient = std::ptr::null_mut();
        GdipCreateLineBrushI(&Point { X: 0, Y: r.top }, &Point { X: 0, Y: r.bottom }, top, bot, WrapModeTileFlipXY, &mut br);
        let mut pen: *mut GpPen = std::ptr::null_mut();
        GdipCreatePen2(br as *mut GpBrush, s(1.15), UnitPixel, &mut pen);
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
    }
}

/// The frosted picture `px` (`ow` x `oh`) stretched to `w` x `h` (nearest neighbour): the stand-in for one paint while
/// the window is resized and the watch has not frozen the new backdrop yet.
fn resample(px: &[u32], ow: i32, oh: i32, w: i32, h: i32) -> Vec<u32> {
    let mut out = vec![0u32; (w.max(0) * h.max(0)) as usize];
    if ow <= 0 || oh <= 0 || w <= 0 || h <= 0 || px.len() < (ow * oh) as usize {
        return out;
    }
    for y in 0..h {
        let sy = ((y as i64 * oh as i64) / h as i64) as usize;
        let src = &px[sy * ow as usize..sy * ow as usize + ow as usize];
        let row = (y * w) as usize;
        for x in 0..w {
            let sx = (((x as i64 * ow as i64) / w as i64) as usize).min(ow as usize - 1);
            out[row + x as usize] = src[sx];
        }
    }
    out
}

/// Copies the screen rectangle `(x, y, w, h)` with the top-level window `top` kept out of the copy (screenshots and
/// screen sharing still show it), or None when neither duplication nor GDI gave a copy. `poll`: bounded wait.
fn capture_rect(top: HWND, x: i32, y: i32, w: i32, h: i32, poll: bool) -> Option<Vec<u32>> {
    unsafe { SetWindowDisplayAffinity(top, 0x11) };
    // the window hid itself from captures: wait for the composition that leaves it out (the first flush may land
    // before DWM picked the change up, so the frame must be composed after a second one)
    unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
    fresh();
    unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
    let mut px = capture(x, y, w, h, poll);
    if px.is_none() && !poll {
        px = Some(unsafe { grab_gdi(x, y, w, h) });
    }
    unsafe { SetWindowDisplayAffinity(top, 0) };
    px
}

// ---- real-time watch ----
//
// The desktop behind an app window is hidden by the window itself, so DXGI's dirty rectangles (they only cover what
// is visible on screen) cannot say whether it changed. A background thread therefore copies the desktop behind each
// window that paints glass again every tick (the window hides itself from that copy for a moment), compares it with
// the last copy and, when it changed, frosts it and asks the window to repaint. The UI thread only blits the ready
// picture: no copy, no blur and no wait on it, so animations and hover stay smooth. A static desktop costs one copy
// and a compare per tick in that one background thread.

const TICK_MS: u64 = 110; // ~9 looks a second; the window is hidden from captures ~16 ms per tick
const SUBCLASS_ID: usize = 0x474C;

#[derive(Clone, Copy)]
struct Watch {
    top: isize,
}

static WATCH: std::sync::Mutex<Vec<Watch>> = std::sync::Mutex::new(Vec::new());
static RESULT: std::sync::OnceLock<std::sync::Mutex<HashMap<isize, (i32, i32, Vec<u32>)>>> = std::sync::OnceLock::new();
static WORKER: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// Puts the top-level window under the watch (once).
unsafe fn live(key: isize, top: HWND) {
    let added = {
        let mut list = WATCH.lock().unwrap();
        if list.iter().any(|x| x.top == key) {
            false
        } else {
            list.push(Watch { top: key });
            true
        }
    };
    if added {
        unsafe { SetWindowSubclass(top, Some(glass_proc), SUBCLASS_ID, 0) };
        WORKER.get_or_init(|| {
            std::thread::Builder::new().name("winrust-glass".into()).spawn(worker).ok();
        });
    }
}

unsafe extern "system" fn glass_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_NCDESTROY {
        let key = hwnd as isize;
        if let Ok(mut list) = WATCH.lock() {
            list.retain(|x| x.top != key);
        }
        if let Some(m) = RESULT.get() {
            if let Ok(mut m) = m.lock() {
                m.remove(&key);
            }
        }
        CACHE.with(|c| c.borrow_mut().remove(&key));
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn worker() {
    let dbg = std::env::var_os("WR_GLASS_DEBUG").map(std::path::PathBuf::from);
    let log = |s: String| {
        use std::io::Write;
        if let Some(f) = &dbg {
            if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
                let _ = writeln!(o, "{s}");
            }
        }
    };
    let mut last: HashMap<isize, (i32, i32, Vec<u32>)> = HashMap::new();
    let mut tick: u32 = 0;
    loop {
        std::thread::sleep(Duration::from_millis(TICK_MS));
        tick = tick.wrapping_add(1);
        // real-time glass switched off (or glass off): the watch does nothing, no window is hidden from captures
        if !crate::style::glass_cfg().live || !crate::style::glass_cfg().liquid {
            last.clear();
            continue;
        }
        let fg = unsafe { GetForegroundWindow() };
        let watches: Vec<Watch> = match WATCH.lock() {
            Ok(l) => l.clone(),
            Err(_) => continue,
        };
        if watches.is_empty() {
            last.clear();
            continue;
        }
        for w in watches {
            let top = w.top as HWND;
            if unsafe { IsWindow(top) == 0 || IsWindowVisible(top) == 0 || IsIconic(top) != 0 } {
                continue;
            }
            // a window nobody looks at right now (neither focused nor always on top) is checked now and then only
            let topmost = unsafe { GetWindowLongPtrW(top, GWL_EXSTYLE) } & WS_EX_TOPMOST as isize != 0;
            if top != fg && !topmost && !tick.is_multiple_of(4) {
                continue;
            }
            // the whole window rect is copied (the title bar sits above the client area) and frosted once; the panes
            // of the window take their rows out of that one picture
            let mut wr: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetWindowRect(top, &mut wr) };
            let (cw, ch) = (wr.right - wr.left, wr.bottom - wr.top);
            if cw <= 0 || ch <= 0 {
                continue;
            }
            let t0 = std::time::Instant::now();
            // hide the window from the copy for just this look; two flushes: the first may land before DWM picked
            // the change up, the frame must be composed after the second
            unsafe { SetWindowDisplayAffinity(top, 0x11) };
            unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
            fresh();
            unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
            let shot = capture(wr.left, wr.top, cw, ch, true);
            unsafe { SetWindowDisplayAffinity(top, 0) };
            if dbg.is_some() {
                log(format!("tick top={top:?} ok={} {:.1}ms", shot.is_some(), t0.elapsed().as_secs_f32() * 1000.0));
            }
            let Some(shot) = shot else { continue };
            // the same desktop behind the window as last time: nothing to do
            if last.get(&w.top).is_some_and(|l| l.0 == cw && l.1 == ch && l.2 == shot) {
                continue;
            }
            // a mean change under 1/255 is invisible under the blur: skip it, and the drift adds up until it shows
            // (a window whose size changed is frosted again even when the desktop did not change)
            let delta = match last.get(&w.top) {
                Some(l) if l.0 == cw && l.1 == ch => {
                    let (mut s, mut n) = (0u64, 0u64);
                    for (a, b) in l.2.iter().zip(shot.iter()).step_by(8) {
                        s += ((a >> 16 & 255) as i32 - (b >> 16 & 255) as i32).unsigned_abs() as u64;
                        s += ((a >> 8 & 255) as i32 - (b >> 8 & 255) as i32).unsigned_abs() as u64;
                        s += ((a & 255) as i32 - (b & 255) as i32).unsigned_abs() as u64;
                        n += 3;
                    }
                    s as f32 / n.max(1) as f32
                }
                _ => 255.0,
            };
            if delta < 1.0 {
                if dbg.is_some() {
                    log(format!("  skip delta={delta:.2}"));
                }
                continue;
            }
            let tf = std::time::Instant::now();
            let full = frost_span(&shot, cw as usize, ch as usize, 0, ch);
            if dbg.is_some() {
                log(format!("  frost {:.1}ms", tf.elapsed().as_secs_f32() * 1000.0));
            }
            last.insert(w.top, (cw, ch, shot));
            if let Ok(mut m) = RESULT.get_or_init(|| std::sync::Mutex::new(HashMap::new())).lock() {
                m.insert(w.top, (cw, ch, full));
            }
            unsafe { InvalidateRect(top, std::ptr::null(), 0) };
        }
    }
}
