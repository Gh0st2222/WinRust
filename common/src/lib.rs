//! Code shared by the WinRust programs: the language switch (`t!`, `tf!`, `lang!`, `en!`), the NTFS MFT reader, Win+D.
//! Use it with `#[macro_use] extern crate winrust_common;` at the crate root.
//!
//! The language of %ProgramData%\WinRust\lang.txt ("en", "ru", "ja", "pt", "zh", ..., "uk", written by the language list in the
//! installer and in rust-settings); until one is picked, the Windows display language (English if untranslated).
//! Every program follows a switch live: the file is read again at most once a second, and the switch broadcasts the
//! "style changed" message (`style::msg()`, which makes windows repaint and re-read it at once).
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
};

#[cfg(feature = "audio")]
pub mod audio;
pub mod apps;
pub mod assoc;
pub mod bar_displays;
pub mod desktop;
#[cfg(feature = "dwrite")]
pub mod dwrite;
#[cfg(feature = "glass")]
pub mod glass;
pub mod eco;
pub mod fg;
pub mod files;
pub mod icons;
pub mod install;
pub mod journal;
pub mod launch;
pub mod live_wallpaper;
pub mod mem;
pub mod mft;
pub mod mft_runs;
pub mod mods;
pub mod motion;
pub mod place;
pub mod policy;
pub mod power;
pub mod proc;
#[cfg(feature = "radios")]
pub mod radios;
pub mod reg;
pub mod content;
pub mod extract;
pub mod search;
pub mod settings;
pub mod shortcuts;
pub mod startup;
pub mod store;
pub mod style;
pub mod tables;
pub mod titlebar;
pub mod touch;
pub mod tweaks;
pub mod usage;
pub mod utf16;
pub mod svc;
pub mod wallpaper;
pub mod window_list;

/// Console programs print the UI language, and Rust writes UTF-8: a console decodes those bytes with its output code page,
/// which is 936 on a Chinese Windows, so every non-ASCII line would come out as noise. Switch this window's output code
/// page to UTF-8. A pipe or a file is left alone: another program reads those bytes as UTF-8 anyway (rtaskmgr reads rs-du).
pub fn utf8_console() {
    use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, SetConsoleOutputCP, STD_OUTPUT_HANDLE};
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if !h.is_null() && h != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE && GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleOutputCP(65001);
        }
    }
}

/// wlanapi.dll exists. Windows Server without the Wireless LAN Service feature has none; topbar and rust-settings load it
/// only on first use (/DELAYLOAD in their build.rs) so they start there anyway (#390). Ask this before any Wlan* call:
/// a delay-loaded call into a missing DLL ends the process.
pub fn wlan_api() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
        let name: Vec<u16> = "wlanapi.dll".encode_utf16().chain([0]).collect();
        !unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_null() // stays loaded for the delay-load stubs
    })
}

/// The installed rust-explorer.
pub fn file_manager() -> Option<PathBuf> {
    Some(PathBuf::from(launch::program_files_dir()).join(r"rust-explorer\rust-explorer.exe")).filter(|p| p.is_file())
}

/// Redirect Windows Explorer entry points only while the replacement is enabled.
pub fn replacement_file_manager() -> Option<PathBuf> {
    (reg::get_dword(r"HKCU\Software\rs-shell", "ReplaceExplorer") == Some(1)).then(file_manager).flatten()
}

/// "Show in folder": opens `path`'s folder with the file selected in the installed rust-explorer, else in Windows Explorer.
pub fn reveal(path: &str) {
    use std::{os::windows::process::CommandExt, process::Command};
    let _ = match file_manager() {
        Some(rx) => Command::new(rx).raw_arg(format!("/select,\"{path}\"")).spawn(),
        None => Command::new(launch::system_program("explorer.exe")).raw_arg(format!("/select,\"{path}\"")).spawn(),
    };
}

pub const THIS_PC: &str = "shell:MyComputerFolder";

pub fn is_this_pc_address(address: &str) -> bool {
    [THIS_PC, "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"]
        .iter().any(|known| address.eq_ignore_ascii_case(known))
}

/// Open the supported This PC address in the active replacement; leave other addresses alone.
pub fn open_this_pc(address: &str) -> bool {
    is_this_pc_address(address) && replacement_file_manager().is_some_and(|exe| launch::executable_args(&exe, &[THIS_PC]))
}

/// The UI languages. The Windows display language by default (English if untranslated); the choice lives in %ProgramData%\WinRust\lang.txt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Ru,
    Ja,
    Pt,
    Zh,
    /// Czech: texts without `cs:` show the English one (#259).
    Cs,
    Es,
    De,
    Fr,
    Tr,
    ZhTw,
    Ko,
    Uk,
}

impl Lang {
    /// The name of the language in itself (for the switch button).
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Ru => "Русский",
            Lang::Ja => "日本語",
            Lang::Pt => "Português",
            Lang::Zh => "简体中文",
            Lang::Cs => "Čeština",
            Lang::ZhTw => "繁體中文",
            Lang::Tr => "Türkçe",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::Es => "Español",
            Lang::Ko => "한국어",
            Lang::Uk => "Українська",
        }
    }
    /// The language after this one: the switch button goes round them.
    pub fn next(self) -> Lang {
        match self {
            Lang::En => Lang::Ru,
            Lang::Ru => Lang::Ja,
            Lang::Ja => Lang::Pt,
            Lang::Pt => Lang::Zh,
            Lang::Zh => Lang::Cs,
            Lang::Cs => Lang::Es,
            Lang::Es => Lang::De,
            Lang::De => Lang::Fr,
            Lang::Fr => Lang::Tr,
            Lang::Tr => Lang::ZhTw,
            Lang::ZhTw => Lang::Ko,
            Lang::Ko => Lang::Uk,
            Lang::Uk => Lang::En,
        }
    }
    fn code(self) -> &'static str {
        ["en", "ru", "ja", "pt", "zh", "cs", "es", "de", "fr", "tr", "zh-TW", "ko", "uk"][self as usize]
    }
    /// The language of a code or a lang.txt line (`en`, `ru`, `ja`, `pt`, `zh`, `uk`; `zh-CN` and `zh_CN` work too).
    pub fn parse(s: &str) -> Lang {
        let s = s.strip_prefix('\u{feff}').unwrap_or(s).trim().to_ascii_lowercase().replace('_', "-");
        if ["zh-tw", "zh-hk", "zh-mo", "zh-hant"].iter().any(|p| s.starts_with(p)) {
            return Lang::ZhTw;
        }
        match s.get(..2) {
            Some("ru") => Lang::Ru,
            Some("ja") => Lang::Ja,
            Some("pt") => Lang::Pt,
            Some("zh") => Lang::Zh,
            Some("cs") => Lang::Cs,
            Some("tr") => Lang::Tr,
            Some("fr") => Lang::Fr,
            Some("de") => Lang::De,
            Some("es") => Lang::Es,
            Some("ko") => Lang::Ko,
            Some("uk") => Lang::Uk,
            _ => Lang::En,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(u8::MAX); // MAX = not read yet, else a `Lang`
static LANG_AT: AtomicU64 = AtomicU64::new(0); // when lang.txt was last read, ms since 1970

pub(crate) fn file() -> Option<PathBuf> {
    // Debug builds and tests can isolate the file under WINRUST_TEST_ROOT; release builds always use Windows' ProgramData.
    if cfg!(debug_assertions) {
        if let Some(root) = std::env::var_os("WINRUST_TEST_ROOT") {
            return Some(PathBuf::from(root).join("WinRust").join("lang.txt"));
        }
    }
    Some(PathBuf::from(launch::program_data_dir()).join("WinRust").join("lang.txt"))
}

/// The current language at run time. In code that has unit tests use `lang!()` instead: it is always Russian under `cargo test`.
pub fn lang() -> Lang {
    if now_ms().saturating_sub(LANG_AT.load(Relaxed)) > 1000 {
        reload_lang(); // another WinRust program may have switched it
    }
    match LANG.load(Relaxed) {
        0 => Lang::En,
        1 => Lang::Ru,
        2 => Lang::Ja,
        3 => Lang::Pt,
        4 => Lang::Zh,
        5 => Lang::Cs,
        6 => Lang::Es,
        7 => Lang::De,
        8 => Lang::Fr,
        9 => Lang::Tr,
        10 => Lang::ZhTw,
        11 => Lang::Ko,
        12 => Lang::Uk,
        _ => {
            let l = file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(system_lang, |s| Lang::parse(&s));
            LANG.store(l as u8, Relaxed);
            LANG_AT.store(now_ms(), Relaxed);
            l
        }
    }
}

/// Until a language is picked (no lang.txt yet, e.g. the installer's first start): the Windows display language,
/// English when we have no translation for it (#172).
fn system_lang() -> Lang {
    lang_of_langid(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
}

/// The language of a Windows LANGID, by its primary language (the low 10 bits).
fn lang_of_langid(id: u16) -> Lang {
    match id & 0x3FF {
        0x19 => Lang::Ru,
        0x11 => Lang::Ja,
        0x16 => Lang::Pt,
        0x04 if matches!(id >> 10, 1 | 3 | 5) => Lang::ZhTw, // Taiwan, Hong Kong, Macau
        0x04 => Lang::Zh,
        0x05 => Lang::Cs,
        0x1F => Lang::Tr,
        0x0C => Lang::Fr,
        0x07 => Lang::De,
        0x0A => Lang::Es,
        0x12 => Lang::Ko,
        0x22 => Lang::Uk,
        _ => Lang::En,
    }
}

#[test]
fn language_file_accepts_utf8_bom_without_losing_chinese() {
    assert_eq!(Lang::parse(std::str::from_utf8(b"\xef\xbb\xbfzh").unwrap()), Lang::Zh);
    assert_eq!(Lang::parse(std::str::from_utf8(b"\xef\xbb\xbfzh-TW\r\n").unwrap()), Lang::ZhTw);
    assert_eq!(Lang::parse(" zh_CN\r\n"), Lang::Zh);
    assert_eq!(Lang::parse("zh-Hant"), Lang::ZhTw);
}

#[test]
fn langid_maps_to_ui_language() {
    assert_eq!(lang_of_langid(0x0419), Lang::Ru); // ru-RU
    assert_eq!(lang_of_langid(0x0411), Lang::Ja);
    assert_eq!(lang_of_langid(0x0416), Lang::Pt); // pt-BR
    assert_eq!(lang_of_langid(0x0816), Lang::Pt); // pt-PT
    assert_eq!(lang_of_langid(0x0804), Lang::Zh); // zh-CN
    assert_eq!(lang_of_langid(0x0409), Lang::En);
    assert_eq!(lang_of_langid(0x0405), Lang::Cs); // cs-CZ
    assert_eq!(lang_of_langid(0x0C0A), Lang::Es); // es-ES
    assert_eq!(lang_of_langid(0x0407), Lang::De); // de-DE
    assert_eq!(lang_of_langid(0x040C), Lang::Fr); // fr-FR
    assert_eq!(lang_of_langid(0x041F), Lang::Tr); // tr-TR
    assert_eq!(lang_of_langid(0x0404), Lang::ZhTw); // zh-TW
    assert_eq!(lang_of_langid(0x0C04), Lang::ZhTw); // zh-HK
    assert_eq!(lang_of_langid(0x0412), Lang::Ko); // ko-KR
    assert_eq!(lang_of_langid(0x0422), Lang::Uk); // uk-UA
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The Windows build number (19045 = Windows 10 22H2, 22000 and up = Windows 11), read once. 0 if the registry will not say.
pub fn windows_build() -> u32 {
    static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *BUILD.get_or_init(|| reg::get_text(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}

/// Windows 11 or later: the taskbar moved its buttons to the middle there.
pub fn win11() -> bool {
    windows_build() >= 22000
}

#[test]
fn the_build_number_is_read() {
    // any Windows these programs run on is 10 or later; 0 would mean the registry read broke
    assert!(windows_build() >= 10240, "{}", windows_build());
    assert_eq!(win11(), windows_build() >= 22000);
}

/// Forgets the cached language: the next `lang()` reads lang.txt (on the broadcast, see `style::reload`).
pub fn reload_lang() {
    LANG.store(u8::MAX, Relaxed);
}

/// Switches this process, writes the choice and tells every WinRust window to repaint in it.
/// False: the file could not be written (an unelevated installer, a user without rights on %ProgramData%), so the
/// other programs keep their language; the caller can say so instead of promising a restart that changes nothing.
pub fn set_lang(l: Lang) -> bool {
    LANG.store(l as u8, Relaxed);
    LANG_AT.store(now_ms(), Relaxed);
    let ok = match file() {
        Some(f) => {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            std::fs::write(&f, l.code()).is_ok()
        }
        None => false,
    };
    if ok {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(windows_sys::Win32::UI::WindowsAndMessaging::HWND_BROADCAST, style::msg(), 0, 0) };
    }
    ok
}

/// `lang!()`: the current `Lang`. `cfg!(test)` is checked in the calling crate, so its unit tests keep their Russian expectations.
#[macro_export]
macro_rules! lang {
    () => {
        if cfg!(test) { $crate::Lang::Ru } else { $crate::lang() }
    };
}

/// `en!()`: true for English only.
#[macro_export]
macro_rules! en {
    () => {
        $crate::lang!() == $crate::Lang::En
    };
}

/// `dot!()`: true where the decimal separator is a dot (English, Japanese, Chinese); Russian and Portuguese use a comma.
#[macro_export]
macro_rules! dot {
    () => {
        matches!($crate::lang!(), $crate::Lang::En | $crate::Lang::Ja | $crate::Lang::Zh | $crate::Lang::ZhTw | $crate::Lang::Ko)
    };
}

/// `t!("русский", "english", ja: "日本語", pt: "português", ..)`: a text in the current language. The named arms are
/// optional, in any order; a language without its arm shows the English text.
#[macro_export]
macro_rules! t {
    ($ru:expr, $en:expr $(, $k:ident : $v:expr)* $(,)?) => {{
        let l = $crate::lang!();
        #[allow(clippy::never_loop)]
        'text: loop {
            $( if l == $crate::__lang!($k) { break 'text $v; } )*
            break 'text if l == $crate::Lang::Ru { $ru } else { $en };
        }
    }};
}

/// `tf!("русский {}", "english {}", ja: "日本語 {}", .., args...)`: format! in the current language (all templates are
/// checked at compile time). A language without its arm uses the English one.
#[macro_export]
macro_rules! tf {
    // collect the named arms one by one (a repetition cannot be followed by the format arguments)
    (@arms $ru:literal $en:literal [$($acc:tt)*] , $k:ident : $v:literal $($rest:tt)*) => {
        $crate::tf!(@arms $ru $en [$($acc)* ($k $v)] $($rest)*)
    };
    (@arms $ru:literal $en:literal $arms:tt $($args:tt)*) => {
        $crate::tf!(@pick $ru $en $arms [$($args)*])
    };
    // the arguments travel as one tree, so that each arm can repeat them
    (@pick $ru:literal $en:literal [$(($k:ident $v:literal))*] $args:tt) => {{
        let l = $crate::lang!();
        #[allow(clippy::never_loop)]
        'text: loop {
            $( if l == $crate::__lang!($k) { break 'text $crate::tf!(@fmt $v $args); } )*
            break 'text if l == $crate::Lang::Ru { $crate::tf!(@fmt $ru $args) } else { $crate::tf!(@fmt $en $args) };
        }
    }};
    (@fmt $f:literal [$(, $a:expr)* $(,)?]) => {
        format!($f $(, $a)*)
    };
    ($ru:literal, $en:literal $($rest:tt)*) => {
        $crate::tf!(@arms $ru $en [] $($rest)*)
    };
}

/// The language a `t!`/`tf!` arm is named after.
#[doc(hidden)]
#[macro_export]
macro_rules! __lang {
    (ja) => { $crate::Lang::Ja };
    (pt) => { $crate::Lang::Pt };
    (zh) => { $crate::Lang::Zh };
    (cs) => { $crate::Lang::Cs };
    (tw) => { $crate::Lang::ZhTw };
    (ko) => { $crate::Lang::Ko };
    (tr) => { $crate::Lang::Tr };
    (fr) => { $crate::Lang::Fr };
    (de) => { $crate::Lang::De };
    (es) => { $crate::Lang::Es };
    (uk) => { $crate::Lang::Uk };
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_run_in_russian() {
        assert_eq!(t!("да", "yes"), "да");
        assert_eq!(tf!("{} шт", "{} pcs", 3), "3 шт");
        assert_eq!(t!("да", "yes", ja: "はい", pt: "sim", zh: "是", uk: "так"), "да");
        assert_eq!(tf!("{} шт", "{} pcs", ja: "{} 個", pt: "{} un.", zh: "{} 个", uk: "{} шт", 3), "3 шт");
    }

    #[test]
    fn lang_codes() {
        use super::Lang;
        assert_eq!(Lang::parse(" pt-BR "), Lang::Pt);
        assert_eq!(Lang::parse("ZH-cn"), Lang::Zh);
        assert_eq!(Lang::parse("zh_Hans"), Lang::Zh);
        assert_eq!(Lang::Zh.next(), Lang::Cs);
        assert_eq!(Lang::Cs.next(), Lang::Es);
        assert_eq!(Lang::Es.next(), Lang::De);
        assert_eq!(Lang::De.next(), Lang::Fr);
        assert_eq!(Lang::Fr.next(), Lang::Tr);
        assert_eq!(Lang::Tr.next(), Lang::ZhTw);
        assert_eq!(Lang::ZhTw.next(), Lang::Ko);
        assert_eq!(Lang::Ko.next(), Lang::Uk);
        assert_eq!(Lang::Uk.next(), Lang::En);
        assert_eq!(Lang::parse("uk-UA"), Lang::Uk);
        assert_eq!(Lang::parse("uk"), Lang::Uk);
        assert_eq!(Lang::parse("ko-KR"), Lang::Ko);
        assert_eq!(Lang::parse("zh-TW"), Lang::ZhTw);
        assert_eq!(Lang::parse("tr"), Lang::Tr);
        assert_eq!(Lang::parse("fr"), Lang::Fr);
        assert_eq!(Lang::parse("de"), Lang::De);
        assert_eq!(Lang::parse("es"), Lang::Es);
        assert_eq!(Lang::parse("cs-CZ"), Lang::Cs);
        assert_eq!(Lang::parse("JA"), Lang::Ja);
        assert_eq!(Lang::parse("ru"), Lang::Ru);
        assert_eq!(Lang::parse("x"), Lang::En);
        assert_eq!(Lang::Pt.next(), Lang::Zh);
    }

    fn known_folder_program_files() -> String {
        use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath}};
        let mut p: *mut u16 = std::ptr::null_mut();
        assert_eq!(unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut p) }, 0);
        assert!(!p.is_null());
        let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
        let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
        unsafe { CoTaskMemFree(p as *mut _) };
        s
    }

    fn known_folder_program_data() -> String {
        use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath}};
        let mut p: *mut u16 = std::ptr::null_mut();
        assert_eq!(unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramData, 0, std::ptr::null_mut(), &mut p) }, 0);
        assert!(!p.is_null());
        let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
        let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
        unsafe { CoTaskMemFree(p as *mut _) };
        s
    }

    #[test]
    fn system_folders_ignore_bogus_environment() {
        let root = std::env::temp_dir().join(format!("winrust-system-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bogus_pf = root.join("ProgramFiles");
        let bogus_pd = root.join("ProgramData");
        let make = |path: &std::path::Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        for rel in [
            r"rust-explorer\rust-explorer.exe",
            r"rust-settings\rust-settings.exe",
            r"rust-shortcuts\rust-shortcuts.exe",
            r"WinRust\WinRust.exe",
            r"WinRust\version.txt",
            r"rs-search\rs.exe",
            r"topbar\topbar.exe",
            r"winrust-files\rs-files.exe",
            r"rtaskmgr\rtaskmgr-win32.exe",
            r"photoview\photoview.exe",
            r"winrust-disk\wiztree.exe",
            r"PowerShell\7\pwsh.exe",
            r"bogus-only\probe.exe",
        ] {
            make(&bogus_pf.join(rel), "decoy");
        }
        make(&bogus_pf.join(r"wiztree\wiztree.exe"), "WinRust Disk decoy");
        for rel in [
            r"WinRust\lang.txt",
            r"WinRust\profile.txt",
            r"WinRust\autopurge.txt",
            r"WinRust\style.txt",
            r"WinRust\shortcuts.txt",
            r"Microsoft\Windows\Start Menu\Programs\Startup\Probe.lnk",
        ] {
            make(&bogus_pd.join(rel), "game");
        }
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "tests::system_folders_ignore_bogus_environment_child"])
            .env("WINRUST_TEST_BOGUS_PF", &bogus_pf)
            .env("WINRUST_TEST_BOGUS_PD", &bogus_pd)
            .status()
            .unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(status.success(), "child test failed");
    }

    #[test]
    #[ignore = "run by system_folders_ignore_bogus_environment with bogus environment variables"]
    fn system_folders_ignore_bogus_environment_child() {
        use std::path::PathBuf;
        let real_pf = known_folder_program_files();
        let real_pd = known_folder_program_data();
        let real_pf_path = PathBuf::from(&real_pf);
        let real_pd_path = PathBuf::from(&real_pd);
        let bogus_pf = PathBuf::from(std::env::var_os("WINRUST_TEST_BOGUS_PF").expect("bogus ProgramFiles"));
        let bogus_pd = PathBuf::from(std::env::var_os("WINRUST_TEST_BOGUS_PD").expect("bogus ProgramData"));
        // Windows ignores ProgramFiles changes passed through CreateProcess, so set the variables in this process.
        unsafe {
            std::env::set_var("ProgramFiles", &bogus_pf);
            std::env::set_var("ProgramData", &bogus_pd);
            std::env::remove_var("WINRUST_TEST_BOGUS_PF");
            std::env::remove_var("WINRUST_TEST_BOGUS_PD");
            std::env::remove_var("WINRUST_TEST_ROOT");
            std::env::remove_var("WINRUST_SHORTCUTS");
            std::env::remove_var("APPDATA");
        }
        assert_eq!(std::env::var_os("ProgramFiles").as_deref(), Some(bogus_pf.as_os_str()));
        assert_eq!(std::env::var_os("ProgramData").as_deref(), Some(bogus_pd.as_os_str()));
        assert_ne!(real_pf_path, bogus_pf);
        assert_ne!(real_pd_path, bogus_pd);
        assert_eq!(super::launch::program_files_dir(), real_pf);
        assert_eq!(super::launch::program_data_dir(), real_pd);
        assert_eq!(super::launch::system_program("pwsh"), format!(r"{real_pf}\PowerShell\7\pwsh.exe"));
        assert_eq!(super::install::home(), real_pf_path.join("WinRust"));
        assert_eq!(super::install::self_exe(), real_pf_path.join(r"WinRust\WinRust.exe"));
        assert_eq!(super::install::version_file(), real_pf_path.join(r"WinRust\version.txt"));
        assert_eq!(super::style::data_dir(), Some(real_pd_path.join("WinRust")));
        assert_eq!(super::style::data_file("style.txt"), Some(real_pd_path.join(r"WinRust\style.txt")));
        assert_eq!(super::mem::auto_file(), Some(real_pd_path.join(r"WinRust\autopurge.txt")));
        assert_eq!(super::file(), Some(real_pd_path.join(r"WinRust\lang.txt")));
        assert_eq!(super::file_manager(), Some(real_pf_path.join(r"rust-explorer\rust-explorer.exe")).filter(|p| p.is_file()));
        assert_eq!(
            super::apps::own_start_menus(),
            vec![format!(r"{}\microsoft\windows\start menu\programs\", real_pd.trim_end_matches('\\').to_lowercase())]
        );
        assert_eq!(super::startup::Scope::HklmStartupFolder.folder_path(), Some(real_pd_path.join(r"Microsoft\Windows\Start Menu\Programs\Startup")));
        assert_eq!(super::shortcuts::file(), Some(real_pd_path.join(r"WinRust\shortcuts.txt")));
        assert_eq!(super::shortcuts::program_file(r"wiztree\wiztree.exe"), real_pf_path.join(r"wiztree\wiztree.exe"));
        assert!(!super::shortcuts::pf(r"bogus-only\probe.exe"), "bogus ProgramFiles probe must not be found");
        assert_eq!(super::shortcuts::pf(r"rust-explorer\rust-explorer.exe"), real_pf_path.join(r"rust-explorer\rust-explorer.exe").is_file());
        let installed = real_pf_path.join(r"rust-shortcuts\rust-shortcuts.exe");
        let beside = std::env::current_exe().ok().map(|e| e.with_file_name("rust-shortcuts.exe"));
        assert_eq!(super::shortcuts::tool_exe(), [Some(installed), beside].into_iter().flatten().find(|p| p.is_file()));
        assert_eq!(super::eco::profile_file(), Some(real_pd_path.join(r"WinRust\profile.txt")));
        let own = real_pf_path.join("rust-settings").join("rust-settings.exe");
        assert_eq!(super::settings::own_exe(), own.is_file().then_some(own.clone()));
        assert_eq!(super::settings::rust_explorer_exe(), real_pf_path.join(r"rust-explorer\rust-explorer.exe"));
        #[cfg(feature = "apps")]
        assert_eq!(super::apps::start_menu_bases(), vec![real_pd_path]);
    }
}
