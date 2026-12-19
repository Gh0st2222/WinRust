//! rust-explorer: open, new, rename, paste, properties and ZIP handling.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// Our own tools installed by the launcher (photoview): the exe in Program Files, None when not installed.
pub(super) fn tool(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(env::var_os("ProgramFiles")?).join(name).join(format!("{name}.exe"));
    p.is_file().then_some(p)
}

/// Same list as photoview's EXTS.
/// Windows' "single-click to open an item" folder option (#139): a click opens, a click on empty space goes up.
pub(super) fn single_click() -> bool {
    let mut f: SHELLFLAGSTATE = unsafe { std::mem::zeroed() };
    unsafe { SHGetSettings(&mut f, SSF_DOUBLECLICKINWEBVIEW) };
    f._bitfield & 0x20 == 0 // fDoubleClickInWebView, the 6th flag
}

pub(super) fn is_pic(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"].contains(&e.to_ascii_lowercase().as_str()))
}

pub(super) fn properties(path: &PathBuf) {
    let (f, v) = (w(&path.to_string_lossy()), w("properties"));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = 0x0C; // SEE_MASK_INVOKEIDLIST
    sei.lpVerb = v.as_ptr(); sei.lpFile = f.as_ptr(); sei.nShow = SW_SHOW;
    unsafe { ShellExecuteExW(&mut sei) };
}

/// New folder / new empty file with a free name ("New folder", "New folder (2)", ...); returns the name it got.
pub(super) fn new_entry(dir: &PathBuf, base: &str, folder: bool) -> Option<String> {
    if zipx::split_zip(dir).is_some() { return None; }
    let (stem, ext) = match base.rsplit_once('.') { Some((s, e)) if !folder => (s.to_string(), format!(".{e}")), _ => (base.to_string(), String::new()) };
    let path = (1..).map(|n| dir.join(if n == 1 { base.to_string() } else { format!("{stem} ({n}){ext}") })).find(|p| !p.exists());
    let p = path?;
    if folder { fs::create_dir(&p) } else { fs::File::create(&p).map(drop) }.ok()?;
    record_created(&p, folder);
    p.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// After the reload that shows it: selects the new entry `name` and opens the name box on it, as Explorer does.
pub(super) fn rename_new(name: Option<String>) {
    let Some(name) = name else { return };
    select_row(&name);
    let (list, i) = ST.with_borrow(|st| (st.list, st.rows.iter().position(|r| r.name.eq_ignore_ascii_case(&name))));
    if let Some(i) = i { unsafe { SetFocus(list); } put(list, LVM_EDITLABELW, i, 0); }
}

// A same-drive move can merge two trees one file at a time. Keep the shell's conflict
// dialogs and undo, but never wait for PerformOperations in the browser's message loop.
struct ShellMove {
    worker: std::thread::JoinHandle<Result<bool, String>>,
    clipboard: u32,
    dest: PathBuf,
    close: bool,
}

thread_local! {
    static MOVING: RefCell<Option<ShellMove>> = const { RefCell::new(None) };
}

pub(super) const MOVE_TIMER: usize = 12;

fn clipboard_sequence() -> u32 {
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

fn folder_merge(paths: &[PathBuf], dir: &Path) -> bool {
    dir.is_absolute() && paths.iter().all(|p| p.is_absolute() && jobs::same_volume(p, dir))
        && paths.iter().any(|p| p.file_name().is_some_and(|name| dir.join(name).is_dir()))
}

fn start_move(h: HWND, paths: Vec<PathBuf>, dest: PathBuf, clipboard: u32) {
    // Install the completion check before starting. A full message queue cannot lose
    // the result, and the UI owns the handle until the worker has left its apartment.
    if unsafe { SetTimer(h, MOVE_TIMER, 50, None) } == 0 {
        return warn(h, &std::io::Error::last_os_error().to_string());
    }
    let owner = h as isize;
    let to = dest.clone();
    let worker = std::thread::Builder::new().spawn(move || {
        use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
        unsafe { OleInitialize(None) }.map_err(|e| e.to_string())?;
        let result = sh::fileop(owner as _, sh::Op::Move, &paths, &to);
        unsafe { OleUninitialize() };
        match result {
            sh::Outcome::Done => Ok(true),
            sh::Outcome::Cancelled => Ok(false),
            sh::Outcome::Failed(e) => Err(e),
        }
    });
    match worker {
        Ok(worker) => MOVING.set(Some(ShellMove { worker, clipboard, dest, close: false })),
        Err(e) => {
            unsafe { KillTimer(h, MOVE_TIMER) };
            warn(h, &e.to_string());
        }
    }
}

/// Closing the last window must not tear down a partial move or its dialog owner.
pub(super) fn defer_move_close() -> bool {
    MOVING.with_borrow_mut(|m| m.as_mut().is_some_and(|job| { job.close = true; true }))
}

fn clear_cut(completed: bool, original: u32, current: u32) -> bool {
    completed && original != 0 && original == current
}

pub(super) fn finish_move(h: HWND) {
    let Some(job) = MOVING.with_borrow_mut(|m| m.take_if(|job| job.worker.is_finished())) else { return };
    unsafe { KillTimer(h, MOVE_TIMER) };
    match job.worker.join() {
        Ok(Ok(done)) => {
            // A merged tree has no unambiguous inverse. Keep the undo stack on the UI thread.
            if done { record_unsupported(); }
            if clear_cut(done, job.clipboard, clipboard_sequence()) { sh::clip_clear(); }
        }
        Ok(Err(e)) => { record_unsupported(); warn(h, &e); }
        Err(_) => record_unsupported(),
    }
    if job.close { unsafe { PostMessageW(h, WM_CLOSE, 0, 0) }; }
    else if cur_dir() == job.dest { reload(h); }
}

/// Pastes that arrived while a job was running: one job at a time (see `paste`).
struct Queued { paths: Vec<PathBuf>, dir: PathBuf, cut: bool }

thread_local! {
    static QUEUED: RefCell<Vec<Queued>> = const { RefCell::new(Vec::new()) };
}

/// Our own copier can take `paths` into `dir` directly: no name clash other than the items themselves, and writable.
fn direct_copy(paths: &[PathBuf], dir: &PathBuf, cut: bool) -> bool {
    !(cut && paths.iter().all(|p| jobs::same_volume(p, dir))) && jobs::can_fast_copy(paths, dir) && !jobs::clashes(paths, dir) && jobs::writable(dir)
}

/// Pastes what is on the system clipboard (files copied or cut here or in any other file manager).
/// Copies and moves to another drive run in our own copier (jobs.rs: parallel on SSDs, unbuffered for big files); moves on the
/// same drive (rename or merge), shell items, and folders that need elevation go through the shell.
pub(super) fn paste(h: HWND, dir: &PathBuf) {
    if zipx::split_zip(dir).is_some() { return; } // an archive is read-only here
    let clipboard = clipboard_sequence();
    if MOVING.with_borrow(|m| m.as_ref().is_some_and(|job| job.clipboard == clipboard)) { return; }
    // shortcut: "cut" on a phone pastes as a copy, the originals stay
    let Some((paths, cut)) = sh::clip_get() else {
        match sh::paste_items(h, dir) {
            sh::Outcome::Done => record_unsupported(), // shell items / virtual files: no paths to undo
            sh::Outcome::Cancelled => {}
            sh::Outcome::Failed(e) => warn(h, &e),
        }
        return;
    };
    // A plain rename finishes faster on the calling thread. Only a taken folder
    // name can turn this local move into a recursive shell merge.
    if cut && folder_merge(&paths, dir) {
        if MOVING.with_borrow(Option::is_none) { start_move(h, paths, dir.clone(), clipboard); }
        return;
    }
    // a name taken by another file in `dir` goes to the shell, which asks what to do with it; our copier would only rename (#433).
    // A copy into the folder the file is already in is not a clash: our copier makes "name (2)" instead of the shell's
    // "source and destination names are the same" box.
    let fast = direct_copy(&paths, dir, cut);
    if fast && !jobs::busy() {
        jobs::copy(h as isize, paths, dir.clone(), cut);
    } else if fast {
        // One job runs at a time: hold this paste until the running one finishes. Falling through to the shell would
        // start a second copy of the same folder onto itself — "the destination folder is the same as the source folder".
        QUEUED.with_borrow_mut(|q| q.push(Queued { paths, dir: dir.clone(), cut }));
    } else {
        shell_paste(h, cut, &paths, dir);
    }
    if cut { sh::clip_clear(); }
}

/// Starts pastes held while another job was running (see `paste`); called when a job finishes.
pub(super) fn drain_queued(h: HWND) {
    if jobs::busy() { return; }
    while let Some(Queued { paths, dir, cut }) = QUEUED.with_borrow_mut(|q| (!q.is_empty()).then(|| q.remove(0))) {
        // The disk may have changed while it waited (a name appeared, a source went away): judge it again as a fresh paste.
        if direct_copy(&paths, &dir, cut) {
            if jobs::copy(h as isize, paths, dir, cut) { return; }
        } else {
            shell_paste(h, cut, &paths, &dir);
            if jobs::busy() { return; }
        }
    }
}


/// True while the window shows the inside of a .zip: read-only, its rows are no files on disk.
pub(super) fn in_zip() -> bool { zipx::split_zip(&cur_dir()).is_some() }

pub(super) fn warn(h: HWND, text: &str) {
    unsafe { MessageBoxW(h, w(text).as_ptr(), w("WinRust Explorer").as_ptr(), MB_ICONWARNING) };
}

/// (archive, archive paths) when every one of `paths` is something inside one and the same .zip.
pub(super) fn zip_names(paths: &[PathBuf]) -> Option<(PathBuf, Vec<String>)> {
    let mut arc = None;
    let mut names = vec![];
    for p in paths {
        let (a, inner) = zipx::split_zip(p).filter(|(_, i)| !i.is_empty())?;
        if arc.get_or_insert_with(|| a.clone()) != &a { return None; }
        names.push(inner);
    }
    Some((arc?, names))
}

/// Things from an archive as real files in a temp folder: the clipboard, drag and "open with" need files on disk. One path per name.
/// Folders of earlier days are cleaned up here.
pub(super) fn materialize(arc: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let root = env::temp_dir().join("WinRust-zip");
    for e in fs::read_dir(&root).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > std::time::Duration::from_secs(86_400)) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let out = root.join(format!("{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
    zipx::extract_some(arc, names, &out)?;
    Ok(names.iter().map(|n| out.join(n.rsplit('/').next().unwrap_or(n))).collect())
}

/// `paths` as files on disk: unchanged, or taken out of the archive they are in first.
pub(super) fn real_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    match zip_names(paths) {
        Some((arc, names)) => materialize(&arc, &names),
        None => Ok(paths.to_vec()),
    }
}

/// Enter / double click on a row.
pub(super) unsafe fn activate(h: HWND, p: PathBuf, is_dir: bool) {
    // a file inside a zip: a real copy in the temp folder first
    let p = match zip_names(std::slice::from_ref(&p)) {
        Some((arc, names)) if !is_dir => match materialize(&arc, &names) {
            Ok(mut v) => v.remove(0),
            Err(e) => return warn(h, &e),
        },
        _ => p,
    };
    let zip = !is_dir && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && p.is_file();
    if is_bin(&p) { let _ = std::process::Command::new(env::current_exe().unwrap_or_default()).arg("--bin").spawn(); }
    else if (is_dir || zip) && desk() { let _ = std::process::Command::new(env::current_exe().unwrap_or_default()).arg(p).spawn(); }
    else if is_dir { load(h, p) }
    else if sh::is_portable(&p) { let _ = sh::open_portable(h, &p); } // a file on a phone: the shell copies it out and opens it
    else if zip { load(h, p) } // a zip opens like a folder (on the desktop: in its own window, above, #738); "Extract here" is in its menu
    else if let Some(exe) = tool("photoview").filter(|_| is_pic(&p)) { let _ = std::process::Command::new(exe).arg(&p).spawn(); }
    else {
        // On a worker: a handler can hold the call a long time (Media Player's "play" verb starts its COM
        // server, a phone or a slow network file), and the window's messages (right click, keys) must keep
        // running meanwhile. "open" first: on Media Player's file types the default verb is "play", a COM
        // delegate that hands the file over through COM. Our Player only gets the file as the argument of
        // "open", so the default verb opened an empty Player and left the menu loop stuck.
        let hw = h as usize; // HWND is not Send
        let path = p;
        std::thread::spawn(move || unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            // like Explorer: the program starts in the file's folder (games look for files next to it)
            let (file, dir) = (w(&path.to_string_lossy()), path.parent().map(|d| w(&d.to_string_lossy())));
            let dir_ptr = dir.as_ref().map_or(ptr::null(), |d| d.as_ptr());
            let r = ShellExecuteW(hw as HWND, w("open").as_ptr(), file.as_ptr(), ptr::null(), dir_ptr, SW_SHOWNORMAL);
            if (r as isize) <= 32 {
                // a type that has no "open" verb keeps the default one
                ShellExecuteW(hw as HWND, ptr::null(), file.as_ptr(), ptr::null(), dir_ptr, SW_SHOWNORMAL);
            }
            // an unassociated file makes Windows show its "How do you want to open this file?" chooser, which lands partly off
            // screen without Explorer as the shell (#191): pull it back in, as the context menu's own dialogs already are
            sh::keep_on_screen(sh::top_windows());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_folder_name_routes_a_local_move_to_the_worker() {
        let dest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut from = vec![dest.join(r"level\Cargo.toml")]; // existing file, no folder merge
        assert!(!folder_merge(&from, dest));
        from.push(dest.join(r"level\src")); // the destination already has a src folder
        assert!(folder_merge(&from, dest));
        assert!(!folder_merge(&from, Path::new(r"Portable devices\phone")));
        assert!(!folder_merge(&[], dest));
        from.push(PathBuf::from(r"\\server\share\other"));
        assert!(!folder_merge(&from, dest));
    }

    #[test]
    fn cancelled_or_superseded_cut_stays_on_clipboard() {
        assert!(clear_cut(true, 10, 10));
        assert!(!clear_cut(false, 10, 10));
        assert!(!clear_cut(true, 10, 11));
        assert!(!clear_cut(true, 0, 0));
    }
}
