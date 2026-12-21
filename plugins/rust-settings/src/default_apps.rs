//! rust-settings: the Default apps page. Windows lets only the user change a default, so this page reads the current
//! handlers (UserChoiceLatest/UserChoice for each extension, and the Image File Execution Options redirects of wintools)
//! and opens Windows Settings on the app's own page, where one click makes it the default.

use super::*;
use winrust_common::assoc::{PV_APP, PV_EXTS, PV_PROG, WT_REPLACES, WT_TYPES};

fn program_files() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into()))
}

/// wintools.exe provides WinRust Notepad, WinRust Player and the redirects of Windows' own programs.
fn wintools_installed() -> bool {
    program_files().join(r"wintools\wintools.exe").is_file()
}

fn photoview_installed() -> bool {
    program_files().join(r"photoview\photoview.exe").is_file()
}

/// The ProgId the user picked for a type: UserChoiceLatest on newer Windows 11, else UserChoice.
fn choice(ext: &str) -> Option<String> {
    let base = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}");
    sys::string(HKEY_CURRENT_USER, &format!(r"{base}\UserChoiceLatest"), "ProgId").or_else(|| sys::string(HKEY_CURRENT_USER, &format!(r"{base}\UserChoice"), "ProgId"))
}

/// The Debugger value of a program, redirected or not, through Image File Execution Options.
fn debugger(exe: &str) -> Option<String> {
    sys::string(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{exe}"), "Debugger")
}

/// The user's handler for `ext` is `prog`.
fn is_ours(prog: &str, choice: Option<&str>) -> bool {
    choice.is_some_and(|p| p.eq_ignore_ascii_case(prog))
}

/// The Debugger sends `exe` to wintools.
fn redirected(dbg: Option<&str>) -> bool {
    dbg.is_some_and(|d| d.to_ascii_lowercase().contains("wintools.exe"))
}

/// "Default", "Default for 4 of 6", "Other app" or "Not installed".
fn status_text(installed: bool, ours: usize, total: usize) -> String {
    if !installed {
        return t!("Не установлено", "Not installed", ja: "未インストール", pt: "Não instalado", zh: "未安装", es: "No instalado", de: "Nicht installiert", fr: "Non installé", tr: "Yüklenmedi", tw: "尚未安裝", ko: "설치되지 않음").into();
    }
    if ours == total {
        return t!("По умолчанию", "Default", ja: "既定", pt: "Padrão", zh: "默认", es: "Predeterminada", de: "Standard", fr: "Par défaut", tr: "Varsayılan", tw: "預設", ko: "기본값").into();
    }
    if ours == 0 {
        return t!("Другая программа", "Other app", ja: "別のアプリ", pt: "Outro aplicativo", zh: "其他应用", es: "Otra aplicación", de: "Andere App", fr: "Autre application", tr: "Başka uygulama", tw: "其他應用程式", ko: "다른 앱").into();
    }
    tf!("По умолчанию: {} из {}", "Default for {} of {}", ja: "既定: {} / {}", pt: "Padrão para {} de {}", zh: "已默认 {} / {} 项", es: "Predeterminada para {} de {}", de: "Standard für {} von {}", fr: "Par défaut pour {} sur {}", tr: "{} / {} için varsayılan", tw: "預設：{} / {} 項", ko: "{} / {}개 기본값", ours, total)
}

/// The display name of a handler; its registered name stays the same in every language.
fn app_label(app: &str) -> String {
    match app {
        "WinRust Notepad" => t!("Блокнот WinRust", "WinRust Notepad", ja: "WinRust メモ帳", pt: "WinRust Bloco de Notas", zh: "WinRust 记事本", es: "WinRust Bloc de notas", de: "WinRust Editor", fr: "WinRust Bloc-notes", tr: "WinRust Not Defteri", tw: "WinRust 記事本", ko: "WinRust 메모장").into(),
        "WinRust Player" => t!("Плеер WinRust", "WinRust Player", ja: "WinRust プレーヤー", pt: "WinRust Reprodutor de Mídia", zh: "WinRust 媒体播放器", es: "WinRust Reproductor multimedia", de: "WinRust Medienwiedergabe", fr: "WinRust Lecteur multimédia", tr: "WinRust Medya Oynatıcı", tw: "WinRust 媒體播放器", ko: "WinRust 미디어 플레이어").into(),
        "WinRust Photo Viewer" => t!("Просмотр фотографий WinRust", "WinRust Photo Viewer", ja: "WinRust フォト ビューアー", pt: "WinRust Visualizador de Fotos", zh: "WinRust 照片查看器", es: "WinRust Visor de fotos", de: "WinRust Fotoanzeige", fr: "WinRust Visionneuse de photos", tr: "WinRust Fotoğraf Görüntüleyici", tw: "WinRust 相片檢視器", ko: "WinRust 사진 뷰어").into(),
        other => other.to_string(),
    }
}

/// Opens Windows Settings on the app's Default apps page. Direct: common::settings::open swaps rust-explorer's desktop
/// for Explorer, and security::open_uri only lets Defender links through.
pub(super) unsafe fn open(hwnd: HWND, app: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let (op, uri) = (wide("open"), wide(&winrust_common::settings::default_apps_uri(app)));
    unsafe { ShellExecuteW(hwnd, op.as_ptr(), uri.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// Every handler goes to the group it needs: needing setup first, then not installed, then already done.
pub(super) fn rows() -> Vec<Row> {
    let wt = wintools_installed();
    let (mut todo, mut missing, mut good): (Vec<Row>, Vec<Row>, Vec<Row>) = (vec![], vec![], vec![]);
    let mut add = |label: String, status: String, done: bool, installed: bool, app: Option<&'static str>| {
        if !installed {
            missing.push(Row::State(label, status, Tone::Off));
        } else if done {
            good.push(match app {
                Some(a) => Row::Item(label, status, Cmd::DefaultApps(a.to_string(), true)),
                None => Row::State(label, status, Tone::Good),
            });
        } else {
            todo.push(match app {
                Some(a) => Row::Item(label, status, Cmd::DefaultApps(a.to_string(), false)),
                None => Row::State(label, status, Tone::Todo),
            });
        }
    };
    for (prog, app, _tool, _what, exts) in WT_TYPES {
        let ours = exts.iter().filter(|e| is_ours(prog, choice(e).as_deref())).count();
        add(app_label(app), status_text(wt, ours, exts.len()), ours == exts.len(), wt, Some(app));
    }
    let pv = photoview_installed();
    let ours = PV_EXTS.iter().filter(|e| is_ours(PV_PROG, choice(e).as_deref())).count();
    add(app_label(PV_APP), status_text(pv, ours, PV_EXTS.len()), ours == PV_EXTS.len(), pv, Some(PV_APP));
    for exe in WT_REPLACES {
        let done = redirected(debugger(exe).as_deref());
        add(exe.to_string(), status_text(wt, done as usize, 1), done, wt, None);
    }
    let mut rows = vec![
        Row::Header(t!("Нажмите на строку, чтобы открыть её в параметрах Windows.", "Click a row to open it in Windows Settings.", ja: "行をクリックすると Windows の設定で開きます。", pt: "Clique em uma linha para abri-la nas Configurações do Windows.", zh: "点击一行可在 Windows 设置中打开。", es: "Haz clic en una fila para abrirla en Configuración de Windows.", de: "Klicke auf eine Zeile, um sie in den Windows-Einstellungen zu öffnen.", fr: "Cliquez sur une ligne pour l’ouvrir dans les paramètres Windows.", tr: "Bir satıra tıklayarak Windows Ayarları'nda aç.", tw: "按一下某列即可在 Windows 設定中開啟。", ko: "행을 클릭하면 Windows 설정에서 열립니다.").into()),
        Row::Header(t!("В списке приложений выбирайте wintools.exe для каждого типа файлов.", "In the app list, pick wintools.exe for every file type.", ja: "アプリの一覧では、すべてのファイルの種類で wintools.exe を選んでください。", pt: "Na lista de aplicativos, escolha wintools.exe para cada tipo de arquivo.", zh: "在应用列表中，请为每种文件类型选择 wintools.exe。", es: "En la lista de aplicaciones, elige wintools.exe para cada tipo de archivo.", de: "Wähle in der App-Liste für jeden Dateityp wintools.exe.", fr: "Dans la liste des applications, choisissez wintools.exe pour chaque type de fichier.", tr: "Uygulama listesinde her dosya türü için wintools.exe seç.", tw: "在應用程式清單中，請為每種檔案類型選擇 wintools.exe。", ko: "앱 목록에서 모든 파일 형식에 wintools.exe를 선택하세요.").into()),
    ];
    if !todo.is_empty() {
        rows.push(Row::Header(tf!("Требуется настроить: {}", "Needs setup: {}", ja: "要設定: {}", pt: "Precisa de configuração: {}", zh: "需要设置：{}", es: "Falta configurar: {}", de: "Einrichtung nötig: {}", fr: "À configurer\u{00a0}: {}", tr: "Ayarlanması gereken: {}", tw: "需要設定：{}", ko: "설정 필요: {}", todo.len())));
        rows.extend(todo);
    }
    if !missing.is_empty() {
        rows.push(Row::Header(tf!("Не установлено: {}", "Not installed: {}", ja: "未インストール: {}", pt: "Não instalados: {}", zh: "未安装：{}", es: "No instalados: {}", de: "Nicht installiert: {}", fr: "Non installés\u{00a0}: {}", tr: "Yüklenmeyenler: {}", tw: "尚未安裝：{}", ko: "설치되지 않음: {}", missing.len())));
        rows.extend(missing);
    }
    if !good.is_empty() {
        rows.push(Row::Header(tf!("Уже настроено: {}", "Set up: {}", ja: "設定済み: {}", pt: "Configurados: {}", zh: "已设置：{}", es: "Configurados: {}", de: "Eingerichtet: {}", fr: "Configurés\u{00a0}: {}", tr: "Ayarlanmış: {}", tw: "已設定：{}", ko: "설정됨: {}", good.len())));
        rows.extend(good);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_matches_our_progid_in_any_case() {
        assert!(is_ours("WinRustText", Some("WinRustText")));
        assert!(is_ours("WinRustText", Some("winrusttext")));
        assert!(!is_ours("WinRustText", Some("AppX4ztfk9wxr86nxmzzq47px0nh0e58b8fw")));
        assert!(!is_ours("WinRustText", None));
    }

    #[test]
    fn debugger_counts_as_wintools_only_when_it_names_our_exe() {
        assert!(redirected(Some("\"C:\\Program Files\\wintools\\wintools.exe\"")));
        assert!(redirected(Some("\"C:\\Program Files\\wintools\\WINTOOLS.EXE\"")));
        assert!(!redirected(Some("\"C:\\Program Files\\other\\other.exe\"")));
        assert!(!redirected(None));
    }

    #[test]
    fn status_names_whether_our_app_is_the_default() {
        let partial = status_text(true, 4, 6);
        assert!(partial.contains('4') && partial.contains('6'));
        assert_eq!(status_text(true, 6, 6), status_text(true, 1, 1)); // all types are ours
        assert_eq!(status_text(true, 0, 6), status_text(true, 0, 1)); // another app holds every type
        assert_eq!(status_text(false, 0, 6), status_text(false, 3, 6)); // not installed hides the count
        assert_ne!(status_text(true, 6, 6), status_text(true, 0, 6));
        assert_ne!(status_text(true, 6, 6), status_text(false, 6, 6));
        assert_ne!(partial, status_text(true, 6, 6));
    }
}
