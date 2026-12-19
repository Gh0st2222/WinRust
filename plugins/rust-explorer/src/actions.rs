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

/// "New" as the menus show it.
pub(super) fn new_label() -> &'static str { t!("Создать", "New", ja: "新規作成", pt: "Novo", zh: "新建", es: "Nuevo", de: "Neu", fr: "Nouveau", tr: "Yeni", tw: "新增", ko: "새로 만들기") }

/// The menu entry that makes a folder.
pub(super) fn new_folder_label() -> &'static str { t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹", es: "Nueva carpeta", de: "Neuer Ordner", fr: "Nouveau dossier", tr: "Yeni klasör", tw: "新增資料夾", ko: "새 폴더") }

/// The menu entry that makes a text document.
pub(super) fn new_text_label() -> &'static str { t!("Новый текстовый файл", "New text file", ja: "新しいテキスト ドキュメント", pt: "Novo arquivo de texto", zh: "新建文本文件", es: "Nuevo archivo de texto", de: "Neue Textdatei", fr: "Nouveau fichier texte", tr: "Yeni metin dosyası", tw: "新增文字檔", ko: "새 텍스트 파일") }

/// The name a new text document gets on disk.
pub(super) fn new_text_name() -> &'static str { t!("Новый текстовый документ.txt", "New text document.txt", ja: "新しいテキスト ドキュメント.txt", pt: "Novo documento de texto.txt", zh: "新建文本文档.txt", es: "Nuevo documento de texto.txt", de: "Neues Textdokument.txt", fr: "Nouveau document texte.txt", tr: "Yeni metin belgesi.txt", tw: "新增文字文件.txt", ko: "새 텍스트 문서.txt") }

/// True when the current view can get new items: a real folder (not This PC, an archive, a phone or the Recycle Bin) and not search results.
pub(super) fn can_create(dir: &Path) -> bool {
    !ui::searching() && !this_pc(dir) && !is_bin(dir) && zipx::split_zip(dir).is_none() && !sh::is_portable(&dir.to_path_buf())
}

/// The name a new item gets on try `n`: "New folder", "New folder (2)", ...; a file keeps its extension.
pub(super) fn new_entry_name(base: &str, folder: bool, n: u32) -> String {
    if n <= 1 { return base.to_string(); }
    let (stem, ext) = match base.rsplit_once('.') { Some((s, e)) if !folder && !s.is_empty() => (s, format!(".{e}")), _ => (base, String::new()) };
    format!("{stem} ({n}){ext}")
}

fn creation_error(dir: &Path, name: &str, e: &std::io::Error) -> String {
    tf!("Не удалось создать «{}» в папке {}: {}", "Couldn't create \"{}\" in {}: {}", ja: "{} を {} に作成できませんでした: {}", pt: "Não foi possível criar \"{}\" em {}: {}", zh: "无法创建“{}”（{}）：{}", es: "No se pudo crear \"{}\" en {}: {}", de: "\"{}\" konnte in {} nicht erstellt werden: {}", fr: "Impossible de créer « {} » dans {} : {}", tr: "\"{}\" {} klasöründe oluşturulamadı: {}", tw: "無法建立「{}」（{}）：{}", ko: "{}을(를) {}에 만들 수 없습니다: {}", name, dir.display(), e)
}

/// New folder / new empty file with a free name ("New folder", "New folder (2)", ...); returns the name it got.
/// An existing item is never opened or truncated: folders are made with mkdir, files with CREATE_NEW, and a name taken
/// since the last try is simply the next number. Failures come back as a text for the user, never as a silent None.
pub(super) fn new_entry(dir: &PathBuf, base: &str, folder: bool) -> Result<String, String> {
    if zipx::split_zip(dir).is_some() {
        return Err(t!("Эта папка находится внутри архива: здесь нельзя создавать файлы и папки", "This folder is inside an archive: new items cannot be created here", ja: "このフォルダーはアーカイブ内にあります: ここでは新しい項目を作成できません", pt: "Esta pasta está dentro de um arquivo: não é possível criar novos itens aqui", zh: "此文件夹位于压缩文件内：无法在此创建新项目", es: "Esta carpeta está dentro de un archivo: no se pueden crear elementos nuevos aquí", de: "Dieser Ordner liegt in einem Archiv: Hier können keine neuen Elemente erstellt werden", fr: "Ce dossier se trouve dans une archive : impossible d’y créer de nouveaux éléments", tr: "Bu klasör bir arşivin içinde: burada yeni öğe oluşturulamaz", tw: "此資料夾位於壓縮檔內：無法在此建立新項目", ko: "이 폴더는 압축 파일 안에 있어 새 항목을 만들 수 없습니다").to_string());
    }
    let mut last = (new_entry_name(base, folder, 1), None);
    for n in 1..=9999u32 {
        let name = new_entry_name(base, folder, n);
        let path = dir.join(&name);
        let made = if folder {
            fs::create_dir(&path)
        } else {
            fs::OpenOptions::new().write(true).create_new(true).open(&path).map(drop)
        };
        match made {
            Ok(()) => {
                record_created(&path);
                return Ok(name);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = (name, Some(e)),
            Err(e) => return Err(creation_error(dir, &name, &e)),
        }
    }
    let e = last.1.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::AlreadyExists, "name not free"));
    Err(creation_error(dir, &last.0, &e))
}

/// Makes a new folder or text document in `dir`, reloads the view and opens the name box on the new row.
/// A failure is shown to the user; nothing changes silently.
pub(super) fn create_entry(h: HWND, dir: &PathBuf, folder: bool) {
    let base = if folder { new_folder_label() } else { new_text_name() };
    match new_entry(dir, base, folder) {
        Ok(name) => {
            reload(h);
            rename_new(Some(name));
        }
        Err(e) => warn(h, &e),
    }
}

/// After the reload that shows it: selects the new entry `name` and opens the name box on it, as Explorer does.
pub(super) fn rename_new(name: Option<String>) {
    let Some(name) = name else { return };
    select_row(&name);
    let (list, i) = ST.with_borrow(|st| (st.list, st.rows.iter().position(|r| r.name.eq_ignore_ascii_case(&name))));
    if let Some(i) = i { unsafe { SetFocus(list); } put(list, LVM_EDITLABELW, i, 0); }
}

/// Pastes what is on the system clipboard (files copied or cut here or in any other file manager).
/// Copies and moves to another drive run in our own copier (jobs.rs: parallel on SSDs, unbuffered for big files); moves on the
/// same drive (a rename), shell items, and folders that need elevation go through the shell.
pub(super) fn paste(h: HWND, dir: &PathBuf) {
    if zipx::split_zip(dir).is_some() { return; } // an archive is read-only here
    // shortcut: "cut" on a phone pastes as a copy, the originals stay
    let Some((paths, cut)) = sh::clip_get() else {
        match sh::paste_items(h, dir) {
            sh::Outcome::Done => record_unsupported(), // shell items / virtual files: no paths to undo
            sh::Outcome::Cancelled => {}
            sh::Outcome::Failed(e) => warn(h, &e),
        }
        return;
    };
    // a name taken by another file in `dir` goes to the shell, which asks what to do with it; our copier would only rename (#433).
    // A copy into the folder the file is already in is not a clash: our copier makes "name (2)" instead of the shell's
    // "source and destination names are the same" box.
    let fast = jobs::can_fast_copy(&paths, dir) && !(cut && paths.iter().all(|p| jobs::same_volume(p, dir))) && !jobs::clashes(&paths, dir) && jobs::writable(dir);
    if fast && !jobs::busy() {
        jobs::copy(h as isize, paths, dir.clone(), cut);
    } else {
        shell_paste(h, cut, &paths, dir);
    }
    if cut { sh::clip_clear(); }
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
        // like Explorer: the exe starts in its own folder (games look for files next to it)
        let dir = p.parent().map(|d| w(&d.to_string_lossy()));
        let before = sh::top_windows();
        unsafe { ShellExecuteW(h, ptr::null(), w(&p.to_string_lossy()).as_ptr(), ptr::null(), dir.as_ref().map_or(ptr::null(), |d| d.as_ptr()), SW_SHOWNORMAL) };
        // an unassociated file makes Windows show its "How do you want to open this file?" chooser, which lands partly off
        // screen without Explorer as the shell (#191): pull it back in, as the context menu's own dialogs already are
        sh::keep_on_screen(before);
    }
}

#[cfg(test)]
mod new_entry_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = env::temp_dir().join(format!("rx-new-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_get_numbers_after_the_first() {
        assert_eq!(new_entry_name("New folder", true, 1), "New folder");
        assert_eq!(new_entry_name("New folder", true, 2), "New folder (2)");
        assert_eq!(new_entry_name("New text document.txt", false, 3), "New text document (3).txt");
        assert_eq!(new_entry_name("v1.2", true, 2), "v1.2 (2)");
    }

    #[test]
    fn creating_skips_taken_names_without_touching_existing_files() {
        let d = temp_dir("taken");
        fs::write(d.join("New text document.txt"), "keep me").unwrap();
        fs::create_dir(d.join("New folder")).unwrap();
        let file = new_entry(&d, "New text document.txt", false).unwrap();
        let folder = new_entry(&d, "New folder", true).unwrap();
        assert_eq!(file, "New text document (2).txt");
        assert_eq!(folder, "New folder (2)");
        assert_eq!(fs::read_to_string(d.join("New text document.txt")).unwrap(), "keep me");
        assert!(d.join(&file).is_file() && fs::metadata(d.join(&file)).unwrap().len() == 0);
        assert!(d.join(&folder).is_dir());
        fs::write(d.join("New text document (2).txt"), "").unwrap();
        assert_eq!(new_entry(&d, "New text document.txt", false).unwrap(), "New text document (3).txt");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_creation_reports_the_reason() {
        let d = temp_dir("fail");
        let gone = d.join("missing");
        let err = new_entry(&gone, "New folder", true).unwrap_err();
        assert!(err.contains("New folder") && err.contains("missing"), "{err}");
        fs::remove_dir_all(&d).unwrap();
    }
}
