//! Fullscreen-safe update notifications:
//! - When `topbar` is NOT installed: uses the native Windows 10/11 Toast notification system (Action Center)
//!   with "Not now" and "Update now" buttons (no PowerShell, pure WinRT COM).
//! - When `topbar` IS installed (or if native Windows toasts fail/are disabled): shows a custom dark bottom-right
//!   popup anchored above `topbar` / the taskbar.
//! Both paths respect `SHQueryUserNotificationState` so nothing pops up over fullscreen games or apps.
use crate::*;

const AUMID: &str = "WinRust.Updater";
const AUMID_KEY: &str = r"HKCU\Software\Classes\AppUserModelId\WinRust.Updater";
const PROTO_KEY: &str = r"HKCU\Software\Classes\winrust-update";

const NW: f32 = 368.0;
const NH: f32 = 128.0;

const ID_NOT_NOW: usize = 1;
const ID_UPDATE_NOW: usize = 2;
const TIMER_DISMISS: usize = 1;

struct NotifyData {
    version: String,
    scale: f32,
    hover: Option<usize>,
}

thread_local! {
    static ND: std::cell::RefCell<Option<NotifyData>> = const { std::cell::RefCell::new(None) };
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// Strictly parses `winrust-update://apply/v0.8.8` and returns `Some("v0.8.8")` only for valid version strings.
pub(crate) fn parse_apply_uri(uri: &str) -> Option<String> {
    i18n::install::parse_apply_uri(uri)
}

/// Opens `rust-settings` (`winrust-update://apply/<ver>`) when installed, or the standalone `WinRust Updater.exe` otherwise.
pub(crate) fn launch_update(ver: &str) {
    if i18n::install::settings_installed() {
        let uri = format!("winrust-update://apply/{ver}");
        let _ = winrust_common::launch::executable_args(&i18n::install::settings_exe(), &[&uri]);
    } else {
        let exe = {
            let u = i18n::install::updater_exe();
            if u.is_file() { u } else { i18n::install::self_exe() }
        };
        let _ = Command::new(exe).args(["--updater", "--apply", ver]).creation_flags(0x0800_0000).spawn();
    }
}

fn toast_exe_path() -> PathBuf {
    let u = i18n::install::updater_exe();
    if u.is_file() {
        return u;
    }
    let s = i18n::install::self_exe();
    if s.is_file() {
        return s;
    }
    env::current_exe().unwrap_or(s)
}

fn toast_command() -> String {
    if i18n::install::settings_installed() {
        // Point directly at unelevated rust-settings.exe so clicking the toast does not pop UAC twice.
        format!("\"{}\" \"%1\"", i18n::install::settings_exe().display())
    } else {
        format!("\"{}\" --apply-uri \"%1\"", toast_exe_path().display())
    }
}

fn register_toast() {
    let cmd = toast_command();
    let _ = run("reg", &["add", AUMID_KEY, "/v", "DisplayName", "/t", "REG_SZ", "/d", "WinRust Updater", "/f"]);
    let _ = run("reg", &["add", AUMID_KEY, "/v", "ShowInSettings", "/t", "REG_DWORD", "/d", "1", "/f"]);
    let _ = run("reg", &["add", PROTO_KEY, "/ve", "/t", "REG_SZ", "/d", "URL:WinRust Update", "/f"]);
    let _ = run("reg", &["add", PROTO_KEY, "/v", "URL Protocol", "/t", "REG_SZ", "/d", "", "/f"]);
    let _ = run("reg", &["add", &format!(r"{PROTO_KEY}\shell\open\command"), "/ve", "/t", "REG_SZ", "/d", &cmd, "/f"]);
}

/// Keeps an existing `winrust-update://` protocol registration pointing at `rust-settings.exe` when Settings is
/// installed, or at `WinRust Updater.exe` when Settings is removed.
pub(crate) fn refresh_toast_if_registered() {
    if out("reg", &["query", PROTO_KEY]).is_ok() {
        register_toast();
    }
}

pub(crate) fn unregister_toast() {
    let _ = run("reg", &["delete", AUMID_KEY, "/f"]);
    let _ = run("reg", &["delete", PROTO_KEY, "/f"]);
    if let Ok(session) = init() {
        let _ = run("reg", &["delete", &i18n::reg::for_user(AUMID_KEY, &session.sid), "/f"]);
        let _ = run("reg", &["delete", &i18n::reg::for_user(PROTO_KEY, &session.sid), "/f"]);
    }
}

fn notify_title(ver: &str) -> String {
    tf!(
        "Доступно обновление WinRust {ver}",
        "WinRust {ver} is available",
        ja: "WinRust {ver} が利用可能です",
        pt: "WinRust {ver} está disponível",
        zh: "WinRust {ver} 可用",
        es: "WinRust {ver} está disponible",
        de: "WinRust {ver} ist verfügbar",
        fr: "WinRust {ver} est disponible",
        tr: "WinRust {ver} kullanılabilir",
        tw: "WinRust {ver} 已推出",
        ko: "WinRust {ver} 업데이트 사용 가능", uk: "Доступне оновлення WinRust {ver}"
    )
}

fn notify_body() -> &'static str {
    t!(
        "Нажмите «Обновить», чтобы обновить установленные компоненты.",
        "Update your installed WinRust components when you're ready.",
        ja: "準備ができたらインストール済みコンポーネントを更新できます。",
        pt: "Atualize seus componentes instalados do WinRust quando quiser.",
        zh: "随时更新已安装的 WinRust 组件。",
        es: "Actualiza los componentes instalados de WinRust cuando quieras.",
        de: "Aktualisiere deine installierten WinRust-Komponenten, wenn du bereit bist.",
        fr: "Mettez à jour vos composants WinRust installés quand vous êtes prêt.",
        tr: "Hazır olduğunuzda kurulu WinRust bileşenlerini güncelleyin.",
        tw: "準備好後即可更新已安裝的 WinRust 元件。",
        ko: "준비가 되면 설치된 WinRust 구성 요소를 업데이트하세요.", uk: "Натисніть «Оновити», щоб оновити встановлені компоненти."
    )
}

fn label_not_now() -> &'static str {
    t!("Не сейчас", "Not now", ja: "後で", pt: "Agora não", zh: "暂不更新", es: "Ahora no", de: "Nicht jetzt", fr: "Plus tard", tr: "Şimdi değil", tw: "稍後再說", ko: "나중에", uk: "Не зараз")
}

fn label_update_now() -> &'static str {
    t!("Обновить", "Update now", ja: "今すぐ更新", pt: "Atualizar", zh: "立即更新", es: "Actualizar", de: "Jetzt aktualisieren", fr: "Mettre à jour", tr: "Şimdi güncelle", tw: "立即更新", ko: "지금 업데이트", uk: "Оновити")
}

/// Sends a real native Windows 10/11 Toast notification (Action Center) using WinRT COM.
fn show_windows_toast(version: &str) -> Result<(), String> {
    use windows::{
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        core::HSTRING,
    };
    register_toast();
    let title = xml_esc(&notify_title(version));
    let body = xml_esc(notify_body());
    let not_now = xml_esc(label_not_now());
    let update_now = xml_esc(label_update_now());
    let uri = xml_esc(&format!("winrust-update://apply/{version}"));
    let xml_str = format!(
        r#"<toast activationType="protocol" launch="{uri}"><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual><actions><action content="{not_now}" activationType="system" arguments="dismiss"/><action content="{update_now}" activationType="protocol" arguments="{uri}"/></actions></toast>"#
    );
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let doc = XmlDocument::new().map_err(|e| e.to_string())?;
    doc.LoadXml(&HSTRING::from(xml_str)).map_err(|e| e.to_string())?;
    let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| e.to_string())?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)).map_err(|e| e.to_string())?;
    notifier.Show(&toast).map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- custom popup fallback (used when `topbar` is installed) ----------

fn spx(s: f32, v: f32) -> i32 {
    (v * s).round() as i32
}

fn btn_not_now() -> Box4 { [NW - 224.0, NH - 44.0, NW - 122.0, NH - 14.0] }
fn btn_update_now() -> Box4 { [NW - 114.0, NH - 44.0, NW - 14.0, NH - 14.0] }

fn hit(x: i32, y: i32, s: f32) -> Option<usize> {
    let lx = x as f32 / s;
    let ly = y as f32 / s;
    let inside = |b: Box4| lx >= b[0] && lx < b[2] && ly >= b[1] && ly < b[3];
    if inside(btn_not_now()) { Some(ID_NOT_NOW) }
    else if inside(btn_update_now()) { Some(ID_UPDATE_NOW) }
    else { None }
}

unsafe fn n_round_fill(g: *mut GpGraphics, b: Box4, rad: f32, s: f32, color: u32) {
    let (x, y, w, h) = (b[0] * s, b[1] * s, (b[2] - b[0]) * s, (b[3] - b[1]) * s);
    let d = (rad * 2.0 * s).min(h).min(w).max(0.01);
    let mut path = null_mut::<GpPath>();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br = null_mut::<GpSolidFill>();
    GdipCreateSolidFill(argb(color, 255), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
}

unsafe fn n_round_box(g: *mut GpGraphics, b: Box4, rad: f32, s: f32, fill: u32, line: u32) {
    if line != fill {
        n_round_fill(g, b, rad, s, line);
        let i = 1.0 / s;
        n_round_fill(g, [b[0] + i, b[1] + i, b[2] - i, b[3] - i], rad - i, s, fill);
    } else {
        n_round_fill(g, b, rad, s, fill);
    }
}

unsafe fn n_text(dc: HDC, text: &str, b: Box4, s: f32, size: f32, wt: i32, color: u32, flags: u32) {
    let f = CreateFontW(-spx(s, size), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr());
    let of = SelectObject(dc, f);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut r = RECT { left: spx(s, b[0]), top: spx(s, b[1]), right: spx(s, b[2]), bottom: spx(s, b[3]) };
    DrawTextW(dc, wide(text).as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
    SelectObject(dc, of);
    DeleteObject(f);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    GetClientRect(hwnd, &mut rc);
    let (cw, ch) = (rc.right, rc.bottom);
    if cw <= 0 || ch <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, cw, ch);
    let old = SelectObject(mem, bmp);
    let mut g = null_mut::<GpGraphics>();
    GdipCreateFromHDC(mem, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);

    let (ver, s, hover) = ND.with_borrow(|d| d.as_ref().map(|n| (n.version.clone(), n.scale, n.hover)).unwrap_or_default());

    let bg = CreateSolidBrush(rgb(26, 26, 26));
    FillRect(mem, &rc, bg);
    DeleteObject(bg);
    let brd = CreateSolidBrush(BORDER);
    FrameRect(mem, &rc, brd);
    DeleteObject(brd);
    let acc = CreateSolidBrush(ACCENT);
    FillRect(mem, &RECT { left: 0, top: 0, right: cw, bottom: spx(s, 3.0) }, acc);
    DeleteObject(acc);

    n_round_fill(g, [16.0, 20.0, 26.0, 30.0], 5.0, s, ACCENT);
    let title = notify_title(&ver);
    n_text(mem, &title, [34.0, 14.0, NW - 16.0, 38.0], s, 14.0, 600, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    n_text(mem, notify_body(), [16.0, 42.0, NW - 16.0, 74.0], s, 11.8, 400, DIM, DT_LEFT | DT_WORDBREAK);

    let nn = btn_not_now();
    let nn_bg = if hover == Some(ID_NOT_NOW) { lerp(PANEL, TEXT, 0.10) } else { PANEL };
    n_round_box(g, nn, 6.0, s, nn_bg, BORDER);
    n_text(mem, label_not_now(), nn, s, 12.0, 600, TEXT, DT_CENTER | DT_SINGLELINE | DT_VCENTER);

    let un = btn_update_now();
    let un_bg = if hover == Some(ID_UPDATE_NOW) { lerp(ACCENT, TEXT, 0.14) } else { ACCENT };
    n_round_box(g, un, 6.0, s, un_bg, un_bg);
    n_text(mem, label_update_now(), un, s, 12.0, 600, rgb(18, 18, 18), DT_CENTER | DT_SINGLELINE | DT_VCENTER);

    GdipDeleteGraphics(g);
    BitBlt(dc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => { paint(hwnd); 0 }
        WM_TIMER => {
            if wp == TIMER_DISMISS {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
            let changed = ND.with_borrow_mut(|d| {
                let Some(n) = d.as_mut() else { return false };
                let h = hit(x, y, n.scale);
                let ch = n.hover != h;
                n.hover = h;
                ch
            });
            if changed { InvalidateRect(hwnd, null(), 0); }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
            let action = ND.with_borrow(|d| {
                let n = d.as_ref()?;
                Some((hit(x, y, n.scale)?, n.version.clone()))
            });
            if let Some((id, ver)) = action {
                match id {
                    ID_NOT_NOW => { DestroyWindow(hwnd); }
                    ID_UPDATE_NOW => {
                        launch_update(&ver);
                        DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn show_custom_popup(version: &str) {
    let s = ui::scale();
    ND.set(Some(NotifyData { version: version.to_string(), scale: s, hover: None }));
    unsafe {
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, zeroed());
        input.GdiplusVersion = 1;
        GdiplusStartup(&mut token, &input, null_mut());
        let hi = GetModuleHandleW(null());
        let cls = wide("WinRustUpdateNotify");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed() });

        let (w, h) = (spx(s, NW), spx(s, NH));
        let mut wa = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut wa as *mut RECT).cast(), 0);
        let x = wa.right - w - spx(s, 14.0);
        let mut y = wa.bottom - h - spx(s, 14.0);
        // Keep the popup clear of a bottom-docked bar/taskbar (e.g. floating topbar) if it sits inside the work area.
        let tray = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        if !tray.is_null() && IsWindowVisible(tray) != 0 {
            let mut tr = RECT::default();
            if GetWindowRect(tray, &mut tr) != 0 && tr.top > wa.top + h && tr.top < y + h {
                y = tr.top - h - spx(s, 12.0);
            }
        }
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(ex, cls.as_ptr(), wide("WinRust Update").as_ptr(), WS_POPUP | WS_VISIBLE, x, y, w, h, null_mut(), null_mut(), hi, null());
        let corner: i32 = 2; // DWMWCP_ROUND on Win11 (harmlessly ignored on Win10)
        DwmSetWindowAttribute(hwnd, 33, (&corner as *const i32).cast(), 4);
        SetTimer(hwnd, TIMER_DISMISS, 20_000, None);
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Shows an update notification unless a fullscreen game/app/presentation is active (unless `ignore_fullscreen` is true).
/// - If `topbar` is NOT installed: uses the native Windows 10/11 Toast notification system (falling back to the custom popup if unavailable).
/// - If `topbar` IS installed: shows the custom WinRust popup anchored above `topbar`.
/// Returns `false` if suppressed due to fullscreen/busy mode.
pub(crate) fn show(version: &str, ignore_fullscreen: bool) -> bool {
    if !ignore_fullscreen && i18n::install::is_fullscreen_or_busy() {
        return false;
    }
    if !bar_dir().join("topbar.exe").is_file() {
        if show_windows_toast(version).is_ok() {
            return true;
        }
    }
    show_custom_popup(version);
    true
}
