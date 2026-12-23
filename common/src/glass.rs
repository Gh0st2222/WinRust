//! Frosted glass behind an app window of the Oxid style.
//!
//! The apps paint their client area with GDI/GDI+ on an opaque surface, so a window cannot be per-pixel transparent
//! (DWM's acrylic erases GDI-painted content). Instead the desktop behind the window is copied, blurred and tinted and
//! painted as the window's background; the app's own drawing goes on top of it. The dock's glass (rust-glass in
//! topbar) adds refraction and rim light; here the blur is cheap on purpose: it is made once per move or activation,
//! never per frame.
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
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::DwmFlush,
        Gdi::{ClientToScreen, *},
    },
    System::LibraryLoader::{GetProcAddress, LoadLibraryExW},
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetClientRect, IsWindow, SetWindowDisplayAffinity},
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
    fresh: bool, // the next capture needs a frame taken after this moment (a window was hidden from capture)
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { outs: Vec::new(), built: false, dead: false, fresh: false }) };
}

fn fresh() {
    STATE.with(|s| s.borrow_mut().fresh = true);
}

/// The composed desktop of `(left, top, w, h)`, row by row (BGRA in a u32 each), or None when duplication is unavailable.
fn capture(left: i32, top: i32, w: i32, h: i32) -> Option<Vec<u32>> {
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
            let frames = unsafe { output1.DuplicateOutput(&device) }.ok();
            outs.push(Out { device, ctx, output: output1, frames, desktop: m, last: None, staging: None, tried: Instant::now() });
        }
    }
    (!outs.is_empty()).then_some(outs)
}

unsafe fn update(o: &mut Out, wait_ms: u32) -> bool {
    let Some(frames) = o.frames.clone() else {
        if o.tried.elapsed() > Duration::from_millis(250) {
            o.tried = Instant::now();
            let (mw, mh) = ((o.desktop.right - o.desktop.left) as u32, (o.desktop.bottom - o.desktop.top) as u32);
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
/// top. Returns `w * h` opaque pixels.
fn frost(src: &[u32], w: usize, h: usize) -> Vec<u32> {
    let p = crate::style::pal();
    let light = crate::style::style().light();
    let (bg, accent) = (p.bg, p.accent);
    const S: usize = 8;
    let (sw, sh) = (w.div_ceil(S).max(1), h.div_ceil(S).max(1));
    let mut small = vec![[0f32; 3]; sw * sh];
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
                small[sy * sw + sx] = [r as f32 / n as f32, g as f32 / n as f32, b as f32 / n as f32];
            }
        }
    }
    const RAD: i32 = 2;
    let span = (2 * RAD + 1) as f32;
    for _ in 0..2 {
        let mut tmp = small.clone();
        for y in 0..sh {
            for x in 0..sw {
                let (mut r, mut g, mut b) = (0f32, 0f32, 0f32);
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
                let (mut r, mut g, mut b) = (0f32, 0f32, 0f32);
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
    let (br, bgc, bb) = ((bg & 255) as f32, ((bg >> 8) & 255) as f32, ((bg >> 16) & 255) as f32);
    let (ar, ag, ab) = ((accent & 255) as f32, ((accent >> 8) & 255) as f32, ((accent >> 16) & 255) as f32);
    let tint = if light { 0.36 } else { 0.26 }; // how much of the blurred desktop shows through the style's background
    let sample = |fx: f32, fy: f32| -> [f32; 3] {
        let fx = fx.clamp(0.0, (sw - 1) as f32);
        let fy = fy.clamp(0.0, (sh - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let (a, b, c, d) = (small[y0 * sw + x0], small[y0 * sw + x1], small[y1 * sw + x0], small[y1 * sw + x1]);
        let mut o = [0f32; 3];
        for i in 0..3 {
            let top = a[i] + (b[i] - a[i]) * tx;
            let bot = c[i] + (d[i] - c[i]) * tx;
            o[i] = top + (bot - top) * ty;
        }
        o
    };
    let mut out = vec![0u32; w * h];
    for y in 0..h {
        let fy = (y as f32 + 0.5) / S as f32 - 0.5;
        let t = 1.0 - y as f32 / h as f32;
        let glow = 0.05 * t * t; // a faint accent light from the top
        for x in 0..w {
            let c = sample((x as f32 + 0.5) / S as f32 - 0.5, fy);
            let mut rgb = [0f32; 3];
            for i in 0..3 {
                let base = [br, bgc, bb][i];
                let lit = [ar, ag, ab][i];
                let v = base + (c[i] - base) * tint;
                rgb[i] = v + (lit - v) * glow;
            }
            out[y * w + x] = 0xFF00_0000
                | ((rgb[0].clamp(0.0, 255.0) as u32) << 16)
                | ((rgb[1].clamp(0.0, 255.0) as u32) << 8)
                | (rgb[2].clamp(0.0, 255.0) as u32);
        }
    }
    out
}

#[derive(Default)]
struct Entry {
    w: i32,
    h: i32,
    px: Vec<u32>,
    stale: bool,
    hwnd: isize,
    top: isize, // the top-level window (hidden from captures while its backdrop is copied)
}

thread_local! {
    static CACHE: RefCell<HashMap<isize, Entry>> = RefCell::new(HashMap::new());
}

/// The backdrop of `hwnd` changed (the window moved, came to the front, the desktop behind it changed): the next
/// `paint` copies the screen again.
/// `hwnd` may be the painted window itself or its top-level window (a child pane of an app whose whole window moved).
pub fn refresh(hwnd: HWND) {
    CACHE.with_borrow_mut(|c| {
        for e in c.values_mut() {
            if e.hwnd == hwnd as isize || e.top == hwnd as isize {
                e.stale = true;
            }
        }
    });
}

/// Paints the frosted desktop behind `hwnd` into `dc` over `r` (the window's client area, device pixels).
pub unsafe fn paint(hwnd: HWND, dc: HDC, r: RECT) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return;
    }
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.len() > 8 {
            cache.retain(|&k, _| unsafe { IsWindow(k as HWND) != 0 });
        }
        let top = unsafe { GetAncestor(hwnd, GA_ROOT) };
        let top = if top.is_null() { hwnd } else { top };
        let e = cache.entry(hwnd as isize).or_default();
        e.hwnd = hwnd as isize;
        e.top = top as isize;
        if e.stale || e.w != w || e.h != h || e.px.len() != (w * h) as usize {
            e.w = w;
            e.h = h;
            let p = crate::style::pal();
            let flat = 0xFF00_0000 | (p.bg & 255) << 16 | (p.bg & 0xFF00) | (p.bg >> 16 & 255);
            e.px = frosted(hwnd, w, h).unwrap_or_else(|| vec![flat; (w * h) as usize]);
            e.stale = false;
        }
        let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..unsafe { std::mem::zeroed() } };
        unsafe { SetDIBitsToDevice(dc, r.left, r.top, w as u32, h as u32, 0, 0, 0, h as u32, e.px.as_ptr() as *const _, &bi, DIB_RGB_COLORS) };
    });
}

/// Copies the desktop behind the client area of `hwnd`, frosts it, or None when neither duplication nor GDI gave a copy.
fn frosted(hwnd: HWND, w: i32, h: i32) -> Option<Vec<u32>> {
    let mut origin = POINT { x: 0, y: 0 };
    let mut cr: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut cr) };
    unsafe { ClientToScreen(hwnd, &mut origin) };
    // the top-level window must not be in the copy of what is behind it (screenshots and screen sharing still show it)
    let top = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let top = if top.is_null() { hwnd } else { top };
    unsafe { SetWindowDisplayAffinity(top, 0x11) };
    unsafe { DwmFlush() };
    fresh();
    let mut px = capture(origin.x, origin.y, w, h);
    if px.is_none() {
        px = Some(unsafe { grab_gdi(origin.x, origin.y, w, h) });
    }
    unsafe { SetWindowDisplayAffinity(top, 0) };
    let src = px?;
    Some(frost(&src, w as usize, h as usize))
}
