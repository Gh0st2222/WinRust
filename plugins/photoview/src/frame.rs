use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::{Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE}, Gdi::{RedrawWindow, RDW_FRAME, RDW_INVALIDATE}},
    UI::{Accessibility::{HIGHCONTRASTW, HCF_HIGHCONTRASTON}, WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW}},
};

/// The viewer keeps a neutral canvas for photos; the native frame follows WinRust.
pub(super) fn apply(hwnd: HWND) {
    let mut contrast = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let high_contrast = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize, (&raw mut contrast).cast(), 0) } != 0
        && contrast.dwFlags & HCF_HIGHCONTRASTON != 0;
    if !high_contrast {
        // the shared frame: the style's corners, hairline border (the Oxid accent ring) and caption tint
        unsafe { winrust_common::style::apply_frame(hwnd, None, None) };
        return;
    }
    // A contrast theme keeps the caption, its buttons and the border; only the corner preference follows the style.
    let s = winrust_common::style::style();
    let set = |attr: i32, value: u32| unsafe { DwmSetWindowAttribute(hwnd, attr as u32, (&raw const value).cast(), size_of::<u32>() as u32) };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, 0);
    set(DWMWA_WINDOW_CORNER_PREFERENCE, if s.square() { 1 } else if s.flat() { 3 } else { 2 });
    set(DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
    set(DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT);
}

pub(super) fn refresh(hwnd: HWND) {
    winrust_common::style::reload();
    apply(hwnd);
    unsafe { RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_FRAME | RDW_INVALIDATE) };
}
