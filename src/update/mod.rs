//! Automatic updates without a UAC prompt: a scheduled task runs `WinRust.exe autoupdate` as SYSTEM at boot and once a day.
//! It reads the latest release's signed manifest (manifest.rs), downloads only the exes whose hash differs from the
//! installed copy, checks each against the manifest and swaps it in. Nothing new is installed and no setting is changed:
//! only files that are already in Program Files get replaced.
//!
//! A running exe cannot be overwritten but can be renamed: the old one becomes `<name>.exe.old` (deleted on the next run)
//! and the new one is used from the program's next start (sign-in, reboot, or when rs-shell restarts it).
use crate::*;
mod engine;
mod manifest;
pub(crate) mod schedule;
mod swap;
use engine::{ReleaseConfig, ReleaseTransport, apply_targets, check_release, combine_outcomes, available_version, needs_update};
use i18n::install::{ARP_KEY as ARP, autoupdate_enabled, home, self_exe, version_file};
use manifest::{marker_outdated, sha256_hex, ver};

/// The owner's ed25519 public key (`winrust-sign keygen`). The private half never enters the repository.
const KEY: &str = include_str!("../../update-key.pub");
pub(crate) const BASE: &str = i18n::install::RELEASE_BASE;
const TASK: &str = "WinRust-update";
const UPDATER_LNK: &str = "WinRust Updater";

/// Process-wide lock so overlapping manual and scheduled runs never race on staging files.
struct UpdateLock(HANDLE);

impl UpdateLock {
    fn acquire() -> Option<Self> {
        use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        let name = wide(r"Global\WinRust-AutoUpdate");
        let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        match unsafe { WaitForSingleObject(handle, 0) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Some(Self(handle)),
            _ => {
                unsafe { CloseHandle(handle) };
                None
            }
        }
    }
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::ReleaseMutex;
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Where a released file lives once installed (debloat.exe in two places). Names are the ones in payload.txt.
fn targets(name: &str) -> Vec<PathBuf> {
    let pf = program_files();
    match name {
        "WinRust.exe" => vec![self_exe()],
        "rs.exe" | "rs-launcher.exe" => vec![prog_dir().join(name)],
        "Task manager.exe" => vec![tm_dir().join("rtaskmgr-win32.exe")],
        "rs-du.exe" => vec![tm_dir().join(name)],
        "debloat.exe" => vec![tm_dir().join(name), db_dir().join(name)],
        "topbar.exe" | "reshell.exe" | "oxid-settings.exe" => vec![bar_dir().join(name)],
        "rust-explorer.exe" => vec![rx_dir().join(name), files_dir().join(FILES_EXE)],
        "rs-shell.exe" => vec![rx_dir().join(name)],
        "rs-wallpaper.exe" => vec![st_dir().join(name)],
        "wintools.exe" => vec![wt_dir().join(name)],
        "wiztree.exe" => vec![wz_dir().join(name)], // never Program Files\wiztree: that path is also the real WizTree.exe (#410)
        "photoview.exe" | "rust-settings.exe" | "rust-shortcuts.exe" | "purge.exe" => vec![pf.join(name.trim_end_matches(".exe")).join(name)],
        _ => vec![],
    }
}

/// curl.exe ships with Windows 10 1803+ and Windows 11 (schannel TLS, the system's certificates).
/// shortcut: no proxy from the user's settings (the task runs as SYSTEM); switch to WinHTTP if someone needs one.
struct CurlTransport;

impl ReleaseTransport for CurlTransport {
    fn fetch(&self, url: &str, dst: &Path) -> Result<(), String> {
        let curl = PathBuf::from(env::var("SystemRoot").unwrap_or(r"C:\Windows".into())).join(r"System32\curl.exe");
        let o = Command::new(&curl)
            .args(["-sSL", "--retry", "2", "--max-time", "600", "-w", "%{http_code}", "-o", &dst.to_string_lossy(), url])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| i18n::install::friendly_update_error(&e.to_string()))?;
        let code = String::from_utf8_lossy(&o.stdout).trim().parse::<u16>().unwrap_or(0);
        let stderr = String::from_utf8_lossy(&o.stderr);
        if code == 429 || code == 403 {
            let _ = fs::remove_file(dst);
            return Err(i18n::install::friendly_update_error(&format!("GitHub HTTP {code} rate limit")));
        }
        if code == 404 {
            let _ = fs::remove_file(dst);
            return Err(i18n::install::friendly_update_error("HTTP 404"));
        }
        if code >= 500 {
            let _ = fs::remove_file(dst);
            return Err(i18n::install::friendly_update_error(&format!("HTTP {code}")));
        }
        if !o.status.success() || (code != 0 && code >= 400) {
            let _ = fs::remove_file(dst);
            let raw = if !stderr.trim().is_empty() { stderr.trim().to_string() } else { format!("HTTP {code}") };
            return Err(i18n::install::friendly_update_error(&raw));
        }
        Ok(())
    }
}

/// Leftovers of earlier swaps whose program has exited since.
fn sweep() {
    let names = PAYLOAD.iter().map(|(n, _)| *n).chain(["WinRust.exe"]);
    let dirs: Vec<PathBuf> = names.flat_map(targets).filter_map(|t| t.parent().map(Path::to_path_buf)).collect();
    for d in dirs {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.contains(".exe.old") || n.ends_with(".exe.new") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let _ = fs::remove_dir_all(home().join("update")); // legacy fixed staging dir
}

fn sync_arp_version(version: &str) {
    let v = version.trim().trim_start_matches('v');
    if !v.is_empty() {
        let _ = run("reg", &["add", ARP, "/v", "DisplayVersion", "/t", "REG_SZ", "/d", v, "/f"]);
    }
}

fn run_self_apply() -> Result<String, String> {
    let o = Command::new(self_exe()).args(["autoupdate", "apply"]).creation_flags(0x0800_0000).output().map_err(|e| format!("autoupdate apply: {e}"))?;
    let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
    if o.status.success() {
        return Ok(out);
    }
    // Older releases (such as v0.8.7) do not have `autoupdate apply` yet: fall back to `autoupdate`,
    // which runs `from_self()` once `UpdateLock` has been released.
    if o.status.code() == Some(2) || out.contains("usage:") || err.contains("usage:") {
        let fb = Command::new(self_exe()).arg("autoupdate").creation_flags(0x0800_0000).output().map_err(|e| format!("autoupdate fallback: {e}"))?;
        let fb_out = String::from_utf8_lossy(&fb.stdout).trim().to_string();
        let fb_err = String::from_utf8_lossy(&fb.stderr).trim().to_string();
        return if fb.status.success() {
            Ok(fb_out)
        } else if !fb_out.is_empty() {
            Err(fb_out)
        } else if !fb_err.is_empty() {
            Err(fb_err)
        } else {
            Err(format!("autoupdate fallback: exit {}", fb.status))
        };
    }
    if !out.is_empty() {
        Err(out)
    } else if !err.is_empty() {
        Err(err)
    } else {
        Err(format!("autoupdate apply: exit {}", o.status))
    }
}

/// Stage 2 invoked synchronously by a freshly swapped `WinRust.exe` so embedded plugins apply right away.
pub(crate) fn autoupdate_apply() -> Result<String, String> {
    let work = home().join(format!("update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let r = from_self(&work);
    let _ = fs::remove_dir_all(&work);
    sync_updater_presence(&self_exe());
    if autoupdate_enabled() && PLUGINS.iter().any(|p| (p.installed)()) {
        let _ = register_watch_task();
    }
    r
}

/// `autoupdate`: one check. Each file is on its own: a failed download leaves the others updated and itself as it was.
/// Only the version explicitly approved by the user may override the scheduled update preference.
pub(crate) fn autoupdate(approved: Option<&str>) -> Result<String, String> {
    if approved.is_none() && !autoupdate_enabled() {
        return Ok(t!("автообновление отключено", "autoupdate: disabled", ja: "自動更新: 無効", pt: "autoupdate: desativado", zh: "自动更新：已禁用", tw: "自動更新：已停用", uk: "автооновлення: вимкнено").into());
    }
    let Some(lock) = UpdateLock::acquire() else {
        return Ok(t!("обновление уже выполняется", "autoupdate: already running", ja: "自動更新: 実行中です", pt: "autoupdate: já em execução", zh: "自动更新：正在运行", tw: "自動更新：正在執行中", uk: "автооновлення: уже виконується").into());
    };
    sweep();
    // an older release left WinRust Disk in the real WizTree's folder (#410): move it to its own before anything else
    if wz_old_install() {
        match wz_install() {
            Ok(()) => log(&format!("autoupdate: WinRust Disk -> {}", wz_dir().display())),
            Err(e) => log(&format!("autoupdate: WinRust Disk: {e}")),
        }
    }
    let work = home().join(format!("update-{}", std::process::id())); // under Program Files: a normal user cannot swap a file between check and copy
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let r = check(&work, approved);
    let swapped_self = r.as_ref().is_ok_and(|m| m.contains("WinRust.exe"));
    if swapped_self {
        if let Ok(v) = fs::read_to_string(version_file()) {
            sync_arp_version(&v);
        }
    }
    let _ = fs::remove_dir_all(&work);
    // Release UpdateLock before invoking the newly swapped WinRust.exe so legacy releases (like v0.8.7)
    // that fall back to `WinRust.exe autoupdate` can acquire the mutex cleanly.
    drop(lock);
    let plugins_pending = fs::read_to_string(version_file()).ok().is_some_and(|v| {
        let v = v.trim();
        !v.is_empty() && fs::read_to_string(home().join("plugins.txt")).ok().is_none_or(|p| p.trim() != v)
    });
    let own = if swapped_self || (is_standalone_updater() && r.is_ok() && plugins_pending) {
        run_self_apply()
    } else if approved.is_some() && r.is_err() {
        Ok(String::new())
    } else if is_standalone_updater() {
        // Standalone updater never overwrites plugins with its own (possibly dev) payload.
        Ok(String::new())
    } else {
        let w2 = home().join(format!("update-self-{}", std::process::id()));
        let _ = fs::create_dir_all(&w2);
        let out = from_self(&w2);
        let _ = fs::remove_dir_all(&w2);
        out
    };
    for r in [&r, &own] {
        match r {
            Ok(m) if m.is_empty() => {}
            Ok(m) => log(&format!("autoupdate: {m}")),
            Err(e) => log(&tf!("autoupdate: ОШИБКА {e}", "autoupdate: ERROR {e}", ja: "自動更新: エラー {e}", pt: "autoupdate: ERRO {e}", zh: "autoupdate: 错误 {e}", es: "actualización automática: ERROR {e}", de: "autoupdate: FEHLER {e}", fr: "mise à jour automatique : ERREUR {e}", tr: "autoupdate: HATA {e}", tw: "autoupdate：錯誤 {e}", uk: "autoupdate: ПОМИЛКА {e}")),
        }
    }
    let outcome = combine_outcomes(r, own);
    if outcome.is_ok() {
        sync_updater_presence(&self_exe());
        save_state(None, outcome.as_deref().unwrap_or("Up to date"));
    } else if let Err(e) = &outcome {
        save_state(None, &i18n::install::friendly_update_error(e));
    }
    outcome
}

/// A release may ship WinRust.exe alone (the plugins ride inside it). Once the auto-updater has put such a release in
/// (version.txt is this copy's own version), this copy replaces installed plugins that differ from the ones it carries,
/// once per version (plugins.txt). A plugin updated by hand afterwards (`update`, a dev build) is left alone.
fn from_self(work: &Path) -> Result<String, String> {
    let own = format!("v{}", env!("CARGO_PKG_VERSION"));
    let read = |f: &str| fs::read_to_string(home().join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let me = env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    if read("version.txt") != own || read("plugins.txt") == own || me != self_exe().canonicalize().ok() {
        return Ok(String::new());
    }
    let (mut done, mut errs) = (vec![], vec![]);
    for (name, bytes) in PAYLOAD.iter() {
        let sha = sha256_hex(bytes);
        let mut stale = vec![];
        let mut read_err = false;
        for t in targets(name) {
            match needs_update(name, &t, &sha) {
                Ok(true) => stale.push(t),
                Ok(false) => {}
                Err(e) => {
                    errs.push(e);
                    read_err = true;
                }
            }
        }
        if read_err || stale.is_empty() {
            continue;
        }
        let tmp = work.join(name);
        match fs::write(&tmp, bytes).map_err(|e| format!("{name}: {e}")).and_then(|_| apply_targets(&tmp, &stale, &put)) {
            Ok(()) => done.push(*name),
            Err(e) => errs.push(e),
        }
    }
    let msg = if done.is_empty() { String::new() } else { tf!("{own}: обновлено {}", "{own}: updated {}", ja: "{own}: {} を更新しました", pt: "{own}: atualizado {}", zh: "{own}：已更新 {}", es: "{own}: actualizado {}", de: "{own}: {} aktualisiert", fr: "{own} : {} mis à jour", tr: "{own}: {} güncellendi", tw: "{own}：已更新 {}", uk: "{own}: оновлено {}", done.join(", ")) };
    if errs.is_empty() {
        let _ = fs::write(home().join("plugins.txt"), &own); // failed files are retried on the next run
        sync_arp_version(&own);
        Ok(msg)
    } else { Err(format!("{msg}; {}", errs.join("; "))) }
}

/// A newer signed release than this one, found by the installer window (None until found, or when up to date).
pub(crate) static NEWER: Mutex<Option<String>> = Mutex::new(None);

/// This build's version. Not the installed one: an old WinRust.exe then called itself new and hid the update (#311).
pub(crate) fn current() -> &'static str {
    concat!("v", env!("CARGO_PKG_VERSION"))
}

/// Asks GitHub for the latest signed manifest (only to compare versions, nothing is installed); remembers a newer one in `NEWER`.
pub(crate) fn look_for_update() -> Option<String> {
    let r = probe().ok().flatten();
    *NEWER.lock().unwrap() = r.clone();
    r
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Checks real internet reachability through Windows' documented `INetworkListManager` COM API.
pub(crate) fn internet_online() -> bool {
    use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NLM_CONNECTIVITY_IPV4_INTERNET, NLM_CONNECTIVITY_IPV6_INTERNET, NetworkListManager};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(nlm) = CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) else {
            return false;
        };
        let Ok(c) = nlm.GetConnectivity() else {
            return false;
        };
        (c.0 & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0)) != 0
    }
}

fn save_state(latest: Option<&str>, note: &str) {
    let _ = i18n::install::write_update_state(now_secs(), latest, note);
}

/// Process-wide lock so only one background watcher runs at a time.
struct WatchLock(HANDLE);
impl WatchLock {
    fn acquire() -> Option<Self> {
        use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        let name = wide(r"Global\WinRust-AutoUpdateWatch");
        let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        match unsafe { WaitForSingleObject(handle, 0) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Some(Self(handle)),
            _ => {
                unsafe { CloseHandle(handle) };
                None
            }
        }
    }
}
impl Drop for WatchLock {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::ReleaseMutex;
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Background headless loop (`WinRust.exe autoupdate watch`): no window, no tray icon.
/// - Boot offline -> wait quietly until internet returns, then check immediately.
/// - No update -> wait 1 hour (even if internet drops mid-hour, finish the 1-hour timer).
/// - Timer ends offline -> stop timer and wait for internet to come back, then check immediately.
pub(crate) fn autoupdate_watch() -> Result<String, String> {
    if !autoupdate_enabled() {
        return Ok(t!("автообновление отключено", "autoupdate: disabled", ja: "自動更新: 無効", pt: "autoupdate: desativado", zh: "自动更新：已禁用", es: "autoupdate: desactivado", de: "autoupdate: deaktiviert", fr: "autoupdate : désactivé", tr: "autoupdate: devre dışı", tw: "自動更新：已停用", ko: "자동 업데이트: 사용 안 함", uk: "автооновлення: вимкнено").into());
    }
    let Some(_lock) = WatchLock::acquire() else {
        return Ok("autoupdate watch: already running".into());
    };
    const POLL_SECS: u64 = 15;
    let mut phase = schedule::initial_phase(internet_online());
    let mut notified_ver: Option<String> = None;
    loop {
        if !autoupdate_enabled() {
            return Ok(t!("автообновление отключено", "autoupdate: disabled", ja: "自動更新: 無効", pt: "autoupdate: desativado", zh: "自动更新：已禁用", es: "autoupdate: desactivado", de: "autoupdate: deaktiviert", fr: "autoupdate : désactivé", tr: "autoupdate: devre dışı", tw: "自動更新：已停用", ko: "자동 업데이트: 사용 안 함", uk: "автооновлення: вимкнено").into());
        }
        if phase == schedule::Phase::CheckNow {
            if !internet_online() {
                phase = schedule::Phase::WaitForNetwork;
                continue;
            }
            if i18n::install::notify_only_enabled() {
                match probe_latest() {
                    Ok(Some(v)) => {
                        if notified_ver.as_deref() != Some(v.as_str()) {
                            notified_ver = Some(v.clone());
                            notify_user_update(&v);
                        }
                    }
                    Ok(None) => {
                        notified_ver = None;
                    }
                    Err(e) => {
                        log(&format!("autoupdate watch: {e}"));
                    }
                }
            } else {
                // Default matches upstream behavior: silent background apply when Auto-update is on.
                let ver_before = tracked_version();
                match autoupdate(None) {
                    Ok(m) => {
                        notified_ver = None;
                        let ver_after = tracked_version();
                        if ver_after != ver_before || m.contains(".exe") {
                            let stale = i18n::install::stale_components(&i18n::install::installed_components());
                            if !stale.is_empty() {
                                notify_user_update(&ver_after);
                            }
                        }
                    }
                    Err(e) => {
                        log(&format!("autoupdate watch: {e}"));
                    }
                }
            }
            phase = schedule::after_check();
        }
        thread::sleep(std::time::Duration::from_secs(POLL_SECS));
        phase = schedule::step(phase, POLL_SECS, internet_online());
    }
}

/// Launches the fullscreen-safe update popup (`WinRust Updater.exe --notify <ver>`).
/// From an interactive session it checks `is_fullscreen_or_busy()` first; from Session 0 (SYSTEM)
/// it launches into the active console user's session so the popup itself checks fullscreen state there.
pub(crate) fn notify_user_update(version: &str) {
    let exe = {
        let s = self_exe();
        let u = i18n::install::updater_exe();
        if i18n::install::settings_installed() && s.is_file() {
            s
        } else if u.is_file() {
            u
        } else {
            s
        }
    };
    if !exe.is_file() {
        return;
    }
    let mut my_session = 0u32;
    let ok = unsafe {
        use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
        ProcessIdToSessionId(std::process::id(), &mut my_session) != 0
    };
    if ok && my_session != 0 {
        if i18n::install::is_fullscreen_or_busy() {
            return;
        }
        let _ = Command::new(exe).args(["--notify", version]).creation_flags(0x0800_0000).spawn();
        return;
    }
    // Session 0 (SYSTEM watcher): launch inside the active console user's session.
    let _ = spawn_notify_in_console_session(&exe, version);
}

fn spawn_notify_in_console_session(exe: &Path, version: &str) -> bool {
    use windows_sys::Win32::{
        Security::{DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ALL_ACCESS, TokenLinkedToken, TokenPrimary},
        System::{
            RemoteDesktop::{WTSGetActiveConsoleSessionId, WTSQueryUserToken},
            Threading::{CREATE_NO_WINDOW, CreateProcessAsUserW, PROCESS_INFORMATION, STARTUPINFOW},
        },
    };
    unsafe {
        let sid = WTSGetActiveConsoleSessionId();
        if sid == u32::MAX {
            return false;
        }
        let mut user_tok: HANDLE = null_mut();
        if WTSQueryUserToken(sid, &mut user_tok) == 0 {
            return false;
        }
        // Prefer linked elevated token so a requireAdministrator exe can open inside the user's session without error 740.
        let mut linked: HANDLE = null_mut();
        let mut ret = 0u32;
        let use_tok = if GetTokenInformation(user_tok, TokenLinkedToken, (&mut linked as *mut HANDLE).cast(), size_of::<HANDLE>() as u32, &mut ret) != 0 && !linked.is_null() {
            linked
        } else {
            user_tok
        };
        let mut prim: HANDLE = null_mut();
        let dup = DuplicateTokenEx(use_tok, TOKEN_ALL_ACCESS, null(), SecurityImpersonation, TokenPrimary, &mut prim) != 0;
        if !linked.is_null() {
            CloseHandle(linked);
        }
        CloseHandle(user_tok);
        if !dup {
            return false;
        }
        let mut cmd = wide(&format!("\"{}\" --notify {}", exe.display(), version));
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let desktop = wide(r"winsta0\default");
        si.lpDesktop = desktop.as_ptr() as *mut u16;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let started = CreateProcessAsUserW(prim, null(), cmd.as_mut_ptr(), null(), null(), 0, CREATE_NO_WINDOW, null(), null(), &si, &mut pi) != 0;
        CloseHandle(prim);
        if started {
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
        }
        started
    }
}

/// Debug watcher for PowerShell testing: uses a short `interval_secs` (e.g. 10) instead of 3600
/// and prints every connectivity/timer transition live without installing anything.
#[cfg(debug_assertions)]
pub(crate) fn autoupdate_watch_debug(interval_secs: u64, mut say: impl FnMut(&str)) -> Result<String, String> {
    let interval = interval_secs.max(3);
    let poll = (interval / 5).clamp(1, 5);
    let mut online = internet_online();
    let mut phase = schedule::initial_phase(online);
    say(&format!("debug-watch: interval={interval}s poll={poll}s online={online} start={phase:?}"));
    for tick in 1..=200 {
        if phase == schedule::Phase::CheckNow {
            if !online {
                phase = schedule::Phase::WaitForNetwork;
                say(&format!("[tick {tick}] OFFLINE -> WaitForNetwork (stopped timer)"));
            } else {
                let res = probe_latest();
                say(&format!("[tick {tick}] ONLINE CheckNow -> {res:?}"));
                phase = schedule::Phase::WaitTimer { remaining_secs: interval };
                say(&format!("[tick {tick}] -> WaitTimer({interval}s)"));
            }
        }
        thread::sleep(std::time::Duration::from_secs(poll));
        online = internet_online();
        let next = schedule::step(phase, poll, online);
        say(&format!("[tick {tick}] online={online} {phase:?} -> {next:?}"));
        phase = next;
    }
    Ok("debug-watch: finished".into())
}

pub(crate) fn probe_latest() -> Result<Option<String>, String> {
    let r = probe();
    match &r {
        Ok(Some(v)) => save_state(Some(v), &format!("Update available: {v}")),
        Ok(None) => save_state(None, "Up to date"),
        Err(e) => save_state(None, e),
    }
    r
}

/// The installed WinRust version being tracked (so a standalone `WinRust Updater.exe` still detects updates
/// for an older `v0.8.6` `WinRust.exe` and stays intact even after updating to `v0.8.7`).
pub(crate) fn tracked_version() -> String {
    i18n::install::installed_version().unwrap_or_else(|| current().to_string())
}

fn is_standalone_updater() -> bool {
    let me = env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    let upd = i18n::install::updater_exe().canonicalize().ok();
    me.is_some() && me == upd
}

fn probe() -> Result<Option<String>, String> {
    if !i18n::install::RELEASES_FIT_CPU {
        return Err(i18n::install::no_release_for_cpu());
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let work = env::temp_dir().join(format!("winrust-vercheck-{}-{nonce}", std::process::id()));
    fs::create_dir(&work).map_err(|e| e.to_string())?;
    let base_ver = tracked_version();
    let r = available_version(BASE, &work, KEY, &base_ver, &CurlTransport);
    let _ = fs::remove_dir_all(&work);
    r
}

pub(crate) fn manual_check(confirm: impl FnOnce(&str) -> bool) -> Result<String, String> {
    let result = probe();
    let available = matches!(result, Ok(Some(_)));
    let applied = engine::manual_update(result, confirm, |v| autoupdate(Some(v)))?;
    Ok(applied.unwrap_or_else(|| if available {
        t!("Обновление отменено", "Update canceled", tw: "已取消更新", uk: "Оновлення скасовано").into()
    } else { String::new() }))
}

fn check(work: &Path, approved: Option<&str>) -> Result<String, String> {
    if !i18n::install::RELEASES_FIT_CPU {
        return Ok(i18n::install::no_release_for_cpu()); // not an error: the scheduled run still applies this build's own payload
    }
    let running = env::current_exe().ok().and_then(|p| p.canonicalize().ok()).zip(self_exe().canonicalize().ok());
    let running_own = if running.is_some_and(|(running, own)| running == own) {
        ver(current())
    } else if is_standalone_updater() {
        ver(&tracked_version())
    } else {
        None
    };
    let cfg = ReleaseConfig { base: BASE, approved, work, home: &home(), running_own: running_own.as_deref(), key: KEY };
    check_release(&cfg, &CurlTransport, &targets, &put)
}

/// After install / uninstall: the task and the installer copy exist exactly while at least one plugin is installed.
pub(crate) fn updater_sync() {
    if PLUGINS.iter().any(|p| (p.installed)()) {
        soft(t!("автообновление не включено", "automatic updates were not enabled", ja: "自動更新は有効になりませんでした", pt: "as atualizações automáticas não foram ativadas", zh: "未启用自动更新", es: "no se activaron las actualizaciones automáticas", de: "automatische Updates wurden nicht aktiviert", fr: "les mises à jour automatiques n’étaient pas activées", tr: "otomatik güncellemeler etkinleştirilmedi", tw: "未啟用自動更新", uk: "автооновлення не ввімкнено"), enable());
    } else {
        let _ = crate::task::delete(TASK);
        let _ = fs::remove_file(start_lnk(UPDATER_LNK));
        let _ = fs::remove_file(i18n::install::updater_exe());
        notify_ui::unregister_toast();
        let _ = run("reg", &["delete", ARP, "/f"]);
        let _ = fs::remove_dir_all(home()); // fails harmlessly if this very copy is running
    }
}

/// Switches between silent auto-install (default) and notify-only (popup with Not now / Update now).
pub(crate) fn set_notify_only(on: bool) -> Result<String, String> {
    run("reg", &["add", ARP, "/v", "AutoUpdateNotifyOnly", "/t", "REG_DWORD", "/d", if on { "1" } else { "0" }, "/f"])?;
    let msg = if on {
        t!("уведомления перед установкой включены", "notify before installing enabled", ja: "インストール前の通知を有効にしました", pt: "notificação antes de instalar ativada", zh: "已启用安装前通知", es: "aviso antes de instalar activado", de: "Benachrichtigung vor der Installation aktiviert", fr: "notification avant installation activée", tr: "yüklemeden önce bildirim etkin", tw: "已啟用安裝前通知", ko: "설치 전 알림 사용", uk: "сповіщення перед встановленням увімкнено").to_string()
    } else {
        t!("тихая автоустановка включена", "silent auto-install enabled", ja: "サイレント自動インストールを有効にしました", pt: "instalação automática silenciosa ativada", zh: "已启用静默自动安装", es: "instalación automática silenciosa activada", de: "stille automatische Installation aktiviert", fr: "installation automatique silencieuse activée", tr: "sessiz otomatik yükleme etkin", tw: "已啟用靜默自動安裝", ko: "자동 무음 설치 사용", uk: "тихе автовстановлення увімкнено").to_string()
    };
    log(&format!("autoupdate: {msg}"));
    Ok(msg)
}

/// Turns automatic updates on or off: persists `AutoUpdate` in HKLM and enables or disables the scheduled task.
pub(crate) fn set_autoupdate(on: bool) -> Result<String, String> {
    run("reg", &["add", ARP, "/v", "AutoUpdate", "/t", "REG_DWORD", "/d", if on { "1" } else { "0" }, "/f"])?;
    if on {
        enable()?;
        let msg = t!("автообновление включено", "automatic updates enabled", ja: "自動更新を有効にしました", pt: "atualizações automáticas ativadas", zh: "已启用自动更新", tw: "已啟用自動更新", uk: "автооновлення ввімкнено").to_string();
        log(&format!("autoupdate: {msg}"));
        Ok(msg)
    } else {
        if let Err(e) = crate::task::set_enabled(TASK, false) {
            log(&format!("autoupdate: disable task: {e}"));
            return Err(tf!("Проверка отключена, но задача не отключена: {e}", "Checks disabled, but could not disable the task: {e}", tw: "已關閉自動更新，但無法停用排程工作：{e}", uk: "Перевірку вимкнено, але завдання не вимкнено: {e}"));
        }
        let msg = t!("автообновление отключено", "automatic updates disabled", ja: "自動更新を無効にしました", pt: "atualizações automáticas desativadas", zh: "已禁用自动更新", tw: "已停用自動更新", uk: "автооновлення вимкнено").to_string();
        log(&format!("autoupdate: {msg}"));
        Ok(msg)
    }
}

/// Keeps `WinRust Updater.exe` and its Start Menu shortcut mutually exclusive with `rust-settings`:
/// - When `rust-settings` IS installed: removes `WinRust Updater.exe` (or moves it aside to `.old` if running)
///   and deletes the `WinRust Updater` Start Menu shortcut so Settings handles all updates.
/// - When `rust-settings` is NOT installed (and at least one plugin is installed): creates or swap-updates
///   `WinRust Updater.exe` from `source_exe` and registers the `WinRust Updater` Start Menu shortcut.
pub(crate) fn sync_updater_presence(source_exe: &Path) {
    let upd_exe = i18n::install::updater_exe();
    if i18n::install::settings_installed() {
        let _ = fs::remove_file(start_lnk(UPDATER_LNK));
        if upd_exe.is_file() && fs::remove_file(&upd_exe).is_err() {
            let old = PathBuf::from(format!("{}.old", upd_exe.display()));
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&upd_exe, &old);
        }
        notify_ui::refresh_toast_if_registered();
        return;
    }
    if !PLUGINS.iter().any(|p| (p.installed)()) {
        return;
    }
    let same_upd = source_exe.canonicalize().ok().zip(upd_exe.canonicalize().ok()).is_some_and(|(a, b)| a == b);
    if !same_upd && source_exe.is_file() {
        let r = if upd_exe.is_file() {
            swap::swap_all(source_exe, std::slice::from_ref(&upd_exe))
        } else {
            put(source_exe, &upd_exe)
        };
        soft("WinRust Updater.exe", r);
    }
    let target = if upd_exe.is_file() { upd_exe } else { self_exe() };
    soft(UPDATER_LNK, shortcut(&start_lnk(UPDATER_LNK), &target, "--updater"));
    notify_ui::refresh_toast_if_registered();
}

fn register_watch_task() -> Result<(), String> {
    let upd_exe = i18n::install::updater_exe();
    // On v0.8.8+ `WinRust.exe` itself carries `autoupdate watch`, so removing `WinRust Updater.exe` when
    // `rust-settings` is installed never breaks the scheduled task. Fall back to `WinRust Updater.exe` only
    // when `WinRust.exe` is missing or an older pre-updater release.
    let self_outdated = fs::read_to_string(version_file()).ok().is_some_and(|s| marker_outdated(&s, current()));
    let watch_exe = if !i18n::install::settings_installed() && upd_exe.is_file() && (!self_exe().is_file() || self_outdated) {
        upd_exe
    } else {
        self_exe()
    };
    // SYSTEM: writes Program Files without asking. Starts silently at boot and runs the network-aware hourly loop (no tray icon).
    crate::task::Task { name: TASK, exe: &watch_exe, args: "autoupdate watch", user: None, highest: true, when: crate::task::When::BootWatch }.register()
}

fn enable() -> Result<(), String> {
    let me = env::current_exe().map_err(|e| e.to_string())?;
    fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let same = me.canonicalize().ok().zip(self_exe().canonicalize().ok()).is_some_and(|(a, b)| a == b);
    // a long-ago downloaded installer must not replace a newer updater: version.txt would go on calling it current
    let newer = fs::read_to_string(version_file()).ok().filter(|s| self_exe().is_file() && marker_outdated(current(), s));
    if !same && newer.is_none() {
        put(&me, &self_exe())?;
        // installed by hand over an older release (or fresh install with no marker yet): keep version.txt current (#836)
        let marker = version_file();
        let existing = fs::read_to_string(&marker).ok();
        if existing.as_deref().is_none_or(|s| s.trim().is_empty() || marker_outdated(s, current())) {
            soft("version.txt", fs::write(&marker, current()).map_err(|e| e.to_string()));
        }
    }
    let exe = self_exe().display().to_string();
    let uninstall = format!("\"{exe}\" rollback --yes");
    let vals = [("DisplayName", "REG_SZ", "WinRust"), ("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION")), ("Publisher", "REG_SZ", "Lemxy"), ("DisplayIcon", "REG_SZ", &exe), ("UninstallString", "REG_SZ", &uninstall), ("NoModify", "REG_DWORD", "1"), ("NoRepair", "REG_DWORD", "1")];
    for (name, kind, data) in vals {
        soft(t!("нет записи в «Установленных приложениях»", "no entry in Installed apps", ja: "インストール済みアプリに登録されませんでした", pt: "sem entrada em Aplicativos instalados", zh: "未添加到“已安装的应用”", es: "no hay entrada en Aplicaciones instaladas", de: "kein Eintrag unter „Installierte Apps“", fr: "aucune entrée dans les applications installées", tr: "Yüklü uygulamalar listesinde kayıt yok", tw: "「已安裝的應用程式」中沒有項目", uk: "немає запису в «Установлених програмах»"), run("reg", &["add", ARP, "/v", name, "/t", kind, "/d", data, "/f"]));
    }
    if let Some(v) = &newer {
        sync_arp_version(v); // the loop above wrote this older copy's version
    }
    sync_updater_presence(&me);
    if !autoupdate_enabled() {
        return crate::task::set_enabled(TASK, false);
    }
    register_watch_task()
}
