//! Which top-level windows belong in the shell's window lists (topbar buttons, Alt+Tab, Win+D), as a pure rule.
//! The enumeration callbacks in `desktop.rs` and in topbar read the Win32 values and ask here.

/// `WS_EX_APPWINDOW`: the window asks for a taskbar button even when it has an owner.
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;

/// A window is listed when it has a title, and also when it has none but asks for a taskbar button.
///
/// `title` is `GetWindowTextLengthW(h) > 0`. GPUI and other apps that draw their own titlebar leave
/// `lpWindowName` empty while creating a normal `WS_EX_APPWINDOW` window; requiring a title there dropped a
/// running app from the taskbar, from Alt+Tab and from Win+D, so it looked as if it had crashed (#564).
pub fn listed(title: bool, ex: u32) -> bool {
    title || ex & WS_EX_APPWINDOW != 0
}

/// An owned window gets no button unless it asks for one, as on Windows' taskbar. VB6 and Delphi programs own their main
/// window by a hidden one (XYplorer, #996).
pub fn owner_allows(owned: bool, ex: u32) -> bool {
    !owned || ex & WS_EX_APPWINDOW != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_owned_window_needs_to_ask_for_a_button() {
        assert!(owner_allows(false, 0));
        assert!(owner_allows(true, WS_EX_APPWINDOW));
        assert!(!owner_allows(true, 0)); // dialogs
    }

    #[test]
    fn titled_window_is_listed() {
        assert!(listed(true, 0));
        assert!(listed(true, WS_EX_APPWINDOW));
    }

    #[test]
    fn untitled_appwindow_is_listed() {
        // prime-agent-app: visible, unowned, WS_EX_APPWINDOW, lpWindowName = ""
        assert!(listed(false, WS_EX_APPWINDOW));
    }

    #[test]
    fn untitled_plain_window_is_not_listed() {
        // hidden helpers and splash windows have no title and no taskbar button
        assert!(!listed(false, 0));
        assert!(!listed(false, 0x0000_0080)); // WS_EX_TOOLWINDOW
    }
}
