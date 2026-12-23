#![windows_subsystem = "windows"]
// rust-settings [page]   A small Settings window that does not need Explorer or the Store Settings app.
// Pages: Display (resolution, refresh rate, scale, orientation, HDR, night light, arrangement of several displays by dragging), Sound (output/input
// device, volume, mute, volume per app), Power & storage (battery, power plan, drives with the disk model and SSD/HDD, disk cleanup), Network (adapters, Wi-Fi on every adapter:
// radio, connect with a password or 802.1X user name/password, hidden networks, disconnect/forget on right click; mobile hotspot; VPN; proxy), Bluetooth (radio,
// airplane mode, paired and nearby devices), Apps (installed programs, uninstall), Default apps (WinRust Notepad, WinRust
// Player, Photo Viewer and the wintools redirects: which file types and programs already open with them, links to Windows'
// Default apps page), Windows Update (check, install), Personalization, Right-click menu, Security, Shortcuts, About.
// Without `page` (or with a bare ms-settings:, Win+I) it opens the home grid of pages. `page` is a name or an ms-settings: address;
// anything unknown opens the first page. Esc goes back to the grid and closes from it, Up/Down change the page.
// A new resolution or refresh rate is temporary until confirmed: Enter keeps it, Esc or 15 s without a key goes back.
// Safety: only documented Win32/WinRT calls (the one undocumented piece is the default-device switch of the sound panel, see audio.rs);
// written are the HKCU values in `pages()`, the proxy values, the display mode and layout, the audio volume/mute/default device,
// Wi-Fi profiles through the WLAN API (a password typed here goes only into the profile Windows stores), the night-light setting;
// started: a program's own uninstaller after a second click, this exe again for the night-light filter, and on the Security page
// Defender's MpCmdRun.exe and wevtutil.exe with fixed arguments (plus the folder picked for a scan). No shell, no strings run as commands.
// Display: resolution, refresh rate, scale (undocumented DisplayConfig type -4, the one Windows' Settings uses), orientation, HDR.
// Several displays: pick the display the rows act on, extend/duplicate/one screen only (confirmed like a resolution), make main.
// shortcut: night light is a colour filter of our own (a gamma ramp kept by a helper process), not Windows' schedule-driven one (an undocumented per-build blob).
#[macro_use]
extern crate winrust_common;
mod glyphs;
mod handlers;
mod home;
use handlers::*;
mod audio;
mod bt;
mod default_apps;
mod disk;
mod display;
mod ext;
mod hotspot;
mod menu;
mod net;
mod power;
mod sys;
mod wifi;
mod wu;
mod labels;
mod live;
mod look;
mod rows;
mod security;
mod scrollbar;
mod draw;
mod titlebar;
mod input;
mod prompts;
use labels::*;
use rows::*;
use draw::*;
use input::*;
use prompts::*;
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use sys::wide;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    NetworkManagement::WiFi::wlan_notification_acm_connection_complete,
    System::{
        LibraryLoader::GetModuleHandleW,
        Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        SystemInformation::*,
    },
    UI::{HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const STORAGE_SENSE: &str = r"Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy";
const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

enum Row {
    /// On when the DWORD equals `on_when`; a missing value counts as `default`.
    Toggle { label: String, key: &'static str, name: &'static str, on_when: u32, default: u32 },
    Info(String, String),
    /// A single horizontal progress bar row (label on left, accent percentage on right, bar below).
    Progress(String, u8),
    /// A click does `Op`; the value shown is read live.
    Cycle(String, fn() -> String, Op),
    /// The volume of the speakers, the microphone or one app.
    Slider(String, audio::Src),
    /// A row that does `Cmd` on a click; the value is shown dim on the right.
    Item(String, String, Cmd),
    /// One of the four slots of the display-arrangement picture; every slot draws its own quarter of it.
    Arrange(u8),
    /// A network adapter; a click shows or hides its details (the Info rows after it) when `bool` is set.
    Adapter(net::Adapter, bool),
    /// A section title above a group of rows (not clickable).
    Header(String),
    /// A switch whose state is read live (None: no such device, drawn disabled); a click does `Op`.
    Switch(String, fn() -> Option<bool>, Op),
    /// A visible Wi-Fi network and its status text: a click connects (asking for a password when it has no profile),
    /// a right click disconnects or forgets a saved one.
    Wifi(wifi::Net, String),
    /// A non-clickable status row of the Default apps page: label, status text, colour (green check: done).
    State(String, String, Tone),
    /// A right-click menu extension: its switch blocks or unblocks the CLSID.
    Menu(menu::Entry),
    /// An optional Windows update (id, title, picked): its switch picks it for "Install selected".
    Optional(String, String, bool),
    /// One row of the style gallery; like `Arrange`, every row draws its part of a two-row line of cards.
    Styles(u8),
    /// The colour circles, over two rows.
    Swatches(u8),
    /// One of the four slots of the wallpaper's picture, drawn like `Arrange`.
    Preview(u8),
}

/// How a `Row::State` shows its value: good (green with a check), needs setup (accent), or not installed / inactive (dim).
#[derive(Clone, Copy)]
enum Tone {
    Good,
    Todo,
    Off,
}

#[derive(Clone, Copy)]
enum Op {
    Res,
    Hz,
    Mute,
    MicMute,
    Orient,
    Scale,
    Hdr,
    Monitor,  // which display the rows below act on
    Topology, // extend / duplicate / one screen only
    Primary,  // make the selected display the main one
    BarHere,  // the topbar's taskbar on the selected display (not the main one)
    Screen,
    Sleep,
    Lid { battery: bool, actions: power::LidActions },
    Plan,
    Radio,  // Wi-Fi on/off
    Hidden, // asks for the name of a hidden network
    Nop, // a live value that does nothing when clicked
    OutDev, // playback device
    InDev,  // recording device
    Night,  // night-light strength
    Proxy,  // asks for the proxy address
    Pac,    // asks for the proxy script address
    Bt,     // Bluetooth radio
    Air,    // airplane mode
    Hot,    // mobile hotspot on/off
    HotName, // asks for the hotspot's network name
    HotPass, // asks for the hotspot's password
    UiLang, // the language of every WinRust program
    SettingsLayout, // grid home vs left sidebar list
    Look(u8), // a setting of the WinRust bar, see look.rs
    GlassFrost, // Oxid: frosted glass behind the windows on or off (glass.txt liquid)
    GlassLive,  // Oxid: the glass follows the desktop in real time or only when a window moves (glass.txt live)
    WinRustAutoUpdate, // turns WinRust's scheduled auto-update on/off
    WinRustNotifyOnly, // switch between silent auto-install and notify-before-install
    LiveScreen, // which display the video rows below act on
    LiveVolume,
    LiveSpeed,
    LiveFit,
    LivePause,
    FwDomain,
    FwPrivate,
    FwPublic,
    SmartScreen,
    Pua,
    EdgeSmartScreen,
    EdgePua,
    Cfa,
    MemoryIntegrity,
}

/// The languages the drop-down offers, in the order it shows them.
const LANGS: [winrust_common::Lang; 13] = [winrust_common::Lang::En, winrust_common::Lang::Ru, winrust_common::Lang::Ja, winrust_common::Lang::Pt, winrust_common::Lang::Zh, winrust_common::Lang::Cs, winrust_common::Lang::Es, winrust_common::Lang::De, winrust_common::Lang::Fr, winrust_common::Lang::Tr, winrust_common::Lang::ZhTw, winrust_common::Lang::Ko, winrust_common::Lang::Uk];

#[derive(Clone)]
enum Cmd {
    Vpn(ext::Vpn),
    CleanTemp,
    EmptyBin,
    /// Check for a newer WinRust without admin rights (read-only).
    WinRustUpdate,
    /// Apply a detected WinRust update in-place inside Settings (asks UAC when clicked).
    WinRustApply(String),
    /// Restart one stale updated component in-place from Settings.
    WinRustRestart(&'static str),
    /// Restart all stale updated components in-place from Settings.
    WinRustRestartAll,
    /// The uninstall command and the program's icon (file, index).
    Uninstall(String, Option<(String, i32)>),
    BtPair(String),
    BtDevice(String), // a paired device: click connects, right click offers to remove it
    BtScan,
    AppsSort,
    BtFiles(&'static str), // fsquirt.exe -send / -receive
    Check,
    Install,
    InstallPicked,
    PickUpdate(String),
    Wallpaper,
    OpenShortcuts(Option<&'static str>),
    /// A live wallpaper (a video of the user's own, or one of Wallpaper Engine's): a click plays it.
    Video(live::Video),
    LiveOff,
    /// Wallpaper Engine's own window.
    Engine,
    /// Asks for a video of the user's own and plays it.
    AddVideo,
    ResetColors,
    UiFont,
    ResetUiFont,
    /// Opens Windows Settings > Default apps on the page of this registered app; `true`: it is already the default.
    DefaultApps(String, bool),
    /// Defender's command line tool with these arguments.
    Defender(&'static [&'static str]),
    /// Opens a Windows Security (`windowsdefender://`) page directly.
    DefenderUri(&'static str),
    /// Asks for a folder and scans it.
    ScanFolder,
    /// Takes this file out of quarantine.
    Restore(String),
    /// Toggles a Defender setting (or opens Windows Security when Tamper Protection locks it).
    SecToggle(&'static str),
    /// Asks for a folder and adds it as a Defender exclusion.
    AddExclusion,
    /// Removes a Defender path exclusion after a second click.
    RemoveExclusion(String),
}

const CONFIRM_SECS: u32 = 15;
const WM_MOUSELEAVE: u32 = 0x02A3; // not in windows-sys' enabled modules

struct Page {
    title: String,
    rows: Vec<Row>,
}

#[derive(Default)]
struct App {
    pages: Vec<Page>,
    page: usize,
    home: bool,           // the grid of pages is on screen instead of `page`
    focus: Option<usize>, // the tile picked with the arrow keys
    dpi: i32,
    fonts: [isize; 6], // see refresh_fonts
    mono: bool,        // the fonts are the monospace ones of the terminal/tiling styles
    flat: bool,        // the section headers use the mono metadata face (the graphite style)
    pending: u32,      // seconds left to confirm a display change; 0 = nothing to confirm
    drag: Option<audio::Src>, // a volume slider is being dragged
    scroll: i32,       // how far the rows are scrolled up, logical px
    nav_scroll: i32,   // how far the list-layout sidebar is scrolled up, logical px
    hover: Option<usize>, // the clickable row under the pointer
    nav_hover: Option<usize>, // the sidebar item under the pointer (list layout)
    layout_hover: bool,       // the grid/list toggle button under the pointer
    sb_hover: bool,           // the pointer is over the window's own scrollbar
    sb_drag: Option<i32>,     // the scrollbar's thumb is being dragged: pointer y minus the thumb's top at the press
    prompt: Option<Prompt>, // the bottom bar asks for a Wi-Fi password or a hidden network's name
    edit: isize,            // its text field (HWND), 0 when no prompt
    app_query: String,      // lowercase search text on the Apps page
    msg: Option<String>,    // a Wi-Fi status shown in the bottom bar
    connecting: Option<(String, String, bool)>, // (SSID, profile, profile made just now): waiting for the result
    ticks: u32,             // network refreshes since start: every 8th also scans
    pick: Option<Pick>,     // an open drop-down list of values
    arr: Option<ArrDrag>,   // a display of the arrangement picture is being dragged
    layout: Vec<display::Mon>, // the displays as the picture shows them
    armed: Option<String>,  // the row (by label) whose destructive action waits for a second click
    apps: Option<Vec<ext::App>>, // the installed programs, read when the page opens
}

/// A display being dragged in the arrangement picture (desktop pixels).
struct ArrDrag {
    idx: usize,
    grab: (i32, i32), // pointer minus the display's corner
    cur: (i32, i32),  // where the corner is now
    moved: bool,
}

/// A drop-down list under a row: the values to choose from, the current one, and its animation.
struct Pick {
    op: Op,
    row: usize,
    items: Vec<String>,
    cur: Option<usize>,
    hover: Option<usize>,
    top: usize, // first visible item when the list is longer than PICK_MAX
    t0: std::time::Instant,
}

const PICK_ROW: i32 = 36;
const PICK_MAX: usize = 8;

enum Prompt {
    Ssid,
    /// The proxy address (false) or the proxy script address (true).
    Proxy(bool),
    /// An 802.1X network: first the user name, then the password.
    EapUser(wifi::Net),
    EapPass(wifi::Net, String),
    /// The network and whether it is a hidden one (then an empty password means an open network).
    Key(wifi::Net, bool),
    /// The mobile hotspot's network name / password.
    HotName,
    HotPass,
}
thread_local! { static APP: RefCell<App> = RefCell::new(App::default()) }

/// Words that select each page, in the order of `pages()`.
const PAGE_KEYS: [&[&str]; 14] = [&["display"], &["sound"], &["power", "battery", "storage"], &["network", "wifi", "ethernet"], &["bluetooth", "airplane"], &["apps"], &["defaultapps", "default"], &["update"], &["personal", "color", "theme"], &["contextmenu", "rightclick"], &["security", "defender"], &["shortcut", "hotkey", "keyboard"], &["winrust", "updater"], &["about"]];

const NET_PAGE: usize = 3;
const BT_PAGE: usize = 4;
const APPS_PAGE: usize = 5;
const DEFAULT_APPS_PAGE: usize = 6;
const WU_PAGE: usize = 7;
const MENU_PAGE: usize = 9;
const SECURITY_PAGE: usize = 10;
const SHORTCUTS_PAGE: usize = 11;
const WINRUST_UPDATE_PAGE: usize = 12;

thread_local! { static EXPANDED: RefCell<Option<String>> = const { RefCell::new(None) } } // the adapter whose details show
thread_local! { static RADIO: std::cell::Cell<Option<(bool, bool)>> = const { std::cell::Cell::new(None) } }

static BY_DATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The colours of the shared WinRust style (the topbar settings window picks it), derived once per paint: quiet surfaces a few
/// percent lighter than the background, hairline separators, one accent.
struct Theme {
    bg: u32,
    side: u32,
    card: u32,
    sep: u32,
    hover: u32,
    accent: u32,
    fg: u32,
    dim: u32,
    off: u32,
    square: bool,
    flat: bool, // the graphite look: hairline chrome, mono uppercase section bands, outlined controls
}

use winrust_common::style::rgb;

/// Icon and tile colour of each page, in the order of `pages()` (the coloured squares of macOS' System Settings).
const ICONS: [(&str, u32); 14] = [
    ("\u{E7F4}", rgb(10, 132, 255)),
    ("\u{E767}", rgb(255, 55, 95)),
    ("\u{E7E8}", rgb(48, 209, 88)),
    ("\u{E774}", rgb(50, 173, 230)),
    ("\u{E702}", rgb(0, 122, 255)),
    ("\u{E71D}", rgb(255, 159, 10)),
    ("\u{E8FB}", rgb(88, 86, 214)),
    ("\u{E895}", rgb(52, 199, 89)),
    ("\u{E771}", rgb(191, 90, 242)),
    ("\u{E8FD}", rgb(255, 159, 10)),
    ("\u{E83D}", rgb(48, 176, 199)),
    ("\u{E765}", rgb(50, 173, 230)),
    ("\u{E896}", rgb(118, 185, 0)),
    ("\u{E946}", rgb(142, 142, 147)),
];

const ROW_H: i32 = 52;
const ROWS_TOP: i32 = 84;
const COL_MAX: i32 = 760;

/// Desktop pixels <-> device pixels of the arrangement picture.
struct Map {
    s: f32,
    cx: f32,
    cy: f32,
    ox: f32,
    oy: f32,
}

impl Map {
    fn dev(&self, x: i32, y: i32) -> (i32, i32) {
        ((self.ox + (x as f32 - self.cx) * self.s) as i32, (self.oy + (y as f32 - self.cy) * self.s) as i32)
    }
    fn desk(&self, x: i32, y: i32) -> (i32, i32) {
        (((x as f32 - self.ox) / self.s + self.cx) as i32, ((y as f32 - self.oy) / self.s + self.cy) as i32)
    }
}

const SETTINGS_KEY: &str = r"Software\WinRust\Settings";
const LIST_LAYOUT_VAL: &str = "ListLayout";
const SIDE: i32 = 228;
const NAV_TOP: i32 = 54;
const NAV_H: i32 = 36;

thread_local! {
    static LIST_LAYOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn is_list_layout() -> bool {
    LIST_LAYOUT.get()
}

fn set_list_layout(on: bool) {
    LIST_LAYOUT.set(on);
    sys::set_hkcu_dword(SETTINGS_KEY, LIST_LAYOUT_VAL, u32::from(on));
}

enum Act {
    Menu(String, bool),
    Home,
    Page(usize),
    ToggleLayout,
    Flip(&'static str, &'static str, u32),
    Do(Op),
    Pick(Op, usize), // open the list of values of the row at this index
    Volume(f32, audio::Src),
    Cmd(Cmd),
    Arr(i32, i32),
    Gallery(i32, u8), // x and the gallery row
    Swatch(i32),
    Wifi(wifi::Net),
    Adapter(String),
    SecCard(usize),
}

const MSG_TIMER: usize = 5;
const MSG_MS: u32 = 2500;

const WM_NOTE: u32 = 0x8000 + 3; // WM_APP + 3: lParam is a Box<String> for the bottom bar
const WM_REFRESH: u32 = 0x8000 + 4; // WM_APP + 4: a thread finished, read the page again

const WM_EDIT_KEY: u32 = 0x8000 + 2; // WM_APP + 2: Enter or Esc in the prompt's field (wParam = the key)
const APP_SEARCH: i32 = 101;
const EM_LIMITTEXT: u32 = 0xC5;
const EM_SETSEL: u32 = 0xB1;
const EM_SETMARGINS: u32 = 0xD3;

/// The content area of the window: the client minus the title bar the app draws at the top.
pub(crate) fn content_rect(hwnd: HWND) -> RECT {
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    rc.bottom = (rc.bottom - titlebar::height()).max(0);
    rc
}

/// Mouse coordinates of the content area: the title bar takes the top rows.
fn content_lp(lp: LPARAM) -> LPARAM {
    let y = ((lp >> 16) as i16 as i32) - titlebar::height();
    ((((y as i16 as u16) as usize) << 16) | ((lp & 0xFFFF) as usize)) as LPARAM
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == winrust_common::style::msg() {
            winrust_common::style::reload(); // the style or UI font changed: repaint in it
            winrust_common::glass::refresh(hwnd);
            frame(hwnd);
            winrust_common::icons::apply(hwnd, 1);
            sync_ui_font_row(hwnd);
            InvalidateRect(hwnd, null(), 0); // without it the screen keeps the old look: a screenshot forces a repaint and shows the new one
            return 0;
        }
        if msg == winrust_common::shortcuts::msg() {
            winrust_common::shortcuts::reload();
            if APP.with_borrow(|a| a.page == SHORTCUTS_PAGE) {
                refresh_page(hwnd);
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
            return 0;
        }
        match msg {
            WM_NCCALCSIZE => {
                // the client covers the whole window: the title bar and the scrollbar are drawn by the app (glass in
                // Oxid); only a maximized window keeps its resize frame. Windows asks with wParam FALSE (a plain rect)
                // when the window is created: answering 0 there too is what stops it from adding a caption and borders
                if wp != 0 {
                    let p = &mut *(lp as *mut NCCALCSIZE_PARAMS);
                    let r = &mut p.rgrc[0];
                    if IsZoomed(hwnd) != 0 {
                        let fx = GetSystemMetrics(SM_CXFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                        let fy = GetSystemMetrics(SM_CYFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                        r.left += fx;
                        r.right -= fx;
                        r.top += fy;
                        r.bottom -= fy;
                    }
                }
                0
            }
            WM_NCHITTEST => {
                let (sx, sy) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
                let mut wr: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut wr);
                let (x, y) = (sx - wr.left, sy - wr.top);
                let mut cr: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut cr);
                let (w, h) = (cr.right, cr.bottom);
                if IsZoomed(hwnd) == 0 {
                    let b = GetSystemMetrics(SM_CXFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                    let (l, r, t, bt) = (x < b, x >= w - b, y < b, y >= h - b);
                    if l && t { return HTTOPLEFT as LRESULT; }
                    if r && t { return HTTOPRIGHT as LRESULT; }
                    if l && bt { return HTBOTTOMLEFT as LRESULT; }
                    if r && bt { return HTBOTTOMRIGHT as LRESULT; }
                    if l { return HTLEFT as LRESULT; }
                    if r { return HTRIGHT as LRESULT; }
                    if t { return HTTOP as LRESULT; }
                    if bt { return HTBOTTOM as LRESULT; }
                }
                if y < titlebar::height() {
                    // the bar drags the window (and double-click maximises); its buttons are the app's
                    return if titlebar::hit(x, y, w) != 0 { HTCLIENT } else { HTCAPTION } as LRESULT;
                }
                HTCLIENT as LRESULT
            }
            WM_PAINT => {
                paint(hwnd);
                0
            }
            WM_ERASEBKGND => 1,
            WM_ACTIVATE => {
                if wp != 0 {
                    winrust_common::glass::refresh(hwnd);
                    InvalidateRect(hwnd, null(), 0);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_MOVE => {
                winrust_common::glass::refresh(hwnd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_SIZE | WM_SETTINGCHANGE => {
                winrust_common::glass::refresh(hwnd);
                clamp_scroll(hwnd, 0);
                let (ed, dpi) = APP.with_borrow(|a| (a.edit, a.dpi));
                let search = GetDlgItem(hwnd, APP_SEARCH);
                if ed != 0 || !search.is_null() {
                    let rc = content_rect(hwnd);
                    let (field, e) = if ed != 0 { (ed as HWND, bar(rc.right, rc.bottom, dpi).1) } else { (search, search_rect(rc.right, dpi).1) };
                    MoveWindow(field, e.left, e.top + titlebar::height(), e.right - e.left, e.bottom - e.top, 1);
                }
                InvalidateRect(hwnd, null(), 0); // a changed theme repaints in it
                0
            }
            WM_COMMAND if wp & 0xffff == APP_SEARCH as usize && wp >> 16 == EN_CHANGE as usize && lp != 0 && GetDlgItem(hwnd, APP_SEARCH) == lp as HWND => {
                let text = edit_text(lp);
                APP.with_borrow_mut(|a| filter_apps(a, &text));
                refresh_page(hwnd);
                0
            }
            WM_CTLCOLOREDIT => {
                let t = theme();
                SetTextColor(wp as HDC, t.fg);
                let bg = if GetDlgCtrlID(lp as HWND) == APP_SEARCH { t.card } else { t.bg };
                SetBkColor(wp as HDC, bg);
                SetDCBrushColor(wp as HDC, bg);
                GetStockObject(DC_BRUSH) as LRESULT
            }
            WM_EDIT_KEY => {
                if wp == VK_RETURN as usize {
                    submit_prompt(hwnd);
                } else {
                    close_prompt(hwnd);
                    APP.with_borrow_mut(|a| a.msg = None);
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            wifi::WM_WIFI => {
                if wp as i32 == wlan_notification_acm_connection_complete && lp != 0 {
                    let (reason, profile) = *Box::from_raw(lp as *mut (u32, String));
                    // only the connection this window started: Windows also reports its own automatic ones
                    if let Some((ssid, prof, new)) = APP.with_borrow_mut(|a| a.connecting.take_if(|c| c.1 == profile)) {
                        KillTimer(hwnd, 3);
                        let m = (reason != 0).then(|| {
                            if new {
                                wifi::forget(&prof); // a wrong password is not kept: the next click asks again
                            }
                            tf!("Не удалось подключиться к «{}»: {}", "Could not connect to \"{}\": {}", ja: "「{}」に接続できませんでした: {}", pt: "Não foi possível conectar a \"{}\": {}", zh: "无法连接到“{}”：{}", es: "No se pudo conectar a «{}»: {}", de: "Verbindung mit „{}“ nicht möglich: {}", fr: "Impossible de se connecter à « {} » : {}", tr: "\"{}\" ağına bağlanılamadı: {}", tw: "無法連線至「{}」：{}", uk: "Не вдалося підключитися до «{}»: {}", ssid, wifi::reason_text(reason))
                        });
                        APP.with_borrow_mut(|a| a.msg = m);
                    }
                }
                if APP.with_borrow(|a| a.page == NET_PAGE) {
                    refresh_page(hwnd);
                }
                0
            }
            WM_NOTE => {
                let m = *Box::from_raw(lp as *mut String);
                APP.with_borrow_mut(|a| a.msg = Some(m));
                SetTimer(hwnd, MSG_TIMER, MSG_MS, None);
                refresh_page(hwnd);
                0
            }
            WM_REFRESH => {
                if let Some(m) = bt::take_note() {
                    APP.with_borrow_mut(|a| a.msg = Some(m));
                    SetTimer(hwnd, MSG_TIMER, MSG_MS, None);
                }
                refresh_page(hwnd);
                0
            }
            WM_TIMER if wp == MSG_TIMER => {
                KillTimer(hwnd, MSG_TIMER);
                let cleared = APP.with_borrow_mut(|a| a.prompt.is_none() && a.connecting.is_none() && a.msg.take().is_some());
                if cleared {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_TIMER if wp == 3 => {
                KillTimer(hwnd, 3);
                if let Some((ssid, ..)) = APP.with_borrow_mut(|a| a.connecting.take()) {
                    APP.with_borrow_mut(|a| a.msg = Some(tf!("«{}» не ответила за 30 с", "\"{}\" did not answer in 30 s", ja: "「{}」が 30 秒以内に応答しませんでした", pt: "\"{}\" não respondeu em 30 s", zh: "“{}”在 30 s 内未响应", es: "«{}» no respondió en 30 s", de: "„{}“ hat nicht innerhalb von 30 s geantwortet", fr: "« {} » n’a pas répondu en 30 s", tr: "\"{}\" 30 saniyede yanıt vermedi", tw: "「{}」在 30 秒內未回應", uk: "«{}» не відповіла за 30 с", ssid)));
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_TIMER if wp == 4 => {
                if APP.with_borrow(|a| a.pick.as_ref().is_none_or(|pk| pk.t0.elapsed().as_millis() > 220)) {
                    KillTimer(hwnd, 4);
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_MOUSEWHEEL if APP.with_borrow(|a| a.pick.is_some()) => {
                // the wheel scrolls an open list instead of the page
                let up = (wp >> 16) as i16 > 0;
                APP.with_borrow_mut(|a| {
                    if let Some(pk) = a.pick.as_mut() {
                        let max = pk.items.len().saturating_sub(PICK_MAX);
                        pk.top = if up { pk.top.saturating_sub(1) } else { (pk.top + 1).min(max) };
                    }
                });
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_MOUSEWHEEL => {
                let delta = (wp >> 16) as i16;
                let on_sidebar = is_list_layout() && {
                    let mut pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                    ScreenToClient(hwnd, &mut pt);
                    let dpi = APP.with_borrow(|a| a.dpi.max(1));
                    pt.x >= 0 && pt.x < SIDE * dpi / 96
                };
                if on_sidebar {
                    let rc = content_rect(hwnd);
                    let step = -((delta as i32) * NAV_H / 120);
                    APP.with_borrow_mut(|a| {
                        let max = nav_max_scroll(a.pages.len(), rc.bottom * 96 / a.dpi.max(1));
                        a.nav_scroll = (a.nav_scroll + step).clamp(0, max);
                        a.nav_hover = None;
                    });
                } else {
                    let by = home::FX.with_borrow_mut(|f| f.wheel(delta));
                    APP.with_borrow_mut(|a| a.hover = None);
                    clamp_scroll(hwnd, by);
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_CAPTURECHANGED => {
                if APP.with_borrow_mut(|a| a.sb_drag.take().is_some()) {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            winrust_common::touch::WM_GESTURENOTIFY => {
                winrust_common::touch::allow_vertical_pan(hwnd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            winrust_common::touch::WM_GESTURE if APP.with_borrow(|a| a.pick.is_some()) => {
                let step = (28 * APP.with_borrow(|a| a.dpi.max(96)) / 96).max(1);
                if let Some(steps) = winrust_common::touch::vertical_pan_steps(hwnd, lp, step) {
                    if steps != 0 {
                        APP.with_borrow_mut(|a| {
                            if let Some(pk) = a.pick.as_mut() {
                                let max = pk.items.len().saturating_sub(PICK_MAX);
                                pk.top = if steps < 0 {
                                    pk.top.saturating_sub(steps.unsigned_abs() as usize)
                                } else {
                                    (pk.top + steps as usize).min(max)
                                };
                            }
                        });
                        InvalidateRect(hwnd, null(), 0);
                    }
                    0
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            winrust_common::touch::WM_GESTURE => {
                let dpi = APP.with_borrow(|a| a.dpi.max(96) as u32);
                if let Some(dy) = winrust_common::touch::vertical_pan_logical(hwnd, lp, dpi) {
                    if dy != 0 {
                        APP.with_borrow_mut(|a| a.hover = None);
                        clamp_scroll(hwnd, dy);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    0
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            WM_TIMER if wp == 2 => {
                let (page, n) = APP.with_borrow_mut(|a| {
                    a.ticks += 1;
                    (a.page, a.ticks)
                });
                if page == NET_PAGE && n % 8 == 0 {
                    wifi::scan(); // about every 30 s; the result arrives as an event
                }
                if page == BT_PAGE {
                    bt::refresh(ping);
                }
                // not in the middle of a scroll: reading the rows would stall a frame
                if page != APPS_PAGE && !APP.with_borrow(|a| a.home) && !home::FX.with_borrow(|f| f.moving()) {
                    refresh_page(hwnd); // the pages whose values change by themselves
                }
                SetTimer(hwnd, 2, 4000, None);
                0
            }
            WM_TIMER => {
                // the countdown of an unconfirmed display change: at 0 it goes back by itself
                if APP.with_borrow_mut(|a| (a.pending > 0).then(|| a.pending -= 1).is_some_and(|_| a.pending == 0)) {
                    finish_confirm(hwnd, false);
                } else {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_MOUSEMOVE => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
                let tb = titlebar::height();
                titlebar::hover(hwnd, (y < tb).then_some((x, y)));
                on_mousemove(hwnd, content_lp(lp))
            }
            WM_MOUSELEAVE => {
                titlebar::hover(hwnd, None);
                let back = home::FX.with_borrow_mut(|f| std::mem::take(&mut f.back_hover));
                let cleared = APP.with_borrow_mut(|a| {
                    let h = a.hover.take().is_some();
                    let n = a.nav_hover.take().is_some();
                    let l = std::mem::take(&mut a.layout_hover);
                    let b = std::mem::take(&mut a.sb_hover);
                    h || n || l || b
                });
                if cleared || back {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_LBUTTONUP => {
                // the scrollbar thumb was let go (even over the title bar: the pointer may have left the rows)
                if APP.with_borrow_mut(|a| a.sb_drag.take().is_some()) {
                    ReleaseCapture(); // WM_CAPTURECHANGED then finds nothing left to clear
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
                if ((lp >> 16) as i16 as i32) < titlebar::height() {
                    return 0;
                }
                let lp = content_lp(lp);
                ReleaseCapture();
                release_tile(hwnd, lp);
                let dropped = APP.with_borrow_mut(|a| {
                    a.drag = None;
                    a.arr.take().map(|d| (d, a.layout.clone()))
                });
                if let Some((d, mons)) = dropped {
                    let m = mons[d.idx];
                    if d.moved {
                        // flush against the nearest edge of another display; Windows refuses gaps and overlaps
                        let others: Vec<_> = mons.iter().enumerate().filter(|(j, _)| *j != d.idx).map(|(_, m)| *m).collect();
                        let (x, y) = display::snap(d.cur.0, d.cur.1, m.w, m.h, &others);
                        if (x, y) != (m.x, m.y) && !display::move_monitor(d.idx, x, y) {
                            APP.with_borrow_mut(|a| a.msg = Some(t!("Windows не приняла такое расположение", "Windows did not accept that arrangement", ja: "Windows がその配置を受け付けませんでした", pt: "O Windows não aceitou essa disposição", zh: "Windows 未接受该排列", es: "Windows no aceptó esa disposición", de: "Windows hat diese Anordnung nicht akzeptiert", fr: "Windows n’a pas accepté cette disposition", tr: "Windows bu ekran düzenini kabul etmedi", tw: "Windows 未接受該排列方式", uk: "Windows не прийняла таке розташування").into()));
                        }
                    } else {
                        display::select_monitor(d.idx); // a click picks the display the rows below act on
                    }
                    refresh_page(hwnd);
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
                if y < titlebar::height() {
                    titlebar::click(hwnd, x, y);
                    0
                } else {
                    on_lbuttondown(hwnd, content_lp(lp))
                }
            }
            WM_RBUTTONUP => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
                if y < titlebar::height() {
                    titlebar::menu(hwnd, x, y);
                } else {
                    wifi_menu(hwnd, x, y - titlebar::height());
                }
                0
            }
            WM_KEYDOWN => on_keydown(hwnd, wp),
            WM_DESTROY => {
                // closed during the countdown: nobody confirmed the new display settings
                if APP.with_borrow(|a| a.pending > 0) {
                    display::revert();
                }
                home::clear_cache();
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// The page index a CLI argument selects, or None for the home grid (no arg, blank, or bare `ms-settings:` in any case).
fn start_page(arg: Option<&str>) -> Option<usize> {
    let a = arg?.trim();
    (!a.is_empty() && !a.eq_ignore_ascii_case("ms-settings:")).then(|| page_for(a))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--sec") {
        std::process::exit(security::run_cli(&args[2..])); // elevated helper for system security writes
    }
    if args.get(1).map(String::as_str) == Some("--restart-component") {
        let target = args.get(2).map(String::as_str).unwrap_or("all");
        if target != "all" && winrust_common::install::component_exe_paths(target).is_empty() {
            std::process::exit(2);
        }
        let r = if target == "all" {
            winrust_common::install::restart_all_stale_components(|_| false, |_| 0).map(|_| ())
        } else {
            winrust_common::install::restart_stale_component(target, |_| false, |_| 0)
        };
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    if args.get(1).map(String::as_str) == Some("--nightlight") {
        return ext::night_helper(); // the colour filter's background process, see ext.rs
    }
    // the bar's quick settings tile switches the same filter as the Display page
    if let [_, cmd, k] = &args[..] {
        if cmd == "--nightset" {
            return ext::set_night(k.parse().unwrap_or(0));
        }
    }
    let arg1 = args.get(1).map(String::as_str);
    let start = start_page(arg1);
    let class = wide("WinRustSettings");
    // Only a plain launch (the taskbar gear or Win+I) reuses a window. A page or update URI still runs its own action.
    let _home_instance = if start.is_none() {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        let name = wide(r"Local\WinRust.Settings.Home");
        unsafe {
            let h = windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, name.as_ptr());
            let starting = !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
            let guard = (!h.is_null()).then(|| OwnedHandle::from_raw_handle(h));
            let old = FindWindowW(class.as_ptr(), null());
            if !old.is_null() {
                if IsIconic(old) != 0 { ShowWindowAsync(old, SW_RESTORE); }
                SetForegroundWindow(GetLastActivePopup(old));
                return;
            }
            if starting { return; } // two quick clicks before the first window exists
            guard
        }
    } else { None };
    audio::init();
    unsafe {
        let (mut token, mut input): (usize, windows_sys::Win32::Graphics::GdiPlus::GdiplusStartupInput) = (0, std::mem::zeroed());
        input.GdiplusVersion = 1;
        windows_sys::Win32::Graphics::GdiPlus::GdiplusStartup(&mut token, &input, null_mut()); // for the smooth rounded shapes
        SetProcessDPIAware();
        let dpi = GetDpiForSystem() as i32;
        let apply_ver = arg1.and_then(winrust_common::install::parse_apply_uri);
        let (pg, lay) = (pages(), display::layout()); // read before the borrow: COM calls inside can run the window procedure
        APP.with_borrow_mut(|a| (a.pages, a.page, a.dpi, a.layout) = (pg, start.unwrap_or(0), dpi, lay));
        refresh_fonts();
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(proc), cbClsExtra: 0, cbWndExtra: 0, hInstance: inst, hIcon: LoadIconW(inst, 1 as _), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: null_mut(), lpszMenuName: null(), lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let p = winrust_common::place::centered(940 * dpi / 96, 620 * dpi / 96);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tr: "Ayarlar", tw: "設定", uk: "Параметри")).as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN, p.x, p.y, p.w, p.h, null_mut(), null_mut(), inst, null());
        frame(hwnd);
        winrust_common::icons::apply(hwnd, 1);
        MAIN.store(hwnd as isize, std::sync::atomic::Ordering::Relaxed);
        wifi::watch(hwnd);
        if let Some(ver) = apply_ver {
            let already = winrust_common::install::installed_version()
                .and_then(|cur| winrust_common::install::parse_ver(&cur))
                .zip(winrust_common::install::parse_ver(&ver))
                .is_some_and(|(cur, tgt)| cur >= tgt);
            if !already {
                run_winrust_apply(ver);
            }
        }
        LIST_LAYOUT.set(sys::dword(HKEY_CURRENT_USER, SETTINGS_KEY, LIST_LAYOUT_VAL).unwrap_or(0) != 0);
        if let Some(page) = start {
            goto(hwnd, page); // reads the page fresh and starts what it needs (a Wi-Fi scan, the Bluetooth lists)
        } else if is_list_layout() {
            goto(hwnd, 0);
        } else {
            APP.with_borrow_mut(|a| a.home = true);
        }
        SetTimer(hwnd, 2, 4000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, date: &str) -> ext::App {
        ext::App {
            name: name.into(), search_name: name.to_lowercase(), date: date.into(),
            uninstall: format!("remove {name}"), version: String::new(), kb: 0, icon: None,
        }
    }

    #[test]
    fn app_search_keeps_actions_with_their_names_and_resets_confirmation() {
        let apps = [program("Alpha Éditeur", "20240101"), program("Beta", ""), program("Éditeur Pro", "20250101")];
        let mut a = App { scroll: 120, armed: Some("Beta".into()), hover: Some(2), ..App::default() };
        filter_apps(&mut a, "  ÉDIT  ");
        assert_eq!((a.scroll, a.armed, a.hover), (0, None, None));
        for (by_date, first) in [(false, "Alpha Éditeur"), (true, "Éditeur Pro")] {
            let rows = apps_rows(&apps, &a.app_query, by_date);
            assert_eq!(rows.len(), 4);
            assert!(matches!(&rows[0], Row::Header(s) if s.contains("2 / 3")));
            assert!(matches!(&rows[2], Row::Item(name, _, Cmd::Uninstall(cmd, _)) if name == first && cmd == &format!("remove {first}")));
        }
    }

    #[test]
    fn search_includes_late_entries_and_no_match_is_inert() {
        let apps: Vec<_> = (0..501).map(|i| program(&format!("Tool {i:03}"), "")).collect();
        assert_eq!(apps_rows(&apps, "", false).len(), 503);
        assert!(matches!(&apps_rows(&apps, "500", false)[2], Row::Item(name, _, _) if name == "Tool 500"));
        assert!(matches!(&apps_rows(&apps, "missing", false)[..], [Row::Header(_), Row::Item(_, _, Cmd::AppsSort), Row::Info(_, _)]));
    }

    #[test]
    fn search_stays_in_the_title_area_at_different_scales() {
        for dpi in [96, 120, 144, 192] {
            for width in [560, 720, 940, 1600] {
                let cw = width * dpi / 96;
                let (r, e) = search_rect(cw, dpi);
                assert!(r.left > col(cw, dpi).0 && r.right <= cw && r.bottom < (ROWS_TOP - 8) * dpi / 96);
                assert!(r.left < e.left && e.left < e.right && e.right < r.right && r.top < e.top && e.bottom < r.bottom);
            }
        }
    }

    #[test]
    fn toggle_state_follows_value_and_default() {
        assert!(is_on(Some(0), 0, 1)); // dark theme: value 0 is "on"
        assert!(!is_on(Some(1), 0, 1));
        assert!(!is_on(None, 0, 1)); // no value: light theme
        assert!(!is_on(None, 1, 0)); // accent on title bars is off by default
    }

    #[test]
    fn rows_are_hit_by_position() {
        assert_eq!(row_at(10, 76, 52, 3), None); // above the first row
        assert_eq!(row_at(76, 76, 52, 3), Some(0));
        assert_eq!(row_at(76 + 52 * 2 + 51, 76, 52, 3), Some(2));
        assert_eq!(row_at(76 + 52 * 3, 76, 52, 3), None); // below the last row
    }

    #[test]
    fn short_pages_do_not_scroll_and_long_ones_stop_at_the_end() {
        assert_eq!(max_scroll(3, 620), 0);
        assert_eq!(max_scroll(20, 620), ROWS_TOP + ROW_H * 20 + 24 - 620);
    }

    #[test]
    fn every_page_has_its_keys() {
        assert_eq!(pages().len(), PAGE_KEYS.len());
        assert_eq!(page_for("ms-settings:network-status"), 3);
    }

    #[test]
    fn the_arrangement_picture_maps_both_ways_and_keeps_displays_inside() {
        let mons = [display::Mon { x: 0, y: 0, w: 1920, h: 1080, primary: true }, display::Mon { x: 1920, y: 0, w: 1280, h: 1024, primary: false }];
        let bx = RECT { left: 100, top: 20, right: 500, bottom: 180 };
        let m = arr_map(&mons, bx);
        let (x0, y0) = m.dev(0, 0);
        let (x1, y1) = m.dev(3200, 1080);
        assert!(x0 >= bx.left && y0 >= bx.top && x1 <= bx.right && y1 <= bx.bottom);
        let (bx2, by2) = m.dev(1920, 500);
        assert!((m.desk(bx2, by2).0 - 1920).abs() <= 8 && (m.desk(bx2, by2).1 - 500).abs() <= 8); // round trip within a few pixels
    }

    #[test]
    fn slider_maps_position_to_whole_percent() {
        assert_eq!(slider_value(100, 100, 300), 0.0);
        assert_eq!(slider_value(200, 100, 300), 0.5);
        assert_eq!(slider_value(900, 100, 300), 1.0); // dragged past the end
        assert_eq!(slider_value(-5, 100, 300), 0.0);
    }

    #[test]
    fn names_and_pages() {
        assert_eq!(os_name("Windows 10 Pro", 26100), "Windows 11 Pro");
        assert_eq!(os_name("Windows 10 Pro", 19045), "Windows 10 Pro");
        assert_eq!(gb(16 << 30), "16.0 GB");
        assert_eq!((page_for("ms-settings:about"), page_for("more"), page_for("ms-settings:display"), page_for("")), (13, 0, 0, 0));
        assert_eq!(page_for("ms-settings:winrust"), WINRUST_UPDATE_PAGE);
        assert_eq!(page_for("winrust-update://apply/v0.8.8"), WINRUST_UPDATE_PAGE);
        assert_eq!(page_for("ms-settings:windowsupdate"), WU_PAGE);
        assert_eq!(page_for("ms-settings:windowsdefender"), SECURITY_PAGE);
        assert_eq!(page_for("ms-settings:shortcuts"), SHORTCUTS_PAGE);
        assert_eq!(page_for("ms-settings:defaultapps"), DEFAULT_APPS_PAGE);
        assert_eq!((page_for("ms-settings:sound"), page_for("ms-settings:personalization-colors")), (1, 8));
        assert_eq!((page_for("bluetooth"), page_for("apps"), page_for("update"), page_for("network")), (BT_PAGE, APPS_PAGE, WU_PAGE, NET_PAGE));
        assert_eq!((page_for("ms-settings:powersleep"), page_for("ms-settings:storagesense")), (2, 2));
        assert_eq!((start_page(None), start_page(Some("")), start_page(Some("  ")), start_page(Some("ms-settings:")), start_page(Some(" MS-Settings: "))), (None, None, None, None, None));
        assert_eq!((start_page(Some("ms-settings:display")), start_page(Some("sound"))), (Some(0), Some(1)));
    }

    #[test]
    fn list_layout_geometry_stays_inside_sidebar_and_shifts_content_column() {
        for dpi in [96, 120, 144, 192] {
            let cw = 940 * dpi / 96;
            let side = SIDE * dpi / 96;
            LIST_LAYOUT.set(false);
            let (gl, gr) = col(cw, dpi);
            LIST_LAYOUT.set(true);
            let (ll, lr) = col(cw, dpi);
            let (nl, nr) = col(side + 80 * dpi / 96, dpi);
            LIST_LAYOUT.set(false);
            assert!(gl < ll && ll >= side && lr <= cw && gr <= cw);
            assert!(nl >= side && nr <= side + 80 * dpi / 96);

            let t_list = layout_toggle_rect(cw, dpi, true, 0);
            assert!(t_list.left >= 0 && t_list.right <= side && t_list.bottom < NAV_TOP * dpi / 96);
            let t_grid = layout_toggle_rect(cw, dpi, false, 0);
            let t_grid_scrolled = layout_toggle_rect(cw, dpi, false, 40 * dpi / 96);
            assert!(t_grid.left > 0 && t_grid.right <= cw && t_grid.top >= 0);
            assert_eq!(t_grid_scrolled.top, t_grid.top - 40 * dpi / 96);

            assert_eq!(nav_row_at(0, dpi, 0, 14), None);
            assert_eq!(nav_row_at(NAV_TOP * dpi / 96, dpi, 0, 14), Some(0));
            assert_eq!(nav_row_at(NAV_TOP * dpi / 96, dpi, NAV_H, 14), Some(1));
            assert_eq!(nav_row_at((NAV_TOP + NAV_H * 13) * dpi / 96, dpi, 0, 14), Some(13));
            assert_eq!(nav_row_at((NAV_TOP + NAV_H * 14) * dpi / 96, dpi, 0, 14), None);
            assert!(nav_max_scroll(14, 400) > 0 && nav_max_scroll(14, 700) == 0);
        }
    }
}
