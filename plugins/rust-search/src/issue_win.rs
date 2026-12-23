//! Issue tool: a small dialog that collects a report type, title and description, then opens a pre-filled
//! GitHub issue (or the security advisory page) in the browser. Drawn in the WinRust style.
use super::*;
use winrust_common::{t, tf};
use windows_sys::Win32::Graphics::Gdi::{DrawTextW, DT_LEFT, DT_SINGLELINE};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, WS_CHILD, WS_VISIBLE, GetWindowTextW, GetWindowTextLengthW};

const IW: i32 = 520;
const IH: i32 = 460;
const TITLE_H: i32 = 44;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Type(u8), Submit }

#[derive(Default)]
struct St {
    hwnd: isize,
    _main: isize,
    scale: f32,
    fonts: Vec<isize>,
    edit_bg: isize,
    typ: u8,
}
thread_local!(static S: RefCell<St> = RefCell::new(St::default()));
fn ss<R>(f: impl FnOnce(&mut St) -> R) -> R { S.with(|s| f(&mut s.borrow_mut())) }

static EDIT_TITLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static EDIT_DESC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub unsafe fn open(main: HWND) {
    let old = ss(|s| s.hwnd) as HWND;
    if !old.is_null() && IsWindow(old) != 0 {
        ShowWindow(old, SW_RESTORE); winrust_common::fg::force(old); return;
    }
    static CLASS: std::sync::Once = std::sync::Once::new();
    let cls = wide("rs_issue");
    CLASS.call_once(|| {
        RegisterClassW(&WNDCLASSW { style: 0, lpfnWndProc: Some(proc_), cbClsExtra: 0, cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()), hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: null_mut(),
            lpszMenuName: null(), lpszClassName: cls.as_ptr() });
    });
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let wa = mi.rcWork;
    let sc = ss(|s| s.scale);
    let sc = if sc == 0.0 { 
        // compute scale like store_win
        let dc = GetDC(null_mut()); let dpi = GetDeviceCaps(dc, 88 /*LOGPIXELSX*/); ReleaseDC(null_mut(), dc);
        (dpi as f32 / 96.0).max(0.5)
    } else { sc };
    let (w, h) = (((IW as f32 * sc) as i32).min(wa.right - wa.left), ((IH as f32 * sc) as i32).min(wa.bottom - wa.top));
    let title = wide(t!("Сообщить о проблеме", "Report an issue", ja: "問題を報告", pt: "Reportar problema", zh: "报告问题", cs: "Nahlásit problém", es: "Informar de un problema", de: "Problem melden", fr: "Signaler un problème", tr: "Sorun bildir", tw: "回報問題", ko: "문제 신고", uk: "Повідомити про проблему"));
    let hw = CreateWindowExW(WS_EX_APPWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
        wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2, w, h,
        null_mut(), null_mut(), GetModuleHandleW(null()), null());
    if hw.is_null() { return; }
    ss(|s| *s = St { hwnd: hw as isize, _main: main as isize, scale: sc, typ: 0, ..Default::default() });
    let p = |v: i32| (v as f32 * sc).round() as i32;
    // flat fields: no WS_BORDER and no style frame; paint() draws a rounded card behind each (the other WinRust apps)
    let et = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), (WS_CHILD | WS_VISIBLE) | ES_AUTOVSCROLL as u32,
        p(24), p(150), p(IW - 48), p(28), hw, null_mut(), GetModuleHandleW(null()), null());
    EDIT_TITLE.store(et as isize, std::sync::atomic::Ordering::Relaxed);
    let ed = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), (WS_CHILD | WS_VISIBLE) | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
        p(24), p(190), p(IW - 48), p(160), hw, null_mut(), GetModuleHandleW(null()), null());
    EDIT_DESC.store(ed as isize, std::sync::atomic::Ordering::Relaxed);
    restyle(hw);
    ShowWindow(hw, SW_SHOW);
    winrust_common::fg::force(hw);
}

unsafe fn restyle(h: HWND) {
    let scale = ss(|s| s.scale);
    let round = if style().square() { 1i32 } else if style().flat() { 3i32 } else { 2i32 };
    let dark = !style().light() as i32;
    let border = rgb(c_border()) as i32;
    DwmSetWindowAttribute(h, 33, &round as *const _ as _, 4);
    DwmSetWindowAttribute(h, 20, &dark as *const _ as _, 4);
    DwmSetWindowAttribute(h, 34, &border as *const _ as _, 4);
    winrust_common::icons::apply(h, 1);
    let f = |px: i32, w: i32, face: &str| CreateFontW(-((px as f32 * scale).round() as i32), 0,0,0, w,0,0,0, DEFAULT_CHARSET as _,0,0,CLEARTYPE_QUALITY as _,0, wide(face).as_ptr()) as isize;
    let (face, _) = (ui_face(), winrust_common::style::icon_face());
    let fonts = vec![f(14, 700, face), f(12, 400, face)];
    let title_font = fonts[1] as WPARAM;
    let desc_font = fonts[1] as WPARAM;
    let title = EDIT_TITLE.load(std::sync::atomic::Ordering::Relaxed) as HWND;
    let desc = EDIT_DESC.load(std::sync::atomic::Ordering::Relaxed) as HWND;
    if !title.is_null() { SendMessageW(title, WM_SETFONT, title_font, 1); InvalidateRect(title, null(), 1); }
    if !desc.is_null() { SendMessageW(desc, WM_SETFONT, desc_font, 1); InvalidateRect(desc, null(), 1); }
    let brush = CreateSolidBrush(rgb(c_menu_bg()));
    let old_brush = ss(|s| std::mem::replace(&mut s.edit_bg, brush as isize));
    if old_brush != 0 { DeleteObject(old_brush as _); }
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
        WM_LBUTTONUP => { click(h, hit_at(pos().0, pos().1)); 0 }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, rgb(c_text()));
            SetBkColor(dc, rgb(c_menu_bg()));
            ss(|s| s.edit_bg) as LRESULT
        }
        WM_PAINT => { paint(h); 0 }
        WM_DESTROY => {
            for f in ss(|s| std::mem::take(&mut s.fonts)) { DeleteObject(f as _); }
            let brush = ss(|s| std::mem::replace(&mut s.edit_bg, 0));
            if brush != 0 { DeleteObject(brush as _); }
            ss(|s| s.hwnd = 0); 0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

fn hit_at(x: i32, y: i32) -> Option<Hit> {
    let sc = ss(|s| s.scale);
    let (x, y) = ((x as f32 / sc) as i32, (y as f32 / sc) as i32);
    for i in 0..4u8 {
        let l = 24 + i as i32 * 120;
        if (l..l + 110).contains(&x) && (100..132).contains(&y) { return Some(Hit::Type(i)); }
    }
    if (24..160).contains(&x) && (370..402).contains(&y) { return Some(Hit::Submit); }
    None
}

unsafe fn click(h: HWND, hit: Option<Hit>) {
    match hit {
        Some(Hit::Type(i)) => { ss(|s| s.typ = i); InvalidateRect(h, null(), 0); }
        Some(Hit::Submit) => {
            let typ = ss(|s| s.typ);
            let kind = match typ { 1 => "Idea", 2 => "Question", 3 => "Security", _ => "Bug" };
            let title = get_edit(EDIT_TITLE.load(std::sync::atomic::Ordering::Relaxed) as HWND);
            let desc = get_edit(EDIT_DESC.load(std::sync::atomic::Ordering::Relaxed) as HWND);
            if typ == 3 {
                let _ = winrust_common::store::open_in_browser(&winrust_common::store::advisory_url("HuhDept/WinRust"));
                let _ = DestroyWindow(h); return;
            }
            let version = winrust_common::install::installed_version().unwrap_or_else(|| "unknown".to_string());
            let body = winrust_common::store::issue_tool_body(kind, &desc, &version, winrust_common::windows_build(), None);
            let t = if title.is_empty() { tf!("{kind}: сообщение из WinRust", "{kind} from WinRust", ja: "WinRust からの {kind}", pt: "{kind} da WinRust", zh: "来自 WinRust 的{kind}", cs: "{kind} z WinRust", es: "{kind} de WinRust", de: "{kind} aus WinRust", fr: "{kind} depuis WinRust", tr: "WinRust’tan {kind}", tw: "來自 WinRust 的{kind}", ko: "WinRust에서 보낸 {kind}", uk: "{kind} з WinRust") } else { title };
            let url = winrust_common::store::issue_url("HuhDept/WinRust", &t, &body);
            let _ = winrust_common::store::open_in_browser(&url);
            let _ = DestroyWindow(h);
        }
        _ => {}
    }
}

fn get_edit(hw: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hw);
        if n <= 0 { return String::new(); }
        let mut buf = vec![0u16; (n + 1) as usize];
        GetWindowTextW(hw, buf.as_mut_ptr(), n + 1);
        String::from_utf16_lossy(&buf[..n as usize])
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
    draw_text(dc, t!("Сообщить о проблеме", "Report an issue", ja: "問題を報告", pt: "Reportar problema", zh: "报告问题", cs: "Nahlásit problém", es: "Informar de un problema", de: "Problem melden", fr: "Signaler un problème", tr: "Sorun bildir", tw: "回報問題", ko: "문제 신고", uk: "Повідомити про проблему"), p(24), p(12), txt, 14, 700, sc);
    let types = [
        t!("Ошибка", "Bug", ja: "バグ", pt: "Erro", zh: "错误", cs: "Chyba", es: "Error", de: "Fehler", fr: "Bogue", tr: "Hata", tw: "錯誤", ko: "버그", uk: "Помилка"),
        t!("Идея", "Idea", ja: "アイデア", pt: "Ideia", zh: "想法", cs: "Nápad", es: "Idea", de: "Idee", fr: "Idée", tr: "Fikir", tw: "想法", ko: "아이디어", uk: "Ідея"),
        t!("Вопрос", "Question", ja: "質問", pt: "Pergunta", zh: "问题", cs: "Otázka", es: "Pregunta", de: "Frage", fr: "Question", tr: "Soru", tw: "問題", ko: "질문", uk: "Питання"),
        t!("Безопасность", "Security", ja: "セキュリティ", pt: "Segurança", zh: "安全", cs: "Zabezpečení", es: "Seguridad", de: "Sicherheit", fr: "Sécurité", tr: "Güvenlik", tw: "安全性", ko: "보안", uk: "Безпека"),
    ];
    let typ = ss(|s| s.typ);
    for i in 0..4u8 {
        let l = p(24 + i as i32 * 120); let t_ = p(100); let r = l + p(110); let b = t_ + p(32);
        let fillc = if typ == i { acc } else { c_menu_bg() };
        let br = CreateSolidBrush(rgb(fillc)); let rr = RECT { left: l, top: t_, right: r, bottom: b }; FillRect(dc, &rr, br); DeleteObject(br);
        let fg = if typ == i { c_on_accent() } else { txt };
        draw_text(dc, types[i as usize], l + p(8), t_ + p(10), fg, 12, 600, sc);
    }
    draw_text(dc, t!("Название", "Title", ja: "タイトル", pt: "Título", zh: "标题", cs: "Název", es: "Título", de: "Titel", fr: "Titre", tr: "Başlık", tw: "標題", ko: "제목", uk: "Назва"), p(24), p(132), dim, 11, 400, sc);
    draw_text(dc, t!("Описание", "Description", ja: "説明", pt: "Descrição", zh: "描述", cs: "Popis", es: "Descripción", de: "Beschreibung", fr: "Description", tr: "Açıklama", tw: "描述", ko: "설명", uk: "Опис"), p(24), p(172), dim, 11, 400, sc);
    // the fields' cards: colour of the edit background (WM_CTLCOLOREDIT), rounded; the fields themselves have no frame
    for (x, y, w, h, rad) in [(p(24), p(150), p(IW - 48), p(28), 12), (p(24), p(190), p(IW - 48), p(160), 8)] {
        let rgn = CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, p(rad) * 2, p(rad) * 2);
        let br = CreateSolidBrush(rgb(c_menu_bg()));
        FillRgn(dc, rgn, br);
        DeleteObject(br as _);
        DeleteObject(rgn as _);
    }
    let sb = (p(24), p(370), p(160), p(402));
    let br = CreateSolidBrush(rgb(acc)); let rr = RECT { left: sb.0, top: sb.1, right: sb.2, bottom: sb.3 }; FillRect(dc, &rr, br); DeleteObject(br);
    draw_text(dc, t!("Отправить", "Submit", ja: "送信", pt: "Enviar", zh: "提交", cs: "Odeslat", es: "Enviar", de: "Absenden", fr: "Envoyer", tr: "Gönder", tw: "送出", ko: "제출", uk: "Надіслати"), sb.0 + p(8), sb.1 + p(10), c_on_accent(), 12, 700, sc);
    draw_text(dc, t!("Откроет GitHub в браузере. WinRust ничего не публикует за вас.", "Opens GitHub in your browser. WinRust never posts for you.", ja: "ブラウザーで GitHub を開きます。WinRust が代わりに投稿することはありません。", pt: "Abre o GitHub no navegador. A WinRust nunca publica por você.", zh: "在浏览器中打开 GitHub。WinRust 不会代你发布。", cs: "Otevře GitHub v prohlížeči. WinRust za vás nic nezveřejňuje.", es: "Abre GitHub en tu navegador. WinRust nunca publica por ti.", de: "Öffnet GitHub im Browser. WinRust veröffentlicht nie für dich.", fr: "Ouvre GitHub dans votre navigateur. WinRust ne publie jamais à votre place.", tr: "GitHub’ı tarayıcınızda açar. WinRust sizin adınıza hiçbir şey yayınlamaz.", tw: "在瀏覽器中開啟 GitHub。WinRust 不會代你發布。", ko: "브라우저에서 GitHub를 엽니다. WinRust는 대신 게시하지 않습니다.", uk: "Відкриє GitHub у браузері. WinRust ніколи не публікує за вас."), p(24), p(410), dim, 10, 400, sc);
    BitBlt(dc0, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

unsafe fn draw_text(dc: HDC, s: &str, x: i32, y: i32, fg: Rgb, size: i32, weight: i32, sc: f32) {
    let f = CreateFontW(-((size as f32 * sc).round() as i32), 0,0,0, weight,0,0,0, DEFAULT_CHARSET as _,0,0,CLEARTYPE_QUALITY as _,0, wide(winrust_common::style::ui_face()).as_ptr());
    let of = SelectObject(dc, f);
    SetTextColor(dc, rgb(fg));
    SetBkMode(dc, 1); // TRANSPARENT
    let mut r = RECT { left: x, top: y, right: x + 400, bottom: y + 40 };
    // top-aligned at the given y: centred in the 40 px box the text sat 13 px too low and went under the fields
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_LEFT | DT_SINGLELINE);
    SelectObject(dc, of);
    DeleteObject(f);
}
