//! App store window: lists approved projects from the store index, reusing the mod store's chrome
//! (title bar, close/min, accent, fonts, scroll, search). Minimal but functional: name, author,
//! category, "Reviewed" badge, Open (author page) / Remove, and a "Report an issue" footer link.
use super::*;
use winrust_common::store;
use winrust_common::{t, tf};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_POPUP, WS_MINIMIZEBOX, WS_SYSMENU, WS_EX_APPWINDOW};

const AW: i32 = 760;
const AH: i32 = 560;
const TITLE_H: i32 = 44;
const SIDE: i32 = 24;
const GRID_TOP: i32 = 150;
const FOOT_H: i32 = 54;
const CARD_H: i32 = 132;
const GAP: i32 = 14;

const WM_APPS_DATA: u32 = WM_APP + 21;
const WM_APPS_INSTALL_DONE: u32 = WM_APP + 22;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Close,
    Min,
    Search,
    Card(usize),
    Button(usize),
    Report,
}

#[derive(Default)]
struct St {
    hwnd: isize,
    scale: f32,
    fonts: std::collections::HashMap<(i32, i32), isize>,
    list: Option<Option<Vec<store::IndexEntry>>>, // None: loading; Some(None): no connection
    filter: String,
    scroll: i32,
    hover: Option<Hit>,
    busy: bool,
    status: String,
}
thread_local!(static S: RefCell<St> = RefCell::new(St::default()));
fn ss<R>(f: impl FnOnce(&mut St) -> R) -> R { S.with(|s| f(&mut s.borrow_mut())) }

pub unsafe fn open(_main: HWND) {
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
    let title = wide(t!("Магазин приложений WinRust", "WinRust app store", ja: "WinRust アプリストア", pt: "Loja de apps da WinRust", zh: "WinRust 应用商店", cs: "Obchod s aplikacemi WinRust", es: "Tienda de apps de WinRust", de: "WinRust App-Store", fr: "Boutique d’applications WinRust", tr: "WinRust uygulama mağazası", tw: "WinRust 應用程式商店", ko: "WinRust 앱 스토어", uk: "Магазин застосунків WinRust"));
    let hw = CreateWindowExW(WS_EX_APPWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
        wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2, w, h,
        null_mut(), null_mut(), GetModuleHandleW(null()), null());
    if hw.is_null() { return; }
    ss(|s| *s = St { hwnd: hw as isize, scale: sc, ..Default::default() });
    restyle(hw);
    ShowWindow(hw, SW_SHOW);
    winrust_common::fg::force(hw);
    load(hw);
}

unsafe fn restyle(h: HWND) {
    let round = if style().square() { 1i32 } else if style().flat() { 3i32 } else { 2i32 };
    let dark = !style().light() as i32;
    let border = rgb(c_border()) as i32;
    DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4);
    DwmSetWindowAttribute(h, 20, &dark as *const _ as _, 4);
    DwmSetWindowAttribute(h, 34, &border as *const _ as _, 4);
    winrust_common::icons::apply(h, 1);
    // fonts are created on demand in draw_text and cached by (size, weight); a style change drops the cache
    for old in ss(|s| std::mem::take(&mut s.fonts)) { DeleteObject(old.1 as _); }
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
        WM_MOUSEMOVE => {
            let hv = hit_at(pos().0, pos().1);
            if ss(|s| std::mem::replace(&mut s.hover, hv)) != hv { InvalidateRect(h, null(), 0); }
            0
        }
        WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
            let hand = ss(|s| s.hover).is_some_and(|x| !matches!(x, Hit::Card(_)));
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            1
        }
        WM_LBUTTONUP => { click(h, hit_at(pos().0, pos().1)); 0 }
        WM_MOUSEWHEEL => {
            let n = shown().len();
            let d = ((wp >> 16) & 0xffff) as i16 as i32;
            ss(|s| s.scroll = (s.scroll - d * 60 / 120).clamp(0, max_scroll(n)));
            InvalidateRect(h, null(), 0);
            0
        }
        winrust_common::touch::WM_GESTURENOTIFY => { winrust_common::touch::allow_vertical_pan(h); DefWindowProcW(h, m, wp, lp) }
        winrust_common::touch::WM_GESTURE => {
            let dpi = (ss(|s| s.scale) * 96.0).round() as u32;
            if let Some(dy) = winrust_common::touch::vertical_pan_logical(h, lp, dpi) {
                if dy != 0 {
                    let n = shown().len();
                    ss(|s| s.scroll = s.scroll.saturating_add(dy).clamp(0, max_scroll(n)));
                    InvalidateRect(h, null(), 0);
                }
                0
            } else { DefWindowProcW(h, m, wp, lp) }
        }
        WM_CHAR => {
            let c = wp as u32;
            ss(|s| {
                match c {
                    27 if s.filter.is_empty() => { let _ = DestroyWindow(s.hwnd as HWND); }
                    27 => s.filter.clear(),
                    8 => { let _ = s.filter.pop(); }
                    c if c >= 32 && s.filter.chars().count() < 40 => s.filter.extend(char::from_u32(c)),
                    _ => {}
                }
                s.scroll = 0;
            });
            InvalidateRect(h, null(), 0);
            0
        }
        WM_APPS_DATA => {
            let l = *Box::from_raw(lp as *mut Option<Vec<store::IndexEntry>>);
            ss(|s| s.list = Some(l));
            InvalidateRect(h, null(), 0);
            0
        }
        WM_APPS_INSTALL_DONE => {
            let msg = *Box::from_raw(lp as *mut String);
            ss(|s| { s.busy = false; s.status = msg; });
            InvalidateRect(h, null(), 0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => { paint(h); 0 }
        WM_DESTROY => { for f in ss(|s| std::mem::take(&mut s.fonts)) { DeleteObject(f.1 as _); } ss(|s| s.hwnd = 0); 0 }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

fn shown() -> Vec<usize> {
    ss(|s| {
        let Some(Some(l)) = &s.list else { return vec![] };
        let f = s.filter.trim().to_lowercase();
        (0..l.len()).filter(|&i| {
            let e = &l[i];
            f.is_empty() || e.name.to_lowercase().contains(&f) || e.author.to_lowercase().contains(&f) || e.category.to_lowercase().contains(&f)
        }).collect()
    })
}

fn card_rect(k: usize, scroll: i32) -> (i32, i32, i32, i32) {
    let cw = (AW - 2 * SIDE - GAP) / 2;
    let (col, row) = ((k % 2) as i32, (k / 2) as i32);
    let l = SIDE + col * (cw + GAP);
    let t = GRID_TOP + row * (CARD_H + GAP) - scroll;
    (l, t, l + cw, t + CARD_H)
}

fn max_scroll(n: usize) -> i32 {
    let rows = n.div_ceil(2) as i32;
    (rows * (CARD_H + GAP) - GAP + 8 - (AH - FOOT_H - GRID_TOP)).max(0)
}

fn button_rect(card: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let b = card;
    (b.2 - 16 - 110, b.3 - 16 - 28, b.2 - 16, b.3 - 16)
}

fn hits() -> Vec<((i32, i32, i32, i32), Hit)> {
    let mut v = vec![
        ((AW - 92, 0, AW - 46, TITLE_H), Hit::Min),
        ((AW - 46, 0, AW, TITLE_H), Hit::Close),
        ((SIDE, 62, AW - SIDE, 102), Hit::Search),
    ];
    let scroll = ss(|s| s.scroll);
    let rows = shown();
    for k in 0..rows.len() {
        let r = card_rect(k, scroll);
        if r.3 < GRID_TOP || r.1 > AH - FOOT_H { continue; }
        v.push((r, Hit::Card(k)));
        v.push((button_rect(r), Hit::Button(k)));
    }
    v.push(((SIDE, AH - FOOT_H + 10, SIDE + 180, AH - 10), Hit::Report));
    v
}

fn hit_at(x: i32, y: i32) -> Option<Hit> {
    let s = ss(|s| s.scale);
    let (x, y) = ((x as f32 / s) as i32, (y as f32 / s) as i32);
    let in_grid = (GRID_TOP..AH - FOOT_H).contains(&y);
    hits().into_iter().rev().find(|((l, t, r, b), h)| x >= *l && x < *r && y >= *t && y < *b && (in_grid || !matches!(h, Hit::Card(_) | Hit::Button(_)))).map(|(_, h)| h)
}

unsafe fn load(h: HWND) {
    ss(|s| s.list = None);
    InvalidateRect(h, null(), 0);
    let hw = h as isize;
    std::thread::spawn(move || {
        let l = winrust_common::mods::store_apps_catalog();
        unsafe { PostMessageW(hw as HWND, WM_APPS_DATA, 0, Box::into_raw(Box::new(l)) as isize) };
    });
}

unsafe fn click(h: HWND, hit: Option<Hit>) {
    match hit {
        Some(Hit::Close) => { let _ = DestroyWindow(h); }
        Some(Hit::Min) => { let _ = ShowWindow(h, SW_MINIMIZE); }
        Some(Hit::Button(k)) => {
            let idxs = shown();
            let Some(&i) = idxs.get(k) else { return };
            let Some(e) = ss(|s| s.list.as_ref().and_then(|l| l.as_ref()).and_then(|l| l.get(i).cloned())) else { return };
            if ss(|s| s.busy) { return; }
            if store::is_installed(&e.name) {
                let _ = store::remove_project(&e.name);
                InvalidateRect(h, null(), 0);
            } else {
                ss(|s| { s.busy = true; s.status.clear(); });
                InvalidateRect(h, null(), 0);
                let hw = h as isize;
                let entry = e.clone();
                std::thread::spawn(move || {
                    let res = store::install_project(&entry);
                    unsafe {
                        let msg = match res {
                            Ok(_) => String::new(),
                            Err(err) => tf!("Не удалось установить: {err}", "Install failed: {err}", ja: "インストールに失敗しました: {err}", pt: "Falha na instalação: {err}", zh: "安装失败：{err}", cs: "Instalace selhala: {err}", es: "Error de instalación: {err}", de: "Installation fehlgeschlagen: {err}", fr: "Échec de l’installation : {err}", tr: "Yükleme başarısız: {err}", tw: "安裝失敗：{err}", ko: "설치 실패: {err}", uk: "Не вдалося встановити: {err}"),
                        };
                        PostMessageW(hw as HWND, WM_APPS_INSTALL_DONE, 0, Box::into_raw(Box::new(msg)) as isize);
                    }
                });
            }
        }
        Some(Hit::Report) => {
            let version = winrust_common::install::installed_version().unwrap_or_else(|| "unknown".to_string());
            let body = store::issue_tool_body("Bug", "", &version, winrust_common::windows_build(), None);
            let title = t!("Проблема из магазина приложений WinRust", "Issue from WinRust app store", ja: "WinRust アプリストアからの報告", pt: "Problema da loja de apps da WinRust", zh: "来自 WinRust 应用商店的问题", cs: "Problém z obchodu s aplikacemi WinRust", es: "Problema de la tienda de apps de WinRust", de: "Problem aus dem WinRust App-Store", fr: "Problème depuis la boutique d’applications WinRust", tr: "WinRust uygulama mağazasından sorun", tw: "來自 WinRust 應用程式商店的問題", ko: "WinRust 앱 스토어에서 보낸 문제", uk: "Проблема з магазину застосунків WinRust");
            let url = store::issue_url("HuhDept/WinRust", title, &body);
            let _ = store::open_in_browser(&url);
        }
        _ => {}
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
    let (bg, txt, dim, acc) = (c_bg(), c_text(), c_dim(), c_accent());
    fill(dc, 0, 0, rc.right, rc.bottom, bg);
    fill(dc, 0, 0, rc.right, p(TITLE_H), bg);
    // title
    draw_text(dc, t!("Магазин приложений WinRust", "WinRust app store", ja: "WinRust アプリストア", pt: "Loja de apps da WinRust", zh: "WinRust 应用商店", cs: "Obchod s aplikacemi WinRust", es: "Tienda de apps de WinRust", de: "WinRust App-Store", fr: "Boutique d’applications WinRust", tr: "WinRust uygulama mağazası", tw: "WinRust 應用程式商店", ko: "WinRust 앱 스토어", uk: "Магазин застосунків WinRust"), p(24), p(12), txt, 14, 700, sc);
    // search box
    let sb = (p(SIDE), p(62), p(AW - SIDE), p(102));
    let br = CreateSolidBrush(rgb(c_menu_bg())); let rr = RECT { left: sb.0, top: sb.1, right: sb.2, bottom: sb.3 }; FillRect(dc, &rr, br); DeleteObject(br);
    let filt = ss(|s| s.filter.clone());
    let placeholder = if filt.is_empty() { t!("Поиск проектов", "Search projects", ja: "プロジェクト検索", pt: "Buscar projetos", zh: "搜索项目", cs: "Hledat projekty", es: "Buscar proyectos", de: "Projekte suchen", fr: "Rechercher des projets", tr: "Proje ara", tw: "搜尋專案", ko: "프로젝트 검색", uk: "Пошук проєктів").to_string() } else { filt };
    let col = if ss(|s| s.filter.is_empty()) { dim } else { txt };
    draw_text(dc, &placeholder, sb.0 + p(12), sb.1 + p(4), col, 12, 400, sc);
    // cards
    let rows = shown();
    let scroll = ss(|s| s.scroll);
    for k in 0..rows.len() {
        let r = card_rect(k, scroll);
        if r.3 < GRID_TOP || r.1 > AH - FOOT_H { continue; }
        let i = rows[k];
        let e = match ss(|s| s.list.as_ref().and_then(|l| l.as_ref()).and_then(|l| l.get(i).cloned())) { Some(e) => e, None => continue };
        // card bg
        let cb = CreateSolidBrush(rgb(c_menu_bg())); let cr_ = RECT { left: p(r.0), top: p(r.1), right: p(r.2), bottom: p(r.3) }; FillRect(dc, &cr_, cb); DeleteObject(cb);
        let tx = p(r.0) + p(12);
        let ty = p(r.1) + p(10);
        draw_text(dc, &e.name, tx, ty, txt, 13, 700, sc);
        draw_text(dc, &tf!("от {}", "by {}", ja: "作者 {}", pt: "por {}", zh: "作者 {}", cs: "od {}", es: "por {}", de: "von {}", fr: "par {}", tr: "geliştiren: {}", tw: "作者 {}", ko: "제작: {}", uk: "автор: {}", e.author), tx, ty + p(20), dim, 11, 400, sc);
        draw_text(dc, &e.category, tx, ty + p(38), dim, 11, 400, sc);
        // Reviewed badge
        let badge = t!("Проверено", "Reviewed", ja: "レビュー済み", pt: "Revisado", zh: "已审核", cs: "Zkontrolováno", es: "Revisado", de: "Geprüft", fr: "Vérifié", tr: "İncelendi", tw: "已審核", ko: "검토됨", uk: "Перевірено");
        draw_text(dc, badge, tx, ty + p(56), acc, 10, 700, sc);
        // button
        let br = button_rect(r);
        let installed = store::is_installed(&e.name);
        let label = if installed { t!("Удалить", "Remove", ja: "削除", pt: "Remover", zh: "移除", cs: "Odebrat", es: "Quitar", de: "Entfernen", fr: "Supprimer", tr: "Kaldır", tw: "移除", ko: "제거", uk: "Видалити").to_string() } else { t!("Установить", "Install", ja: "インストール", pt: "Instalar", zh: "安装", cs: "Nainstalovat", es: "Instalar", de: "Installieren", fr: "Installer", tr: "Yükle", tw: "安裝", ko: "설치", uk: "Встановити").to_string() };
        let bb = CreateSolidBrush(rgb(if installed { (0x80,0x40,0x40) } else { acc })); let brr = RECT { left: p(br.0), top: p(br.1), right: p(br.2), bottom: p(br.3) }; FillRect(dc, &brr, bb); DeleteObject(bb);
        let fg = if installed { (255, 255, 255) } else { c_on_accent() };
        draw_text(dc, &label, p(br.0) + p(8), p(br.1) + p(4), fg, 11, 700, sc);
    }
    // status line
    let n = match &ss(|s| s.list.clone()) { Some(Some(v)) => v.len(), Some(None) => 0, None => 0 };
    let loading = ss(|s| s.list.is_none());
    let noconn = ss(|s| matches!(s.list, Some(None)));
    let busy = ss(|s| s.busy);
    let status = ss(|s| s.status.clone());
    let msg = if busy { t!("Установка…", "Installing…", ja: "インストール中…", pt: "Instalando…", zh: "安装中…", cs: "Instaluji…", es: "Instalando…", de: "Wird installiert…", fr: "Installation…", tr: "Yükleniyor…", tw: "安裝中…", ko: "설치 중…", uk: "Встановлення…").to_string() }
             else if !status.is_empty() { status }
             else if loading { t!("Загрузка…", "Loading…", ja: "読み込み中…", pt: "Carregando…", zh: "加载中…", cs: "Načítání…", es: "Cargando…", de: "Wird geladen…", fr: "Chargement…", tr: "Yükleniyor…", tw: "載入中…", ko: "불러오는 중…", uk: "Завантаження…").to_string() }
             else if noconn { t!("Нет соединения", "No connection", ja: "接続なし", pt: "Sem conexão", zh: "无连接", cs: "Žádné připojení", es: "Sin conexión", de: "Keine Verbindung", fr: "Aucune connexion", tr: "Bağlantı yok", tw: "無連線", ko: "연결 없음", uk: "Немає з’єднання").to_string() }
             else if n == 0 { t!("Пока нет одобренных проектов", "No approved projects yet", ja: "承認済みプロジェクトはまだありません", pt: "Ainda não há projetos aprovados", zh: "暂无已批准的项目", cs: "Zatím žádné schválené projekty", es: "Aún no hay proyectos aprobados", de: "Noch keine freigegebenen Projekte", fr: "Aucun projet approuvé pour l’instant", tr: "Henüz onaylanmış proje yok", tw: "尚無已核准的專案", ko: "아직 승인된 프로젝트가 없습니다", uk: "Ще немає схвалених проєктів").to_string() }
             else { tf!("Одобренных проектов: {n}", "{n} approved projects", ja: "承認済みプロジェクト {n} 件", pt: "{n} projetos aprovados", zh: "{n} 个已批准的项目", cs: "Schválené projekty: {n}", es: "{n} proyectos aprobados", de: "{n} freigegebene Projekte", fr: "{n} projets approuvés", tr: "{n} onaylanmış proje", tw: "{n} 個已核准的專案", ko: "승인된 프로젝트 {n}개", uk: "Схвалених проєктів: {n}") };
    draw_text(dc, &msg, p(SIDE), p(AH - FOOT_H - 24), dim, 11, 400, sc);
    // footer report link
    draw_text(dc, t!("Сообщить о проблеме", "Report an issue", ja: "問題を報告", pt: "Reportar um problema", zh: "报告问题", cs: "Nahlásit problém", es: "Informar de un problema", de: "Problem melden", fr: "Signaler un problème", tr: "Sorun bildir", tw: "回報問題", ko: "문제 신고", uk: "Повідомити про проблему"), p(SIDE), p(AH - FOOT_H + 12), acc, 11, 600, sc);
    BitBlt(dc0, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

fn draw_text(dc: HDC, s: &str, x: i32, y: i32, fg: Rgb, size: i32, weight: i32, sc: f32) {
    unsafe {
        let f = ss(|st| {
            *st.fonts.entry((size, weight)).or_insert_with(|| {
                CreateFontW(-((size as f32 * sc).round() as i32), 0,0,0, weight,0,0,0, DEFAULT_CHARSET as _,0,0,CLEARTYPE_QUALITY as _,0, wide(winrust_common::style::ui_face()).as_ptr()) as isize
            })
        });
        let of = SelectObject(dc, f as *mut _);
        SetTextColor(dc, rgb(fg));
        SetBkMode(dc, 1);
        let mut r = RECT { left: x, top: y, right: x + 600, bottom: y + 40 };
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        SelectObject(dc, of);
    }
}
