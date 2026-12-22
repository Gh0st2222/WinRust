//! Read-only Restart Manager lookup. Only a confirmed, revalidated application
//! window can receive WM_CLOSE. No handles with process termination rights.
use std::{
    fs, os::windows::{ffi::OsStrExt, fs::MetadataExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}},
    path::Path, ptr, sync::{Mutex, mpsc}, time::Instant,
};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME, HANDLE, HWND, WAIT_TIMEOUT},
    Security::{GetLengthSid, IsValidSid, SECURITY_MAX_SID_SIZE, TOKEN_USER, TokenUser, TokenSessionId, GetTokenInformation, IsWellKnownSid, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenElevation, TokenIntegrityLevel, WinMediumLabelSid},
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    System::{RestartManager::*, Threading::{GetCurrentProcess, GetProcessId, GetProcessTimes, IsProcessCritical, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject}},
    UI::WindowsAndMessaging::*,
};
use winrust_common::window_list;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub pid: u32,
    /// Raw creation FILETIME, not rounded to seconds.
    pub born: u64,
}

#[derive(PartialEq, Eq)]
struct Account {
    session: u32,
    sid: Vec<u8>,
}

// TokenUser's SID points into the buffer returned by Windows. Copy its bytes before moving the buffer.
#[repr(C)]
struct UserBuffer {
    user: TOKEN_USER,
    storage: [u8; SECURITY_MAX_SID_SIZE as usize],
}

fn account(process: HANDLE) -> Option<Account> {
    unsafe {
        let mut token = ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 { return None; }
        let token = OwnedHandle::from_raw_handle(token);
        let (mut session, mut len) = (0u32, 0u32);
        let n = size_of::<u32>() as u32;
        if GetTokenInformation(token.as_raw_handle(), TokenSessionId, (&raw mut session).cast(), n, &mut len) == 0 || len != n {
            return None;
        }
        let mut buf = UserBuffer { user: TOKEN_USER::default(), storage: [0; SECURITY_MAX_SID_SIZE as usize] };
        if GetTokenInformation(token.as_raw_handle(), TokenUser, (&raw mut buf).cast(), size_of::<UserBuffer>() as u32, &mut len) == 0 {
            return None;
        }
        let sid = buf.user.User.Sid;
        if sid.is_null() || IsValidSid(sid) == 0 { return None; }
        let bytes = GetLengthSid(sid);
        if bytes == 0 || bytes > SECURITY_MAX_SID_SIZE { return None; }
        Some(Account { session, sid: std::slice::from_raw_parts(sid.cast::<u8>(), bytes as usize).to_vec() })
    }
}

fn open_identity(pid: u32) -> Option<(Identity, OwnedHandle)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() { return None; }
        let handle = OwnedHandle::from_raw_handle(h);
        let (mut created, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetProcessId(h) != pid || GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user) == 0 {
            return None;
        }
        let born = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        Some((Identity { pid, born }, handle))
    }
}

impl Identity {
    /// Keep a window owner's identity pinned while acting on a Restart Manager result.
    /// No terminate access. A reused PID, another account or another session is ineligible.
    pub fn user_process(self) -> Option<OwnedHandle> {
        let (id, handle) = open_identity(self.pid)?;
        let h = handle.as_raw_handle();
        if self != id || self.born == 0 || account(h)? != account(unsafe { GetCurrentProcess() })? { return None; }
        (unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT).then_some(handle)
    }

}


#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Owner {
    pub name: String,
    pub id: Identity,
    window: isize,
    pub can_close: bool,
}

fn main_window(h: HWND, pid: u32) -> bool {
    let mut current = 0;
    unsafe {
        if GetWindowThreadProcessId(h, &mut current) == 0 || current != pid || IsWindowVisible(h) == 0 { return false; }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        window_list::app_style(ex) && ex & WS_EX_NOACTIVATE == 0
            && window_list::owner_allows(!GetWindow(h, GW_OWNER).is_null(), ex)
            && window_list::listed(GetWindowTextLengthW(h) > 0, ex, GetWindowLongW(h, GWL_STYLE) as u32)
    }
}

fn find_window(pid: u32) -> isize {
    unsafe extern "system" fn visit(h: HWND, data: isize) -> i32 {
        let (pid, found) = unsafe { &mut *(data as *mut (u32, isize)) };
        if !main_window(h, *pid) { return 1; }
        *found = h as isize;
        0
    }
    let mut target = (pid, 0isize);
    unsafe { EnumWindows(Some(visit), (&raw mut target) as isize); }
    target.1
}

fn ordinary(process: &OwnedHandle) -> bool {
    unsafe {
        let h = process.as_raw_handle();
        let mut critical = 0;
        let mut token = ptr::null_mut();
        if IsProcessCritical(h, &mut critical) == 0 || critical != 0 || OpenProcessToken(h, TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = OwnedHandle::from_raw_handle(token);
        let (mut elevated, mut used) = (0u32, 0u32);
        let mut label = [0usize; 32];
        GetTokenInformation(token.as_raw_handle(), TokenElevation, (&raw mut elevated).cast(), 4, &mut used) != 0 && elevated == 0
            && GetTokenInformation(token.as_raw_handle(), TokenIntegrityLevel, label.as_mut_ptr().cast(), size_of_val(&label) as u32, &mut used) != 0
            && IsWellKnownSid((*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid, WinMediumLabelSid) != 0
    }
}

fn can_target(pid: u32, kind: RM_APP_TYPE) -> bool {
    pid != 0 && pid != std::process::id() && (kind == RmMainWindow || kind == RmOtherWindow)
}

impl Owner {
    #[cfg(test)]
    pub(crate) fn sample() -> Self {
        Self { name: String::from("Editor"), id: Identity { pid: 0, born: 0 }, window: 1, can_close: true }
    }

    fn from_info(info: &RM_PROCESS_INFO) -> Self {
        let ticks = info.Process.ProcessStartTime;
        let id = Identity {
            pid: info.Process.dwProcessId,
            born: (u64::from(ticks.dwHighDateTime) << 32) | u64::from(ticks.dwLowDateTime),
        };
        let name = String::from_utf16_lossy(info.strAppName.split(|&v| v == 0).next().unwrap_or_default());
        let mut result = Self { name, id, window: 0, can_close: false };
        if !can_target(id.pid, info.ApplicationType) { return result; }
        if let Some(process) = id.user_process() {
            result.window = find_window(id.pid);
            result.can_close = result.window != 0 && ordinary(&process);
        }
        result
    }

    pub fn has_window(&self) -> bool { self.window != 0 }

    pub fn switch_to(&self) -> bool {
        let Some(_process) = self.id.user_process() else { return false };
        let h = self.window as HWND;
        if !main_window(h, self.id.pid) { return false; }
        unsafe {
            if IsIconic(h) != 0 { ShowWindowAsync(h, SW_RESTORE); }
            SetForegroundWindow(h) != 0
        }
    }

    /// Called only after the second click. Never retarget a replacement window.
    pub fn request_close(&self) -> bool {
        if !self.can_close || self.id.pid == std::process::id() { return false; }
        let Some(process) = self.id.user_process() else { return false };
        let h = self.window as HWND;
        ordinary(&process) && main_window(h, self.id.pid) && unsafe { PostMessageW(h, WM_CLOSE, 0, 0) != 0 }
    }
}

// RM accepts files, not directories. Keep folder lookups short and never follow junctions.
fn resources(path: &Path, files: &mut Vec<Vec<u16>>, deadline: Instant) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return; }
    if meta.is_dir() {
        let Ok(entries) = fs::read_dir(path) else { return };
        for entry in entries.flatten() {
            if files.len() >= 512 || Instant::now() >= deadline { break; }
            resources(&entry.path(), files, deadline);
        }
    } else {
        files.push(path.as_os_str().encode_wide().chain([0]).collect());
    }
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) { unsafe { RmEndSession(self.0); } }
}

fn query(path: &Path, deadline: Instant) -> Vec<Owner> {
    let mut files = Vec::new();
    resources(path, &mut files, deadline);
    if files.is_empty() || Instant::now() >= deadline { return Vec::new(); }
    let paths: Vec<_> = files.iter().map(|file| file.as_ptr()).collect();
    let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
    let mut handle = 0;
    unsafe {
        if RmStartSession(&mut handle, 0, key.as_mut_ptr()) != ERROR_SUCCESS { return Vec::new(); }
        let _session = Session(handle);
        if Instant::now() >= deadline || RmRegisterResources(handle, paths.len() as u32, paths.as_ptr(), 0, ptr::null(), 0, ptr::null()) != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut infos = vec![RM_PROCESS_INFO::default(); 8];
        while Instant::now() < deadline {
            let (mut needed, mut count, mut reasons) = (0, infos.len() as u32, 0);
            match RmGetList(handle, &mut needed, &mut count, infos.as_mut_ptr(), &mut reasons) {
                ERROR_MORE_DATA if needed as usize > infos.len() => infos.resize(needed as usize, RM_PROCESS_INFO::default()),
                ERROR_SUCCESS => {
                    infos.truncate(count as usize);
                    infos.sort_by_key(|info| info.Process.dwProcessId);
                    infos.dedup_by_key(|info| info.Process.dwProcessId);
                    return infos.iter().take_while(|_| Instant::now() < deadline).map(Owner::from_info).collect();
                }
                _ => break,
            }
        }
    }
    Vec::new()
}

pub(super) fn lookup(path: &Path, deadline: Instant) -> mpsc::Receiver<Vec<Owner>> {
    // A system call itself cannot be interrupted. Drop late answers and never stack blocked sessions.
    static ACTIVE: Mutex<()> = Mutex::new(());
    let (tx, rx) = mpsc::channel();
    let path = path.to_owned();
    let _ = std::thread::Builder::new().spawn(move || {
        let Ok(_busy) = ACTIVE.try_lock() else { return };
        let owners = query(&path, deadline);
        if Instant::now() < deadline { let _ = tx.send(owners); }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_target_self_services_or_the_system_shell() {
        let other = std::process::id() + 1;
        assert!(can_target(other, RmMainWindow));
        assert!(!can_target(std::process::id(), RmMainWindow));
        for kind in [RmService, RmCritical, RmExplorer, RmUnknownApp, RmConsole] {
            assert!(!can_target(other, kind));
        }
    }

    #[test]
    fn verify_creation_time_even_if_the_pid_and_user_still_match() {
        let (id, _handle) = open_identity(std::process::id()).unwrap();
        assert!(id.user_process().is_some());
        assert!(Identity { born: id.born + 1, ..id }.user_process().is_none());
    }
}
