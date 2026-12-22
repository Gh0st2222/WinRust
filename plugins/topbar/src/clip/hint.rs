//! Non-activating confirmation, independent of tray hover and the optional preview card.
use super::*;

thread_local! { static HINT: std::cell::Cell<HWND> = const { std::cell::Cell::new(null_mut()) }; }

pub(crate) unsafe fn dismiss() {
    let old = HINT.get();
    if !old.is_null() { DestroyWindow(old); }
}

pub(crate) unsafe fn show(bar: HWND, saved: bool) {
    let name = crate::wide("WinRustShotHint");
    let hi = GetModuleHandleW(null());
    let mut hw = HINT.get();
    if hw.is_null() {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: name.as_ptr(), ..zeroed() });
        hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            name.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, bar, null_mut(), hi, null());
        if hw.is_null() { return; }
        HINT.set(hw);
        SetLayeredWindowAttributes(hw, 0, 245, LWA_ALPHA);
    }
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info);
    let area = info.rcWork;
    let k = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(bar) as i32;
    let (w, h) = (320*k/96, 44*k/96);
    SetWindowLongPtrW(hw, GWLP_USERDATA, saved as isize);
    SetWindowRgn(hw, CreateRoundRectRgn(0, 0, w+1, h+1, h/2, h/2), 0);
    SetWindowPos(hw, HWND_TOPMOST, (area.left + area.right - w)/2, area.bottom - h*2, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(hw, null(), 0);
    SetTimer(hw, 1, 2400, None);
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => { DestroyWindow(hw); 0 }
        WM_DESTROY => { HINT.set(null_mut()); 0 }
        WM_NCHITTEST => HTTRANSPARENT as _,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hw, &mut ps);
            let mut r: RECT = zeroed();
            GetClientRect(hw, &mut r);
            let bg = CreateSolidBrush(rgb(28, 32, 40));
            FillRect(dc, &r, bg);
            DeleteObject(bg);
            let font = CreateFontW(-r.bottom/3, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, crate::wide(ui_face()).as_ptr());
            let old = SelectObject(dc, font);
            SetTextColor(dc, rgb(250, 251, 255));
            SetBkMode(dc, TRANSPARENT as i32);
            let label = if GetWindowLongPtrW(hw, GWLP_USERDATA) != 0 {
                t!("Снимок сохранён", "Screenshot saved", ja: "スクリーンショットを保存しました", pt: "Captura de tela salva", zh: "截图已保存", cs: "Snímek obrazovky uložen", es: "Captura de pantalla guardada", de: "Screenshot gespeichert", fr: "Capture d’écran enregistrée", tr: "Ekran görüntüsü kaydedildi", tw: "已儲存螢幕擷取畫面", ko: "스크린샷을 저장했습니다")
            } else { t!("Снимок скопирован", "Screenshot copied to clipboard", ja: "スクリーンショットをクリップボードにコピーしました", pt: "Captura de tela copiada para a área de transferência", zh: "已截屏并复制到剪贴板", cs: "Snímek obrazovky zkopírován do schránky", es: "Captura de pantalla copiada al portapapeles", de: "Screenshot in die Zwischenablage kopiert", fr: "Capture d’écran copiée dans le presse-papiers", tr: "Ekran görüntüsü panoya kopyalandı", tw: "已將螢幕擷取畫面複製到剪貼簿", ko: "스크린샷을 클립보드에 복사했습니다") };
            DrawTextW(dc, crate::wide(label).as_mut_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(dc, old);
            DeleteObject(font);
            EndPaint(hw, &ps);
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}
