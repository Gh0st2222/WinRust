//! App store window: reuses the mod store's chrome (title bar, close/min, accent, fonts) but lists approved
//! projects from the store index. Minimal first version: empty-state when no projects are approved yet.
use super::*;
use winrust_common::t;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_POPUP, WS_MINIMIZEBOX, WS_SYSMENU, WS_EX_APPWINDOW};

const AW: i32 = 720;
const AH: i32 = 520;
const TITLE_H: i32 = 44;

#[derive(Default)]
struct St {     hwnd: isize, _main: isize, scale: f32, fonts: Vec<isize> }
thread_local!(static S: RefCell<St> = RefCell::new(St::default()));
fn ss<R>(f: impl FnOnce(&mut St) -> R) -> R { S.with(|s| f(&mut s.borrow_mut())) }

pub unsafe fn open(main: HWND) {
    let old = ss(|s| s.hwnd) as HWND;
    if !old.is_null() && IsWindow(old) != 0 { ShowWindow(old, SW_RESTORE); winrust_common::fg::force(old); return; }
    static CLASS: std::sync::Once = std::sync::Once::new();
    let cls = wide("rs_apps");
    CLASS.call_once(|| {
        RegisterClassW(&WNDCLASSW { style: 0, lpfnWndProc: Some(proc_), cbClsExtra: 0, cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()), hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: null_mut(),
            lpszMenuName: null(), lpszClassName: cls.as_ptr() });
    });
    let sc = {
        let dc = GetDC(null_mut()); let dpi = GetDeviceCaps(dc, 88); ReleaseDC(null_mut(), dc);
        (dpi as f32 / 96.0).max(0.5)
    };
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let wa = mi.rcWork;
    let (w, h) = (((AW as f32 * sc) as i32).min(wa.right - wa.left), ((AH as f32 * sc) as i32).min(wa.bottom - wa.top));
    let title = wide(t!("Магазин приложений WinRust", "WinRust app store", ja: "WinRust アプリストア", pt: "Loja de apps da WinRust", zh: "WinRust 应用商店", tw: "WinRust 應用程式商店"));
    let hw = CreateWindowExW(WS_EX_APPWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
        wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2, w, h,
        null_mut(), null_mut(), GetModuleHandleW(null()), null());
    if hw.is_null() { return; }
    ss(|s| *s = St { hwnd: hw as isize, _main: main as isize, scale: sc, ..Default::default() });
    restyle(hw);
    ShowWindow(hw, SW_SHOW);
    winrust_common::fg::force(hw);
}

unsafe fn restyle(h: HWND) {
    let scale = ss(|s| s.scale);
    let round = if style().square() { 1i32 } else { 2i32 };
    let dark = !style().light() as i32;
    let border = rgb(c_border()) as i32;
    DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4);
    DwmSetWindowAttribute(h, 20, &dark as *const _ as _, 4);
    DwmSetWindowAttribute(h, 34, &border as *const _ as _, 4);
    winrust_common::icons::apply(h, 1);
    let f = |px: i32, w: i32, face: &str| CreateFontW(-((px as f32 * scale).round() as i32), 0,0,0, w,0,0,0, DEFAULT_CHARSET as _,0,0,CLEARTYPE_QUALITY as _,0, wide(face).as_ptr()) as isize;
    let (face, _) = (ui_face(), winrust_common::style::icon_face());
    let fonts = vec![f(14, 700, face)];
    for old in ss(|s| std::mem::replace(&mut s.fonts, fonts)) { DeleteObject(old as _); }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == winrust_common::style::msg() { restyle(h); InvalidateRect(h, null(), 0); return 0; }
    let pos = || ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match m {
        WM_NCHITTEST => {
            let mut p = POINT { x: pos().0, y: pos().1 }; ScreenToClient(h, &mut p);
            let top = (p.y as f32) < TITLE_H as f32 * ss(|s| s.scale);
            if top { HTCAPTION as isize } else { HTCLIENT as isize }
        }
        WM_PAINT => { paint(h); 0 }
        WM_DESTROY => { for f in ss(|s| std::mem::take(&mut s.fonts)) { DeleteObject(f as _); } ss(|s| s.hwnd = 0); 0 }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc0 = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let dc = CreateCompatibleDC(dc0);
    let bmp = CreateCompatibleBitmap(dc0, rc.right, rc.bottom);
    let old = SelectObject(dc, bmp);
    let sc = ss(|s| s.scale);
    let p = |v: i32| (v as f32 * sc).round() as i32;
    let (bg, txt, dim) = (c_bg(), c_text(), c_dim());
    fill(dc, 0, 0, rc.right, rc.bottom, bg);
    fill(dc, 0, 0, rc.right, p(TITLE_H), HEAD);
    draw_text(dc, "WinRust app store", p(24), p(12), txt, 14, 700, sc);
    let n = winrust_common::mods::store_apps_catalog().map(|v| v.len()).unwrap_or(0);
    let msg = if n == 0 { t!("Пока нет одобренных проектов", "No approved projects yet", ja: "承認済みプロジェクトはまだありません", pt: "Ainda não há projetos aprovados", zh: "暂无已批准的项目", tw: "尚無已核准的專案").to_string() }
             else { format!("{n} approved projects") };
    draw_text(dc, &msg, p(24), p(80), dim, 12, 400, sc);
    draw_text(dc, "Themes and wallpapers apply from their project page.", p(24), p(110), dim, 11, 400, sc);
    BitBlt(dc0, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

fn draw_text(dc: HDC, s: &str, x: i32, y: i32, fg: Rgb, size: i32, weight: i32, sc: f32) {
    unsafe {
        let f = CreateFontW(-((size as f32 * sc).round() as i32), 0,0,0, weight,0,0,0, DEFAULT_CHARSET as _,0,0,CLEARTYPE_QUALITY as _,0, wide(winrust_common::style::sans_face()).as_ptr());
        let of = SelectObject(dc, f);
        SetTextColor(dc, rgb(fg));
        SetBkMode(dc, 1);
        let mut r = RECT { left: x, top: y, right: x + 600, bottom: y + 40 };
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        SelectObject(dc, of);
        DeleteObject(f);
    }
}

const HEAD: Rgb = (16, 16, 16);
