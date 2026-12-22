//! Starting things the way the shell does, without relying on Explorer being the shell.
//!
//! `explorer.exe <target>` is how WinRust hands most targets over: it starts paths, shortcuts, shell addresses and protocol
//! URIs (`ms-settings:`) with the desktop user's normal, unelevated token. A program is the exception — Explorer treats it
//! as a path to show, and when Explorer is not the shell (WinRust replaces it: see `rust-explorer`) the command only opens
//! a folder window and Windows never starts the program. That is why "Terminal" in the Win+X menu opened the file manager,
//! and why the installer's own "start it now" steps started nothing at all.
//!
//! [`program`] starts those the way Explorer would. From an elevated caller (the bar runs as admin, so does the installer)
//! the program gets the session's own token, borrowed from sihost.exe (or Explorer), so it can still ask UAC for more.
//! `runas /trustlevel:0x20000` made a "basic user" token out of the caller's admin one instead, and UAC cannot raise that:
//! an app opened from the bar that asked for admin rights got a copy without them, quietly (WinRust Disk relaunched
//! itself that way forever). Other callers keep `runas /trustlevel`; ShellExecuteW is the last resort.

use std::{path::Path, process::Command};

/// CreateProcessW flag: no console window for the helper.
const NO_WINDOW: u32 = 0x0800_0000;

/// The extensions Explorer, not being the shell, opens as a folder instead of starting the program.
const PROGRAM_EXTS: [&str; 7] = ["exe", "com", "scr", "bat", "cmd", "msc", "cpl"];

fn ext_of(target: &str) -> String {
    match target.trim().trim_matches('"').rsplit_once('.') {
        Some((_, ext)) => ext.trim().to_ascii_lowercase(),
        None => String::new(),
    }
}

/// True for the targets [`program`] has to start itself: `wt.exe`, `taskmgr.exe`, `devmgmt.msc`, `powercfg.cpl`, a `.bat`.
pub fn is_program(target: &str) -> bool {
    let t = target.trim().trim_matches('"');
    if t.is_empty() || is_uri(t) {
        return false;
    }
    PROGRAM_EXTS.contains(&ext_of(t).as_str())
}

/// A protocol URI or a shell address: the shell's, even when its host name ends in `.com` like an exe would.
fn is_uri(t: &str) -> bool {
    if t.contains("://") || t.starts_with("::") {
        return true;
    }
    match t.find(':') {
        Some(i) if (1..8).contains(&i) && !(i == 1 && (t[i + 1..].starts_with('\\') || t[i + 1..].starts_with('/'))) => {
            t[..i].chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
        }
        _ => false,
    }
}

/// The applet path given to `control.exe`: a full path stays as it is, a bare name gets System32.
fn cpl_target(target: &str) -> String {
    if target.contains(['\\', '/', ':']) {
        target.to_string()
    } else {
        format!("{}\\{}", system32_dir(), target)
    }
}

/// A bare program name resolves to System32 when it exists there (`taskmgr.exe` from the Win+X menu):
/// CreateProcessWithTokenW and runas need a real file path (#1000).
fn exe_target(target: &str) -> String {
    if target.contains(['\\', '/', ':']) {
        return target.to_string();
    }
    let full = system_program(target);
    if Path::new(&full).is_file() { full } else { target.to_string() }
}

/// The Windows folder as Windows itself reports it: the environment of an elevated process comes from whoever
/// started it, so %SystemRoot% / %ProgramFiles% cannot be trusted to name the system folders.
fn windows_dir() -> String {
    let mut buf = [0u16; 260];
    let n = unsafe { windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() { return r"C:\Windows".into(); }
    String::from_utf16_lossy(&buf[..n])
}

fn system32_dir() -> String {
    let mut buf = [0u16; 260];
    let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() { return format!(r"{}\System32", windows_dir()); }
    String::from_utf16_lossy(&buf[..n])
}

pub fn program_files_dir() -> String {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath}};
    let mut p: *mut u16 = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut p) } != 0 || p.is_null() {
        return r"C:\Program Files".into();
    }
    let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
    unsafe { CoTaskMemFree(p as *mut _) };
    s
}

/// `%ProgramData%` as Windows reports it, not as the launcher environment says.
pub fn program_data_dir() -> String {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath}};
    let mut p: *mut u16 = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramData, 0, std::ptr::null_mut(), &mut p) } != 0 || p.is_null() {
        return r"C:\ProgramData".into();
    }
    let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
    unsafe { CoTaskMemFree(p as *mut _) };
    s
}

/// The full path of a Windows tool for a caller that may run elevated: CreateProcess searches the caller's own
/// folder first, so a `reg.exe` dropped next to the installer or the bar would run instead of the real one.
/// A name that already carries a path is left alone.
pub fn system_program(prog: &str) -> String {
    system_program_with(prog, windows_dir, system32_dir, program_files_dir)
}

/// The folders are passed in (and only asked for when a name needs them) so the rule can be tested without Windows.
fn system_program_with(prog: &str, windows: impl FnOnce() -> String, system32: impl FnOnce() -> String, programs: impl FnOnce() -> String) -> String {
    if prog.contains(['\\', '/', ':']) {
        return prog.to_string();
    }
    let name = if Path::new(prog).extension().is_some() { prog.to_string() } else { format!("{prog}.exe") };
    if name.eq_ignore_ascii_case("explorer.exe") {
        // the shell itself sits in the Windows folder, not in System32
        format!(r"{}\explorer.exe", windows())
    } else if name.eq_ignore_ascii_case("powershell.exe") {
        format!(r"{}\WindowsPowerShell\v1.0\powershell.exe", system32())
    } else if name.eq_ignore_ascii_case("pwsh.exe") {
        // PowerShell 7 has its own folder; there is no System32 copy
        format!(r"{}\PowerShell\7\pwsh.exe", programs())
    } else {
        format!(r"{}\{name}", system32())
    }
}

/// Starts a program with the desktop user's normal token, without a UAC prompt: true when something was started.
/// `runas` starts executables only (it cannot pass them arguments), so the console and control-panel files go through the
/// shell's own association, which is also where their elevation comes from.
/// `control.exe appwiz.cpl` finds the applet in System32 and hosts it the way the Run box does; a bare `.cpl` file
/// handed to ShellExecuteW has no "open" verb on Windows 11 (SE_ERR_NOASSOC, returns 31), so it is mapped to `control.exe`.
pub fn program(target: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let target = target.trim().trim_matches('"');
    if target.is_empty() {
        return false;
    }
    if ext_of(target) == "cpl" {
        // keep the applet path as the argument: `control.exe "C:\\Windows\\System32\\appwiz.cpl"` works for a full path too
        let cpl = cpl_target(target);
        let control = system_program("control.exe");
        if elevated() && as_session_user(&format!("\"{control}\" \"{cpl}\"")) {
            return true;
        }
        if shell_execute_args(&control, &cpl) {
            return true;
        }
    }
    if matches!(ext_of(target).as_str(), "exe" | "com" | "scr") {
        let exe = exe_target(target);
        if elevated() {
            return as_session_user(&format!("\"{exe}\""))
                || Command::new(system_program("runas")).args(["/trustlevel:0x20000", &exe]).creation_flags(NO_WINDOW).spawn().is_ok();
        }
        // Task Manager asks an admin for elevation ("highestAvailable"): a limited token cannot start it, and runas
        // fails after it has started, so nothing happened without rtaskmgr-win32 (#1000)
        if Path::new(target).file_name().is_some_and(|n| n.eq_ignore_ascii_case("taskmgr.exe")) {
            return shell_execute(&system_program(target));
        }
        if Command::new(system_program("runas")).args(["/trustlevel:0x20000", &exe]).creation_flags(NO_WINDOW).spawn().is_ok() {
            return true;
        }
    }
    let ext = ext_of(target);
    if matches!(ext.as_str(), "bat" | "cmd" | "msc") && elevated() {
        // never with the caller's admin rights: no ShellExecute fallback here
        let line = script_line(&exe_target("cmd.exe"), &exe_target(target), ext == "msc");
        return as_session_user(&line) || Command::new(system_program("runas")).args(["/trustlevel:0x20000", &line]).creation_flags(NO_WINDOW).spawn().is_ok();
    }
    shell_execute(target)
}

/// cmd.exe runs a batch file; a console file goes through `start`, the shell, which asks UAC for mmc as usual.
fn script_line(cmd: &str, file: &str, console_file: bool) -> String {
    if console_file { format!("\"{cmd}\" /d /c start \"\" \"{file}\"") } else { format!("\"{cmd}\" /d /s /c \"\"{file}\"\"") }
}

/// Starts an executable with arguments using the desktop user's normal token.
pub fn executable_args(exe: &Path, args: &[&str]) -> bool {
    use std::{os::windows::process::CommandExt, process::Stdio};
    if elevated() {
        let mut cmdline = quoted_arg(&exe.to_string_lossy());
        for arg in args {
            cmdline.push(' ');
            cmdline.push_str(&quoted_arg(arg));
        }
        return as_session_user(&cmdline)
            || Command::new(system_program("runas")).args(["/trustlevel:0x20000", &cmdline]).creation_flags(NO_WINDOW).spawn().is_ok();
    }
    Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

/// The longest command line CreateProcess takes is 32767 UTF-16 units with its closing NUL; this leaves room.
const MAX_CMDLINE: usize = 32_000;

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Keep the shortcut's arguments intact, including profiles and quoted paths.
fn shortcut_line(exe: &str, args: &str) -> String {
    let mut line = quoted_arg(exe);
    if !args.trim().is_empty() {
        line.push(' ');
        line.push_str(args.trim());
    }
    line
}

/// Shift+click starts one instance, even with no files. A non-program shortcut goes to the shell as a shortcut,
/// never as the executable its icon may have come from. Neither path falls back to the elevated bar's own token.
pub fn new_instance(exe: &str, args: &str, shortcut: &str) -> bool {
    if !exe.is_empty() && start_line(&shortcut_line(exe, args), exe, args) {
        return true;
    }
    let explorer = system_program("explorer.exe");
    !shortcut.is_empty() && executable_args(Path::new(explorer.as_str()), &[shortcut])
}

/// The command lines that start `exe` with `args` (what its shortcut passes, as the shortcut has it) on each of `files`,
/// the way Windows opens what is dropped on a program's button. A long drop is split into several lines so none goes over
/// the limit; one file is never split. No files, no line.
pub fn file_command_lines(exe: &str, args: &str, files: &[String]) -> Vec<String> {
    let head = shortcut_line(exe, args);
    let mut lines = Vec::new();
    let (mut line, mut n) = (head.clone(), 0);
    for file in files {
        let q = quoted_arg(file);
        if n > 0 && units(&line) + 1 + units(&q) > MAX_CMDLINE {
            lines.push(std::mem::replace(&mut line, head.clone()));
            n = 0;
        }
        line.push(' ');
        line.push_str(&q);
        n += 1;
    }
    if n > 0 {
        lines.push(line);
    }
    lines
}

/// Opens `files` with the program `exe` (and the `args` its shortcut passes), as a drop on its taskbar button does, using the
/// desktop user's normal token: from an elevated bar the app must not come up elevated with a file that was dragged in from
/// a normal window. True when something was started.
pub fn open_files_with(exe: &str, args: &str, files: &[String]) -> bool {
    let mut started = false;
    for line in file_command_lines(exe, args, files) {
        started |= start_line(&line, exe, &line_params(&line));
    }
    started
}

/// What follows the program in a command line made by `file_command_lines`.
fn line_params(line: &str) -> String {
    // the head is `"exe"` plus the shortcut's arguments; the parameters for ShellExecute are everything after the exe
    line.strip_prefix('"').and_then(|r| r.find('"').map(|i| r[i + 1..].trim().to_string())).unwrap_or_default()
}

fn start_line(line: &str, exe: &str, params: &str) -> bool {
    use std::os::windows::process::CommandExt;
    if elevated() {
        // never the bar's own rights, and no ShellExecute fallback (it would start an app that wants admin silently elevated)
        return as_session_user(line) || Command::new(system_program("runas")).args(["/trustlevel:0x20000", line]).creation_flags(NO_WINDOW).spawn().is_ok();
    }
    // an app that asks for admin rights cannot be created with CreateProcessW; the shell starts it (and asks UAC)
    create_process(line) || shell_execute_args(exe, params)
}

/// CreateProcessW on a complete command line, with the caller's own token.
fn create_process(line: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW},
    };
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut cmd: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let ok = CreateProcessW(std::ptr::null(), cmd.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, 0, std::ptr::null(), std::ptr::null(), &si, &mut pi) != 0;
        if ok {
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
        }
        ok
    }
}

/// [`executable_args`] with the arguments as one command line, kept as written (a jump list task's own, such as
/// `--incognito` or `--profile-directory="Profile 1"`), again with the desktop user's normal token.
pub fn executable_cmdline(exe: &Path, args: &str) -> bool {
    use std::{os::windows::process::CommandExt, process::Stdio};
    if args.trim().is_empty() {
        return executable_args(exe, &[]);
    }
    if elevated() {
        let cmdline = format!("{} {args}", quoted_arg(&exe.to_string_lossy()));
        return as_session_user(&cmdline)
            || Command::new(system_program("runas")).args(["/trustlevel:0x20000", &cmdline]).creation_flags(NO_WINDOW).spawn().is_ok();
    }
    Command::new(exe).raw_arg(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

/// Windows doubles backslashes before a literal quote or the closing quote of an argument.
fn quoted_arg(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        out.extend(std::iter::repeat_n('\\', if c == '"' { 2 * slashes + 1 } else { slashes }));
        out.push(c);
        slashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', 2 * slashes));
    out.push('"');
    out
}

/// This process really has admin rights: the Administrators group is on. The "basic user" token says it is elevated too
/// (High integrity), but there the group is deny-only.
fn elevated() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Starts `cmdline` with the token of the session's own shell host (sihost.exe, always there and never elevated; Explorer
/// when it is missing): the token a program started from the desktop gets. Needs an elevated caller (CreateProcessWithTokenW
/// wants SeImpersonatePrivilege). False when nothing was started.
fn as_session_user(cmdline: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{DuplicateTokenEx, SecurityImpersonation, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{CREATE_UNICODE_ENVIRONMENT, CreateProcessWithTokenW, OpenProcess, OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW},
        },
    };
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        let mut mine = 0u32;
        ProcessIdToSessionId(std::process::id(), &mut mine);
        // the donors in this session, sihost first
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return false;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut donors: Vec<(u8, u32)> = vec![];
        let mut more = Process32FirstW(snap, &mut pe) != 0;
        while more {
            let name = String::from_utf16_lossy(&pe.szExeFile[..pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]).to_lowercase();
            let rank = match name.as_str() {
                "sihost.exe" => Some(0),
                "explorer.exe" => Some(1),
                _ => None,
            };
            let mut s = u32::MAX;
            if let Some(r) = rank
                && ProcessIdToSessionId(pe.th32ProcessID, &mut s) != 0
                && s == mine
            {
                donors.push((r, pe.th32ProcessID));
            }
            more = Process32NextW(snap, &mut pe) != 0;
        }
        CloseHandle(snap);
        donors.sort();
        let dir = std::env::var("USERPROFILE").map(|d| wide(&d)).unwrap_or_else(|_| vec![0]);
        for (_, pid) in donors {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if p.is_null() {
                continue;
            }
            let (mut tok, mut prim): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
            let got = OpenProcessToken(p, TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY, &mut tok) != 0;
            CloseHandle(p);
            if !got {
                continue;
            }
            let dup = DuplicateTokenEx(tok, MAXIMUM_ALLOWED, std::ptr::null(), SecurityImpersonation, TokenPrimary, &mut prim) != 0;
            CloseHandle(tok);
            if !dup {
                continue;
            }
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmd = wide(cmdline);
            let ok = CreateProcessWithTokenW(prim, 0, std::ptr::null(), cmd.as_mut_ptr(), CREATE_UNICODE_ENVIRONMENT, std::ptr::null(), dir.as_ptr(), &si, &mut pi) != 0;
            CloseHandle(prim);
            if ok {
                CloseHandle(pi.hProcess);
                CloseHandle(pi.hThread);
                return true;
            }
        }
        false
    }
}

/// The shell's own "open" association: the last resort, and the normal way for `.msc` / `.bat`.
fn shell_execute(target: &str) -> bool {
    shell_execute_args(target, "")
}

/// Open a URL with the shell's default handler, without cmd.exe parsing it.
/// Only `http`/`https` and `mailto` targets are accepted.
pub fn url(target: &str) -> bool {
    let t = target.trim();
    let ok = ["https://", "http://", "mailto:"].iter().any(|p| t.len() > p.len() && t.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p)));
    ok && shell_execute(t)
}

/// `ShellExecuteW("open", file, args)`: true when the shell started it.
fn shell_execute_args(file: &str, args: &str) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{UI::Shell::ShellExecuteW, UI::WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, file_w, args_w) = (wide("open"), wide(file), wide(args));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file_w.as_ptr(), if args.is_empty() { null() } else { args_w.as_ptr() }, null(), SW_SHOWNORMAL) as isize > 32 }
}

#[cfg(test)]
mod tests {
    use super::{cpl_target, exe_target, file_command_lines, is_program, line_params, shortcut_line, system_program, system_program_with, url};

    #[test]
    fn url_accepts_only_web_and_mail_targets() {
        assert!(!url("file:///C:/Windows/System32/cmd.exe"));
        assert!(!url("cmd.exe"));
        assert!(!url("https://"));
        assert!(!url(""));
        // a non-ASCII target must be refused, not panic on a byte slice
        assert!(!url("https\u{e9}x"));
    }

    #[test]
    fn new_instance_keeps_shortcut_arguments_without_an_empty_file() {
        let exe = r"C:\Program Files\App\App.exe";
        assert_eq!(shortcut_line(exe, ""), r#""C:\Program Files\App\App.exe""#);
        let args = r#"--profile-directory="Profile 1" --new-window"#;
        assert_eq!(shortcut_line(exe, args), r#""C:\Program Files\App\App.exe" --profile-directory="Profile 1" --new-window"#);
    }

    #[test]
    fn scripts_are_quoted_for_cmd() {
        assert_eq!(super::script_line("c.exe", r"C:\a b\x.bat", false), r#""c.exe" /d /s /c ""C:\a b\x.bat"""#);
        assert_eq!(super::script_line("c.exe", "x.msc", true), r#""c.exe" /d /c start "" "x.msc""#);
    }

    #[test]
    fn system_programs_come_from_windows_folders() {
        let f = |prog: &str| system_program_with(prog, || r"C:\Windows".into(), || r"C:\Windows\System32".into(), || r"C:\Program Files".into());
        assert_eq!(f("reg"), r"C:\Windows\System32\reg.exe");
        assert_eq!(f("sc.exe"), r"C:\Windows\System32\sc.exe");
        assert_eq!(f("taskkill"), r"C:\Windows\System32\taskkill.exe");
        // the shell is in the Windows folder, PowerShell 5.1 and 7 in their own ones
        assert_eq!(f("explorer.exe"), r"C:\Windows\explorer.exe");
        assert_eq!(f("powershell"), r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        assert_eq!(f("pwsh"), r"C:\Program Files\PowerShell\7\pwsh.exe");
        // a folder is only asked for when the name needs it
        let never = || -> String { panic!("not asked") };
        assert_eq!(system_program_with("reg", never, || r"C:\Win\Sys32".into(), never), r"C:\Win\Sys32\reg.exe");
        // anything that already carries a path is not rewritten
        for p in [r"C:\Tools\reg.exe", r"sub\reg.exe", "/usr/bin/reg"] {
            assert_eq!(f(p), p);
        }
        // the real folders come from Windows: the tools are found where it says
        assert!(std::path::Path::new(&system_program("reg")).is_file(), "{}", system_program("reg"));
        assert!(std::path::Path::new(&system_program("explorer.exe")).is_file());
        assert!(std::path::Path::new(&super::program_files_dir()).is_dir(), "{}", super::program_files_dir());
        assert!(std::path::Path::new(&super::program_data_dir()).is_dir(), "{}", super::program_data_dir());
    }

    #[test]
    fn programs_are_told_from_shell_targets() {
        for p in ["wt.exe", "taskmgr.exe", r"C:\Windows\System32\taskmgr.exe", "devmgmt.msc", "powercfg.cpl"] {
            assert!(is_program(p), "{p} is a program");
        }
        // these go through explorer.exe like before: it hands them to the shell without needing to be the shell
        for p in ["shell:MyComputerFolder", "ms-settings:", "https://example.com", r"C:\Users", "app.lnk", "regedit"] {
            assert!(!is_program(p), "{p} is not a program");
        }
    }

    #[test]
    fn bare_program_names_resolve_to_windows_folders() {
        let p = exe_target("taskmgr.exe");
        assert!(p.to_lowercase().ends_with(r"\system32\taskmgr.exe"), "{p}");
        let e = exe_target("explorer.exe");
        assert!(std::path::Path::new(&e).is_file(), "{e}");
        assert_eq!(std::path::Path::new(&e).parent().and_then(|p| p.to_str()).map(str::to_lowercase), Some(super::windows_dir().to_lowercase()), "{e}");
        assert_eq!(exe_target(r"C:\Windows\System32\taskmgr.exe"), r"C:\Windows\System32\taskmgr.exe");
        assert_eq!(exe_target("no-such-winrust-tool.exe"), "no-such-winrust-tool.exe");
    }

    #[test]
    fn cpl_targets_become_control_args() {
        // the Start list holds C:\Windows\System32\appwiz.cpl; the shell has no "open" verb for a raw .cpl, so it
        // must go to control.exe (see program()): a full path stays as it is, a bare name gets System32
        assert_eq!(cpl_target("appwiz.cpl").to_lowercase(), format!("{}\\appwiz.cpl", super::system32_dir()).to_lowercase());
        assert_eq!(cpl_target(r"C:\Windows\System32\appwiz.cpl"), r"C:\Windows\System32\appwiz.cpl");
        assert_eq!(cpl_target(r"D:\tools\test.cpl"), r"D:\tools\test.cpl");
    }

    #[test]
    fn dropped_files_follow_the_program_and_its_arguments() {
        let files = vec![r"C:\Users\me\a b.txt".to_string(), r"D:\x\".to_string()];
        let lines = file_command_lines(r"c:\app\app.exe", r#"--profile-directory="Profile 1""#, &files);
        assert_eq!(lines, vec![r#""c:\app\app.exe" --profile-directory="Profile 1" "C:\Users\me\a b.txt" "D:\x\\""#.to_string()]);
        assert_eq!(line_params(&lines[0]), r#"--profile-directory="Profile 1" "C:\Users\me\a b.txt" "D:\x\\""#);
    }

    #[test]
    fn no_files_no_command_line() {
        assert!(file_command_lines(r"c:\app\app.exe", "", &[]).is_empty());
    }

    #[test]
    fn a_long_drop_is_split_below_the_limit_and_loses_no_file() {
        let files: Vec<String> = (0..2000).map(|i| format!(r"C:\some\folder\with\a\long\path\file number {i}.txt")).collect();
        let lines = file_command_lines(r"c:\app\app.exe", "", &files);
        assert!(lines.len() > 1, "2000 files cannot fit one command line");
        assert!(lines.iter().all(|l| l.encode_utf16().count() <= 32_000));
        let count: usize = lines.iter().map(|l| l.matches("file number").count()).sum();
        assert_eq!(count, files.len());
    }

    #[test]
    fn one_huge_file_name_is_not_split() {
        let file = format!(r"C:\{}.txt", "x".repeat(33_000));
        let lines = file_command_lines(r"c:\app\app.exe", "", &[file, "second.txt".to_string()]);
        assert_eq!(lines.len(), 2, "each of the two goes on its own line");
    }
}
