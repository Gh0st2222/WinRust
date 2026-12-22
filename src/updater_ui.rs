//! Standalone WinRust Updater GUI (`WinRust.exe --updater`): no tray icon, launched from Start search or Settings.
//! Uses a single clean horizontal progress bar (matching WinRust Setup), friendly error messages (including GitHub
//! rate limits), shared stale-process detection, and a post-update restart picker so users can choose which apps
//! to restart (or restart all) to load the new binaries.
//! Supports `--demo-update` (preview progress & restart without changing disk) and `--apply <ver>` (start right away).
use crate::*;
use i18n::install::{restart_all_stale_components, restart_stale_component, stale_components};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

const UW_W: f32 = 520.0;
const UW_H: f32 = 628.0;
const WM_UPD_DONE: u32 = WM_APP + 20;
const WARN_AMBER: u32 = rgb(240, 173, 78);

const ID_CHECK: usize = 1;
const ID_UPDATE: usize = 2;
const ID_AUTO: usize = 3;
const ID_RESTART_SEL: usize = 4;
const ID_RESTART_ALL: usize = 5;
const ID_NOTIFY: usize = 6;
const ID_ROW_BASE: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowBadge {
    Waiting,
    Updating,
    Updated,
    Restarted,
    Failed,
}

#[derive(Clone, Default)]
struct State {
    #[cfg(debug_assertions)]
    demo: bool,
    busy: bool,
    has_error: bool,
    status: String,
    latest: Option<String>,
    checked: Option<u64>,
    auto_on: bool,
    notify_on: bool,
    // Single clean progress bar (shown while updating or restarting, matching WinRust Setup).
    prog_active: bool,
    prog_label: String,
    prog_pct: u8,
    components: Vec<(&'static str, &'static str)>,
    row_state: HashMap<&'static str, RowBadge>,
    restart_needed: HashSet<&'static str>,
    restart_checked: HashSet<&'static str>,
    hover: Option<usize>,
}

thread_local! {
    static ST: std::cell::RefCell<Option<Arc<Mutex<State>>>> = const { std::cell::RefCell::new(None) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

fn px(v: f32) -> i32 {
    (v * SCALE.get()).round() as i32
}

fn status_box() -> Box4 { [24.0, 74.0, UW_W - 24.0, 114.0] }
fn row_auto() -> Box4 { [24.0, 122.0, UW_W - 24.0, 166.0] }
fn row_notify() -> Box4 { [24.0, 172.0, UW_W - 24.0, 216.0] }
fn list_box(prog_active: bool) -> Box4 {
    let top = if prog_active { 266.0 } else { 250.0 };
    [24.0, top, UW_W - 24.0, UW_H - 72.0]
}
fn row_h() -> f32 { 23.0 }

fn btn_check(restart_mode: bool) -> Box4 {
    if restart_mode {
        [24.0, UW_H - 54.0, 118.0, UW_H - 20.0]
    } else {
        [UW_W - 280.0, UW_H - 54.0, UW_W - 156.0, UW_H - 20.0]
    }
}
fn btn_update() -> Box4 { [UW_W - 144.0, UW_H - 54.0, UW_W - 24.0, UW_H - 20.0] }
fn btn_restart_sel() -> Box4 { [UW_W - 310.0, UW_H - 54.0, UW_W - 148.0, UW_H - 20.0] }
fn btn_restart_all() -> Box4 { [UW_W - 138.0, UW_H - 54.0, UW_W - 24.0, UW_H - 20.0] }

fn row_rect(i: usize, prog_active: bool) -> Box4 {
    let lb = list_box(prog_active);
    let y0 = lb[1] + 6.0 + i as f32 * row_h();
    [lb[0] + 6.0, y0, lb[2] - 6.0, y0 + row_h()]
}

fn max_visible_rows(prog_active: bool) -> usize {
    let lb = list_box(prog_active);
    ((lb[3] - lb[1] - 12.0) / row_h()) as usize
}

fn hit_at(x: i32, y: i32, restart_mode: bool, prog_active: bool, comp_count: usize) -> Option<usize> {
    let s = SCALE.get();
    let lx = x as f32 / s;
    let ly = y as f32 / s;
    let inside = |b: Box4| lx >= b[0] && lx < b[2] && ly >= b[1] && ly < b[3];
    if inside(btn_check(restart_mode)) {
        return Some(ID_CHECK);
    }
    if restart_mode {
        if inside(btn_restart_sel()) { return Some(ID_RESTART_SEL); }
        if inside(btn_restart_all()) { return Some(ID_RESTART_ALL); }
    } else if inside(btn_update()) {
        return Some(ID_UPDATE);
    }
    if inside(row_auto()) {
        return Some(ID_AUTO);
    }
    if inside(row_notify()) {
        return Some(ID_NOTIFY);
    }
    if restart_mode {
        let vis = comp_count.min(max_visible_rows(prog_active));
        for i in 0..vis {
            if inside(row_rect(i, prog_active)) {
                return Some(ID_ROW_BASE + i);
            }
        }
    }
    None
}

// ---------- safe per-component restart ----------

pub(crate) fn restart_component(id: &str) -> Result<(), String> {
    restart_stale_component(id, |t| crate::task::run(t).is_ok(), crate::task::run_prefix)
}

pub(crate) fn restart_all_stale() -> Result<usize, String> {
    restart_all_stale_components(|t| crate::task::run(t).is_ok(), crate::task::run_prefix)
}

// ---------- formatting & drawing helpers ----------

fn fmt_age(secs: Option<u64>) -> String {
    let Some(ts) = secs else {
        return t!("Не проверялось", "Never checked", ja: "未確認", pt: "Nunca verificado", zh: "从未检查", es: "Nunca comprobado", de: "Nie geprüft", fr: "Jamais vérifié", tr: "Hiç denetlenmedi", tw: "從未檢查", ko: "확인한 적 없음", uk: "Ще не перевірялося").into();
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(ts, |d| d.as_secs());
    let diff = now.saturating_sub(ts);
    if diff < 60 {
        t!("только что", "just now", ja: "たった今", pt: "agora mesmo", zh: "刚刚", es: "justo ahora", de: "gerade eben", fr: "à l’instant", tr: "az önce", tw: "剛剛", ko: "방금", uk: "щойно").into()
    } else if diff < 3600 {
        tf!("{} мин назад", "{} min ago", ja: "{} 分前", pt: "há {} min", zh: "{} 分钟前", es: "hace {} min", de: "vor {} Min.", fr: "il y a {} min", tr: "{} dk önce", tw: "{} 分鐘前", ko: "{}분 전", uk: "{} хв тому", diff / 60)
    } else {
        tf!("{} ч назад", "{} hr ago", ja: "{} 時間前", pt: "há {} h", zh: "{} 小时前", es: "hace {} h", de: "vor {} Std.", fr: "il y a {} h", tr: "{} sa önce", tw: "{} 小時前", ko: "{}시간 전", uk: "{} год тому", diff / 3600)
    }
}

fn restart_banner(count: usize) -> String {
    if count == 1 {
        t!(
            "1 приложение нужно перезапустить, чтобы применить обновление. Выберите ниже или нажмите «Перезапустить все».",
            "1 running app needs to restart to apply the update. Select it below or click Restart all.",
            ja: "更新を適用するには、実行中のアプリ 1 件の再起動が必要です。下で選択するか「すべて再起動」を押してください。",
            pt: "1 app em execução precisa reiniciar para aplicar a atualização. Selecione abaixo ou clique em Reiniciar tudo.",
            zh: "有 1 个正在运行的应用需要重启以应用更新。请在下方选择或点击“全部重启”。",
            es: "1 aplicación en ejecución debe reiniciarse para aplicar la actualización. Selecciónala abajo o pulsa Reiniciar todo.",
            de: "1 laufende App muss neu gestartet werden, um das Update anzuwenden. Unten auswählen oder „Alle neu starten“ klicken.",
            fr: "1 application en cours doit redémarrer pour appliquer la mise à jour. Sélectionnez-la ci-dessous ou cliquez sur Tout redémarrer.",
            tr: "Güncellemeyi uygulamak için çalışan 1 uygulamanın yeniden başlatılması gerekiyor. Aşağıdan seçin veya Tümünü yeniden başlat’a tıklayın.",
            tw: "有 1 個執行中的應用程式需要重新啟動以套用更新。請在下方勾選或點選「全部重新啟動」。",
            ko: "업데이트를 적용하려면 실행 중인 앱 1개를 다시 시작해야 합니다. 아래에서 선택하거나 ‘모두 다시 시작’을 클릭하세요.", uk: "1 запущену програму потрібно перезапустити, щоб застосувати оновлення. Виберіть її нижче або натисніть «Перезапустити всі»."
        ).into()
    } else {
        tf!(
            "Нужно перезапустить приложений: {count}, чтобы применить обновление. Выберите ниже или нажмите «Перезапустить все».",
            "{count} running apps need to restart to apply the update. Select which to restart below or click Restart all.",
            ja: "更新を適用するには、実行中のアプリ {count} 件の再起動が必要です。下で選択するか「すべて再起動」を押してください。",
            pt: "{count} apps em execução precisam reiniciar para aplicar a atualização. Escolha abaixo ou clique em Reiniciar tudo.",
            zh: "有 {count} 个正在运行的应用需要重启以应用更新。请在下方选择或点击“全部重启”。",
            es: "{count} aplicaciones en ejecución deben reiniciarse para aplicar la actualización. Selecciónalas abajo o pulsa Reiniciar todo.",
            de: "{count} laufende Apps müssen neu gestartet werden, um das Update anzuwenden. Unten auswählen oder „Alle neu starten“ klicken.",
            fr: "{count} applications en cours doivent redémarrer pour appliquer la mise à jour. Sélectionnez-les ci-dessous ou cliquez sur Tout redémarrer.",
            tr: "Güncellemeyi uygulamak için çalışan {count} uygulamanın yeniden başlatılması gerekiyor. Aşağıdan seçin veya Tümünü yeniden başlat’a tıklayın.",
            tw: "有 {count} 個執行中的應用程式需要重新啟動以套用更新。請在下方勾選或點選「全部重新啟動」。",
            ko: "업데이트를 적용하려면 실행 중인 앱 {count}개를 다시 시작해야 합니다. 아래에서 선택하거나 ‘모두 다시 시작’을 클릭하세요.", uk: "Потрібно перезапустити програм: {count}, щоб застосувати оновлення. Виберіть нижче або натисніть «Перезапустити всі»."
        )
    }
}

unsafe fn round_fill(g: *mut GpGraphics, b: Box4, rad: f32, color: u32) {
    let s = SCALE.get();
    let (x, y, w, h) = (b[0] * s, b[1] * s, (b[2] - b[0]) * s, (b[3] - b[1]) * s);
    let d = (rad * 2.0 * s).min(h).min(w).max(0.01);
    let mut path = null_mut::<GpPath>();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br = null_mut::<GpSolidFill>();
    GdipCreateSolidFill(argb(color, 255), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
}

unsafe fn round_box(g: *mut GpGraphics, b: Box4, rad: f32, fill: u32, line: u32) {
    if line != fill {
        round_fill(g, b, rad, line);
        let i = 1.0 / SCALE.get();
        round_fill(g, [b[0] + i, b[1] + i, b[2] - i, b[3] - i], rad - i, fill);
    } else {
        round_fill(g, b, rad, fill);
    }
}

unsafe fn draw_txt(dc: HDC, s: &str, b: Box4, size: f32, wt: i32, color: u32, flags: u32) {
    let f = CreateFontW(-px(size), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr());
    let of = SelectObject(dc, f);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut r = RECT { left: px(b[0]), top: px(b[1]), right: px(b[2]), bottom: px(b[3]) };
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
    SelectObject(dc, of);
    DeleteObject(f);
}

unsafe fn draw_check(g: *mut GpGraphics, dc: HDC, b: Box4, checked: bool) {
    if checked {
        round_box(g, b, 3.0, ACCENT, ACCENT);
        draw_txt(dc, "\u{2713}", b, 11.0, 700, rgb(18, 18, 18), DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    } else {
        round_box(g, b, 3.0, rgb(32, 32, 32), rgb(110, 110, 110));
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    GetClientRect(hwnd, &mut rc);
    let (cw, ch) = (rc.right, rc.bottom);
    if cw <= 0 || ch <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, cw, ch);
    let old = SelectObject(mem, bmp);
    let mut g = null_mut::<GpGraphics>();
    GdipCreateFromHDC(mem, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);

    let snap = ST.with_borrow(|c| c.as_ref().map(|a| a.lock().unwrap().clone())).unwrap_or_default();
    #[cfg(debug_assertions)]
    let is_demo = snap.demo;
    #[cfg(not(debug_assertions))]
    let is_demo = false;
    let State {
        busy, has_error, status, latest, checked, auto_on, notify_on,
        prog_active, prog_label, prog_pct,
        components, row_state, restart_needed, restart_checked, hover, ..
    } = snap;
    let restart_mode = !restart_needed.is_empty();
    let sel_count = restart_needed.iter().filter(|id| restart_checked.contains(*id)).count();

    // Background & top header
    let bg_br = CreateSolidBrush(BG);
    FillRect(mem, &rc, bg_br);
    DeleteObject(bg_br);
    let head = RECT { left: 0, top: 0, right: cw, bottom: px(64.0) };
    let hbr = CreateSolidBrush(rgb(24, 24, 24));
    FillRect(mem, &head, hbr);
    DeleteObject(hbr);
    let abr = CreateSolidBrush(ACCENT);
    FillRect(mem, &RECT { left: 0, top: px(63.0), right: cw, bottom: px(65.0) }, abr);
    DeleteObject(abr);

    let title = if is_demo { "WinRust Updater (Demo)" } else { "WinRust Updater" };
    draw_txt(mem, title, [24.0, 12.0, UW_W - 24.0, 38.0], 19.0, 600, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    let ver_line = tf!("Установлена версия {} · Проверка: {}", "Installed {} · Last check: {}", ja: "インストール済み {} · 最終確認: {}", pt: "Instalado {} · Última verificação: {}", zh: "已安装 {} · 上次检查：{}", es: "Instalado {} · Última comprobación: {}", de: "Installiert {} · Letzte Prüfung: {}", fr: "Installé {} · Dernière vérification : {}", tr: "Kurulu {} · Son denetim: {}", tw: "已安裝 {} · 上次檢查：{}", ko: "설치됨 {} · 마지막 확인: {}", uk: "Встановлена версія {} · Перевірка: {}", update::tracked_version(), fmt_age(checked));
    draw_txt(mem, &ver_line, [24.0, 38.0, UW_W - 24.0, 58.0], 12.0, 400, DIM, DT_LEFT | DT_SINGLELINE | DT_VCENTER);

    // Status banner (2-line wrapped): red on error, amber when apps need restart, green on update available
    let (sc_border, status_fg) = if has_error {
        (BAD, BAD)
    } else if restart_mode {
        (WARN_AMBER, WARN_AMBER)
    } else if latest.is_some() {
        (ACCENT, GOOD)
    } else {
        (BORDER, TEXT)
    };
    let sb = status_box();
    round_box(g, sb, 6.0, PANEL, sc_border);
    draw_txt(mem, &status, [sb[0] + 12.0, sb[1] + 5.0, sb[2] - 12.0, sb[3] - 5.0], 11.8, 400, status_fg, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

    // Auto-update toggle row
    let auto_bg = if hover == Some(ID_AUTO) { lerp(PANEL, TEXT, 0.04) } else { PANEL };
    let ab = row_auto();
    round_box(g, ab, 6.0, auto_bg, BORDER);
    draw_txt(mem, t!("Автопроверка обновлений", "Automatic background checks", ja: "バックグラウンド自動確認", pt: "Verificação automática", zh: "后台自动检查", es: "Comprobación automática en segundo plano", de: "Automatische Hintergrundprüfung", fr: "Vérifications automatiques en arrière-plan", tr: "Arka planda otomatik denetim", tw: "背景自動檢查", ko: "백그라운드 자동 확인", uk: "Автоматична перевірка оновлень"), [36.0, ab[1] + 4.0, UW_W - 92.0, ab[1] + 24.0], 13.0, 600, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    draw_txt(mem, t!("При запуске и каждый час, когда есть интернет (без значка в трее)", "At boot and hourly when online (no tray icon)", ja: "起動時とオンライン時に 1 時間ごと (トレイなし)", pt: "Ao iniciar e a cada hora quando online (sem ícone na bandeja)", zh: "启动时及联网后每小时检查（无托盘图标）", es: "Al iniciar y cada hora con conexión (sin icono en la bandeja)", de: "Beim Start und stündlich bei Verbindung (kein Tray-Symbol)", fr: "Au démarrage et toutes les heures en ligne (sans icône)", tr: "Açılışta ve çevrimiçiyken saatlik (tepsi simgesi yok)", tw: "開機時及連線後每小時檢查（無系統匣圖示）", ko: "부팅 시 및 온라인 상태일 때 매시간 (트레이 아이콘 없음)", uk: "Під час запуску та щогодини, коли є інтернет (без значка в треї)"), [36.0, ab[1] + 22.0, UW_W - 92.0, ab[1] + 41.0], 11.5, 400, DIM, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    let tr = [UW_W - 76.0, ab[1] + 13.0, UW_W - 36.0, ab[1] + 31.0];
    round_box(g, tr, 9.0, if auto_on { ACCENT } else { rgb(70, 70, 70) }, if auto_on { ACCENT } else { BORDER });
    let kx = if auto_on { tr[2] - 11.0 } else { tr[0] + 11.0 };
    round_fill(g, [kx - 6.0, tr[1] + 3.0, kx + 6.0, tr[1] + 15.0], 6.0, TEXT);

    // Notify-only toggle row (parity with WinRust Settings)
    let notify_bg = if hover == Some(ID_NOTIFY) { lerp(PANEL, TEXT, 0.04) } else { PANEL };
    let nb = row_notify();
    round_box(g, nb, 6.0, notify_bg, BORDER);
    draw_txt(mem, t!("Только уведомлять (спрашивать перед установкой)", "Notify only (ask before installing)", ja: "通知のみ (インストール前に確認)", pt: "Apenas notificar (perguntar antes de instalar)", zh: "仅通知（安装前询问）", es: "Solo notificar (preguntar antes de instalar)", de: "Nur benachrichtigen (vor Installation fragen)", fr: "Notifier seulement (demander avant d’installer)", tr: "Yalnızca bildir (yüklemeden önce sor)", tw: "僅通知（安裝前詢問）", ko: "알림만 표시 (설치 전 확인)", uk: "Лише сповіщати (питати перед встановленням)"), [36.0, nb[1] + 4.0, UW_W - 92.0, nb[1] + 24.0], 13.0, 600, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    draw_txt(mem, t!("Показывать уведомление вместо тихой автоустановки", "Show an update notification instead of installing silently", ja: "自動インストールせず通知を表示します", pt: "Mostrar notificação em vez de instalar silenciosamente", zh: "显示更新通知而不是静默自动安装", es: "Mostrar una notificación en lugar de instalar en silencio", de: "Benachrichtigung anzeigen statt still zu installieren", fr: "Afficher une notification au lieu d’installer silencieusement", tr: "Sessizce yüklemek yerine güncelleme bildirimi göster", tw: "顯示更新通知而非靜默自動安裝", ko: "자동 설치 대신 업데이트 알림 표시", uk: "Показувати сповіщення замість тихого автовстановлення"), [36.0, nb[1] + 22.0, UW_W - 92.0, nb[1] + 41.0], 11.5, 400, DIM, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    let ntr = [UW_W - 76.0, nb[1] + 13.0, UW_W - 36.0, nb[1] + 31.0];
    round_box(g, ntr, 9.0, if notify_on { ACCENT } else { rgb(70, 70, 70) }, if notify_on { ACCENT } else { BORDER });
    let nkx = if notify_on { ntr[2] - 11.0 } else { ntr[0] + 11.0 };
    round_fill(g, [nkx - 6.0, ntr[1] + 3.0, nkx + 6.0, ntr[1] + 15.0], 6.0, TEXT);

    // Single clean progress bar matching WinRust Setup (label left, lime percentage right, 1 bar below)
    if prog_active {
        draw_txt(mem, &prog_label, [24.0, 226.0, UW_W - 84.0, 246.0], 12.0, 400, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        draw_txt(mem, &format!("{prog_pct}%"), [UW_W - 80.0, 226.0, UW_W - 24.0, 246.0], 12.0, 600, ACCENT, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
        let bar_l = 24.0;
        let bar_r = UW_W - 24.0;
        let bar_t = 250.0;
        let bar_b = 257.0;
        round_fill(g, [bar_l, bar_t, bar_r, bar_b], 3.0, rgb(56, 56, 56));
        if prog_pct > 0 {
            let fill_r = (bar_l + (bar_r - bar_l) * (prog_pct.min(100) as f32 / 100.0)).max(bar_l + 6.0);
            round_fill(g, [bar_l, bar_t, fill_r.min(bar_r), bar_b], 3.0, ACCENT);
        }
    } else {
        let sec_title = if restart_mode {
            t!("Компоненты — отметьте, какие перезапустить", "Installed components — select apps to restart", ja: "コンポーネント — 再起動するアプリを選択", pt: "Componentes — escolha quais reiniciar", zh: "已安装组件 — 选择要重启的应用", es: "Componentes instalados — elige cuáles reiniciar", de: "Installierte Komponenten — Apps zum Neustart wählen", fr: "Composants installés — choisissez les applications à redémarrer", tr: "Kurulu bileşenler — yeniden başlatılacakları seçin", tw: "已安裝元件 — 選擇要重新啟動的應用程式", ko: "설치된 구성 요소 — 다시 시작할 앱 선택", uk: "Компоненти — виберіть, які перезапустити")
        } else {
            t!("Установленные компоненты", "Installed components", ja: "インストール済みコンポーネント", pt: "Componentes instalados", zh: "已安装组件", es: "Componentes instalados", de: "Installierte Komponenten", fr: "Composants installés", tr: "Kurulu bileşenler", tw: "已安裝元件", ko: "설치된 구성 요소", uk: "Встановлені компоненти")
        };
        draw_txt(mem, sec_title, [24.0, 224.0, UW_W - 24.0, 246.0], 12.5, 600, if restart_mode { WARN_AMBER } else { DIM }, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    }

    // Component list (clean rows — no per-row % spam or mini bars)
    let lb = list_box(prog_active);
    round_box(g, lb, 6.0, PANEL, BORDER);
    if components.is_empty() {
        draw_txt(mem, t!("Компоненты WinRust не найдены", "No WinRust components installed", ja: "WinRust コンポーネントが見つかりません", pt: "Nenhum componente instalado", zh: "未找到已安装的 WinRust 组件", es: "No hay componentes de WinRust instalados", de: "Keine WinRust-Komponenten installiert", fr: "Aucun composant WinRust installé", tr: "Kurulu WinRust bileşeni yok", tw: "找不到已安裝的 WinRust 元件", ko: "설치된 WinRust 구성 요소가 없습니다", uk: "Компоненти WinRust не знайдено"), [36.0, lb[1] + 10.0, UW_W - 36.0, lb[1] + 38.0], 13.0, 400, DIM, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    } else {
        let rh = row_h();
        let max_rows = max_visible_rows(prog_active);
        for (i, (id, label)) in components.iter().take(max_rows).enumerate() {
            let rr = row_rect(i, prog_active);
            let y0 = rr[1];
            let needs_r = restart_needed.contains(id);
            let rs = row_state.get(id).copied();
            if needs_r && hover == Some(ID_ROW_BASE + i) {
                round_fill(g, rr, 4.0, lerp(PANEL, TEXT, 0.05));
            }
            if i > 0 {
                let sbr = CreateSolidBrush(rgb(52, 52, 52));
                FillRect(mem, &RECT { left: px(36.0), top: px(y0), right: px(UW_W - 36.0), bottom: px(y0) + 1 }, sbr);
                DeleteObject(sbr);
            }
            let label_x = if needs_r {
                draw_check(g, mem, [36.0, y0 + 4.5, 50.0, y0 + 18.5], restart_checked.contains(id));
                58.0
            } else if rs == Some(RowBadge::Updating) {
                draw_txt(mem, "\u{25B8}", [35.0, y0, 50.0, y0 + rh], 12.5, 600, ACCENT, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                54.0
            } else {
                38.0
            };
            draw_txt(mem, label, [label_x, y0, UW_W - 180.0, y0 + rh], 12.0, 400, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            let (badge, badge_color) = match rs {
                Some(RowBadge::Updating) => (t!("Обновление…", "Updating…", ja: "更新中…", pt: "Atualizando…", zh: "正在更新…", es: "Actualizando…", de: "Wird aktualisiert…", fr: "Mise à jour…", tr: "Güncelleniyor…", tw: "正在更新…", ko: "업데이트 중…", uk: "Оновлення…"), DIM),
                Some(RowBadge::Waiting) => (t!("Ожидание", "Waiting", ja: "待機中", pt: "Aguardando", zh: "等待中", es: "En espera", de: "Wartend", fr: "En attente", tr: "Bekliyor", tw: "等待中", ko: "대기 중", uk: "Очікування"), DIM),
                Some(RowBadge::Updated) => (t!("Обновлено", "Updated", ja: "更新済み", pt: "Atualizado", zh: "已更新", es: "Actualizado", de: "Aktualisiert", fr: "Mis à jour", tr: "Güncellendi", tw: "已更新", ko: "업데이트됨", uk: "Оновлено"), GOOD),
                Some(RowBadge::Restarted) => (t!("Перезапущено", "Restarted", ja: "再起動済み", pt: "Reiniciado", zh: "已重启", es: "Reiniciado", de: "Neu gestartet", fr: "Redémarré", tr: "Yeniden başlatıldı", tw: "已重新啟動", ko: "다시 시작됨", uk: "Перезапущено"), GOOD),
                Some(RowBadge::Failed) => (t!("Ошибка", "Failed", ja: "失敗", pt: "Falhou", zh: "失败", es: "Error", de: "Fehlgeschlagen", fr: "Échec", tr: "Başarısız", tw: "失敗", ko: "실패", uk: "Помилка"), BAD),
                None if needs_r => (t!("Нужен перезапуск", "Restart needed", ja: "再起動が必要", pt: "Reinício necessário", zh: "需要重启", es: "Reinicio necesario", de: "Neustart erforderlich", fr: "Redémarrage requis", tr: "Yeniden başlatma gerekli", tw: "需要重新啟動", ko: "다시 시작 필요", uk: "Потрібен перезапуск"), WARN_AMBER),
                None if latest.is_some() => (t!("Есть обновление", "Update available", ja: "更新あり", pt: "Atualização", zh: "有更新", es: "Actualización", de: "Update verfügbar", fr: "Mise à jour", tr: "Güncelleme var", tw: "有可用更新", ko: "업데이트 가능", uk: "Є оновлення"), GOOD),
                None => (t!("Установлено", "Installed", ja: "インストール済み", pt: "Instalado", zh: "已安装", es: "Instalado", de: "Installiert", fr: "Installé", tr: "Yüklü", tw: "已安裝", ko: "설치됨", uk: "Встановлено"), DIM),
            };
            draw_txt(mem, badge, [UW_W - 180.0, y0, UW_W - 38.0, y0 + rh], 11.5, 400, badge_color, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
        }
    }

    // Bottom buttons
    let cb = btn_check(restart_mode);
    let check_bg = if busy { rgb(48, 48, 48) } else if hover == Some(ID_CHECK) { lerp(PANEL, TEXT, 0.08) } else { PANEL };
    round_box(g, cb, 6.0, check_bg, BORDER);
    draw_txt(mem, if busy { t!("Проверка…", "Working…", ja: "処理中…", pt: "Aguarde…", zh: "处理中…", es: "Procesando…", de: "Bitte warten…", fr: "En cours…", tr: "İşleniyor…", tw: "處理中…", ko: "처리 중…", uk: "Перевірка…") } else { t!("Проверить", "Check", ja: "確認", pt: "Verificar", zh: "检查更新", es: "Comprobar", de: "Prüfen", fr: "Vérifier", tr: "Denetle", tw: "檢查更新", ko: "확인", uk: "Перевірити") }, cb, 12.5, 600, if busy { DIM } else { TEXT }, DT_CENTER | DT_SINGLELINE | DT_VCENTER);

    if restart_mode {
        let can_sel = !busy && sel_count > 0;
        let sb_rect = btn_restart_sel();
        let sel_bg = if !can_sel { rgb(48, 48, 48) } else if hover == Some(ID_RESTART_SEL) { lerp(PANEL, TEXT, 0.08) } else { PANEL };
        round_box(g, sb_rect, 6.0, sel_bg, if can_sel { WARN_AMBER } else { BORDER });
        let sel_txt = tf!("Перезапустить ({sel_count})", "Restart selected ({sel_count})", ja: "選択を再起動 ({sel_count})", pt: "Reiniciar ({sel_count})", zh: "重启所选 ({sel_count})", es: "Reiniciar ({sel_count})", de: "Auswahl ({sel_count})", fr: "Redémarrer ({sel_count})", tr: "Seçileni ({sel_count})", tw: "重新啟動所選 ({sel_count})", ko: "선택 다시 시작 ({sel_count})", uk: "Перезапустити ({sel_count})");
        draw_txt(mem, &sel_txt, sb_rect, 12.0, 600, if can_sel { WARN_AMBER } else { DIM }, DT_CENTER | DT_SINGLELINE | DT_VCENTER);

        let can_all = !busy;
        let ab_rect = btn_restart_all();
        let all_bg = if !can_all { rgb(48, 48, 48) } else if hover == Some(ID_RESTART_ALL) { lerp(ACCENT, TEXT, 0.14) } else { ACCENT };
        round_box(g, ab_rect, 6.0, all_bg, if can_all { all_bg } else { BORDER });
        draw_txt(mem, t!("Перезапустить все", "Restart all", ja: "すべて再起動", pt: "Reiniciar tudo", zh: "全部重启", es: "Reiniciar todo", de: "Alle neu starten", fr: "Tout redémarrer", tr: "Tümünü başlat", tw: "全部重新啟動", ko: "모두 다시 시작", uk: "Перезапустити всі"), ab_rect, 12.0, 600, if can_all { rgb(20, 20, 20) } else { DIM }, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    } else {
        let can_upd = !busy && latest.is_some();
        let upd_bg = if !can_upd { rgb(48, 48, 48) } else if hover == Some(ID_UPDATE) { lerp(ACCENT, TEXT, 0.14) } else { ACCENT };
        round_box(g, btn_update(), 6.0, upd_bg, if can_upd { upd_bg } else { BORDER });
        draw_txt(mem, t!("Обновить", "Update now", ja: "今すぐ更新", pt: "Atualizar", zh: "立即更新", es: "Actualizar", de: "Aktualisieren", fr: "Mettre à jour", tr: "Şimdi güncelle", tw: "立即更新", ko: "지금 업데이트", uk: "Оновити"), btn_update(), 13.0, 600, if can_upd { rgb(20, 20, 20) } else { DIM }, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    }

    GdipDeleteGraphics(g);
    BitBlt(dc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

fn post(h: isize) {
    unsafe { PostMessageW(h as HWND, WM_UPD_DONE, 0, 0) };
}

fn apply_restart_state(s: &mut State, stale: HashSet<&'static str>) {
    s.restart_checked.retain(|id| stale.contains(id));
    for &id in &stale {
        if !s.restart_needed.contains(id) {
            s.restart_checked.insert(id);
        }
    }
    s.restart_needed = stale;
}

fn spawn_check(hwnd: HWND, st: Arc<Mutex<State>>) {
    let mut s = st.lock().unwrap();
    if s.busy { return; }
    s.busy = true;
    s.has_error = false;
    s.prog_active = false;
    s.row_state.clear();
    s.status = t!("Проверка обновлений…", "Checking for updates…", ja: "更新を確認中…", pt: "Verificando atualizações…", zh: "正在检查更新…", es: "Buscando actualizaciones…", de: "Nach Updates wird gesucht…", fr: "Recherche de mises à jour…", tr: "Güncellemeler denetleniyor…", tw: "正在檢查更新…", ko: "업데이트 확인 중…", uk: "Перевірка оновлень…").into();
    drop(s);
    let h = hwnd as isize;
    unsafe { InvalidateRect(hwnd, null(), 0) };
    thread::spawn(move || {
        let res = update::probe_latest();
        let (checked, _, _) = i18n::install::read_update_state();
        let comps = i18n::install::installed_components();
        let stale = stale_components(&comps);
        let mut s = st.lock().unwrap();
        s.busy = false;
        s.checked = checked;
        s.components = comps;
        apply_restart_state(&mut s, stale);
        match res {
            Ok(Some(v)) => {
                s.has_error = false;
                s.latest = Some(v.clone());
                s.status = tf!("Доступно обновление: {v}", "Update available: {v}", ja: "利用可能な更新: {v}", pt: "Atualização disponível: {v}", zh: "有可用更新：{v}", es: "Actualización disponible: {v}", de: "Update verfügbar: {v}", fr: "Mise à jour disponible : {v}", tr: "Güncelleme mevcut: {v}", tw: "有可用更新：{v}", ko: "업데이트 가능: {v}", uk: "Доступне оновлення: {v}");
            }
            Ok(None) if !s.restart_needed.is_empty() => {
                s.has_error = false;
                s.latest = None;
                s.status = restart_banner(s.restart_needed.len());
            }
            Ok(None) => {
                s.has_error = false;
                s.latest = None;
                s.status = t!("Установлена последняя версия", "Everything is up to date", ja: "最新バージョンです", pt: "Tudo atualizado", zh: "已是最新版本", es: "Todo está actualizado", de: "Alles auf dem neuesten Stand", fr: "Tout est à jour", tr: "Her şey güncel", tw: "已是最新版本", ko: "최신 버전입니다", uk: "Усе оновлено до останньої версії").into();
            }
            Err(e) => {
                s.has_error = true;
                s.status = i18n::install::friendly_update_error(&e);
            }
        }
        drop(s);
        post(h);
    });
}

#[cfg(debug_assertions)]
fn spawn_demo_apply(hwnd: HWND, st: Arc<Mutex<State>>, version: String) {
    let mut s = st.lock().unwrap();
    if s.busy { return; }
    s.busy = true;
    s.has_error = false;
    s.prog_active = true;
    s.prog_pct = 0;
    let comps = s.components.clone();
    s.row_state.clear();
    for &(id, _) in &comps {
        s.row_state.insert(id, RowBadge::Waiting);
    }
    s.prog_label = tf!("Обновление до {version}…", "Updating to {version}…", ja: "{version} に更新中…", pt: "Atualizando para {version}…", zh: "正在更新到 {version}…", es: "Actualizando a {version}…", de: "Wird auf {version} aktualisiert…", fr: "Mise à jour vers {version}…", tr: "{version} sürümüne güncelleniyor…", tw: "正在更新至 {version}…", ko: "{version}(으)로 업데이트 중…", uk: "Оновлення до {version}…");
    s.status = tf!("Демо-обновление до {version}…", "Demo: updating to {version}…", ja: "デモ: {version} に更新中…", pt: "Demo: atualizando para {version}…", zh: "演示：正在更新到 {version}…", tw: "示範：正在更新至 {version}…", uk: "Демооновлення до {version}…");
    drop(s);
    let h = hwnd as isize;
    post(h);
    thread::spawn(move || {
        let total = comps.len().max(1);
        for (idx, &(id, label)) in comps.iter().enumerate() {
            {
                let mut s = st.lock().unwrap();
                s.row_state.insert(id, RowBadge::Updating);
                s.prog_label = tf!("Обновление: {label} ({} / {total})", "Updating: {label}  ({} / {total})", ja: "更新中: {label} ({} / {total})", pt: "Atualizando: {label} ({} / {total})", zh: "正在更新：{label} ({} / {total})", es: "Actualizando: {label} ({} / {total})", de: "Wird aktualisiert: {label} ({} / {total})", fr: "Mise à jour : {label} ({} / {total})", tr: "Güncelleniyor: {label} ({} / {total})", tw: "正在更新：{label} ({} / {total})", ko: "업데이트 중: {label} ({} / {total})", uk: "Оновлення: {label} ({} / {total})", idx + 1);
                s.prog_pct = (((idx * 100) + 50) / total).min(99) as u8;
            }
            post(h);
            thread::sleep(std::time::Duration::from_millis(450));
            {
                let mut s = st.lock().unwrap();
                s.row_state.insert(id, RowBadge::Updated);
                s.prog_pct = (((idx + 1) * 100) / total) as u8;
            }
            post(h);
            thread::sleep(std::time::Duration::from_millis(120));
        }
        let mut s = st.lock().unwrap();
        s.busy = false;
        s.latest = None;
        s.prog_active = false;
        s.row_state.clear();
        let demo_stale: HashSet<&'static str> = comps.iter().map(|&(id, _)| id).collect();
        apply_restart_state(&mut s, demo_stale);
        s.status = if s.restart_needed.is_empty() {
            tf!("Демо завершено ({version})", "Demo complete ({version}) — nothing changed on disk", tw: "示範完成 ({version}) — 磁碟未變更", uk: "Демо завершено ({version}) — на диску нічого не змінено")
        } else {
            restart_banner(s.restart_needed.len())
        };
        drop(s);
        post(h);
    });
}

fn spawn_apply(hwnd: HWND, st: Arc<Mutex<State>>, version: String) {
    #[cfg(debug_assertions)]
    if st.lock().unwrap().demo {
        spawn_demo_apply(hwnd, st, version);
        return;
    }
    let mut s = st.lock().unwrap();
    if s.busy { return; }
    s.busy = true;
    s.has_error = false;
    s.prog_active = true;
    s.prog_pct = 5;
    let comps = s.components.clone();
    s.row_state.clear();
    for &(id, _) in &comps {
        s.row_state.insert(id, RowBadge::Waiting);
    }
    s.prog_label = tf!("Обновление до {version}…", "Updating to {version}…", ja: "{version} に更新中…", pt: "Atualizando para {version}…", zh: "正在更新到 {version}…", es: "Actualizando a {version}…", de: "Wird auf {version} aktualisiert…", fr: "Mise à jour vers {version}…", tr: "{version} sürümüne güncelleniyor…", tw: "正在更新至 {version}…", ko: "{version}(으)로 업데이트 중…", uk: "Оновлення до {version}…");
    s.status = s.prog_label.clone();
    drop(s);
    let h = hwnd as isize;
    post(h);

    // Smooth single progress bar while downloading, verifying, swapping, and applying components.
    let done_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let df = done_flag.clone();
    let st_anim = st.clone();
    let comps_anim = comps.clone();
    thread::spawn(move || {
        let total = comps_anim.len().max(1);
        let mut pct: u8 = 5;
        let mut cur_idx: usize = 0;
        while !df.load(Relaxed) && pct < 92 {
            thread::sleep(std::time::Duration::from_millis(380));
            if df.load(Relaxed) { break; }
            pct = (pct + 4).min(92);
            let target_idx = ((pct as usize) * total / 100).min(total - 1);
            let mut s = st_anim.lock().unwrap();
            // Re-check after locking so a completed update cannot be overwritten with RowBadge::Updating.
            if df.load(Relaxed) { break; }
            s.prog_pct = pct;
            let (id, label) = comps_anim[target_idx];
            if target_idx != cur_idx {
                for &(prev_id, _) in comps_anim.iter().take(target_idx) {
                    s.row_state.insert(prev_id, RowBadge::Updated);
                }
                cur_idx = target_idx;
            }
            s.row_state.insert(id, RowBadge::Updating);
            s.prog_label = tf!("Обновление: {label} ({} / {total})", "Updating: {label}  ({} / {total})", ja: "更新中: {label} ({} / {total})", pt: "Atualizando: {label} ({} / {total})", zh: "正在更新：{label} ({} / {total})", es: "Actualizando: {label} ({} / {total})", de: "Wird aktualisiert: {label} ({} / {total})", fr: "Mise à jour : {label} ({} / {total})", tr: "Güncelleniyor: {label} ({} / {total})", tw: "正在更新：{label} ({} / {total})", ko: "업데이트 중: {label} ({} / {total})", uk: "Оновлення: {label} ({} / {total})", target_idx + 1);
            drop(s);
            post(h);
        }
    });

    thread::spawn(move || {
        let res = update::autoupdate(Some(&version));
        done_flag.store(true, Relaxed);
        let new_comps = i18n::install::installed_components();
        let stale = stale_components(&new_comps);
        let mut s = st.lock().unwrap();
        s.busy = false;
        s.components = new_comps;
        match res {
            Ok(m) => {
                s.has_error = false;
                s.latest = None;
                s.prog_pct = 100;
                s.prog_active = false;
                s.row_state.clear();
                apply_restart_state(&mut s, stale);
                if !s.restart_needed.is_empty() {
                    for &(id, _) in &s.components.clone() {
                        if !s.restart_needed.contains(id) {
                            s.row_state.insert(id, RowBadge::Updated);
                        }
                    }
                    s.status = restart_banner(s.restart_needed.len());
                } else {
                    for &(id, _) in &s.components.clone() {
                        s.row_state.insert(id, RowBadge::Updated);
                    }
                    s.status = if m.is_empty() { t!("Обновление завершено", "Update complete", ja: "更新が完了しました", pt: "Atualização concluída", zh: "更新完成", es: "Actualización completada", de: "Update abgeschlossen", fr: "Mise à jour terminée", tr: "Güncelleme tamamlandı", tw: "更新完成", ko: "업데이트 완료", uk: "Оновлення завершено").into() } else { m };
                }
            }
            Err(e) => {
                s.has_error = true;
                s.prog_active = false;
                for &(id, _) in &s.components.clone() {
                    s.row_state.insert(id, RowBadge::Failed);
                }
                s.status = i18n::install::friendly_update_error(&e);
            }
        }
        drop(s);
        post(h);
    });
}

fn spawn_restart(hwnd: HWND, st: Arc<Mutex<State>>, all: bool) {
    #[cfg(debug_assertions)]
    let is_demo = st.lock().unwrap().demo;
    let targets = {
        let mut s = st.lock().unwrap();
        if s.busy || s.restart_needed.is_empty() {
            return;
        }
        let targets: Vec<(&'static str, &'static str)> = s
            .components
            .iter()
            .copied()
            .filter(|(id, _)| s.restart_needed.contains(id) && (all || s.restart_checked.contains(id)))
            .collect();
        if targets.is_empty() {
            return;
        }
        s.busy = true;
        s.has_error = false;
        s.prog_active = true;
        s.prog_pct = 10;
        s.prog_label = t!("Перезапуск приложений…", "Restarting apps…", ja: "アプリを再起動中…", pt: "Reiniciando apps…", zh: "正在重启应用…", es: "Reiniciando aplicaciones…", de: "Apps werden neu gestartet…", fr: "Redémarrage des applications…", tr: "Uygulamalar yeniden başlatılıyor…", tw: "正在重新啟動應用程式…", ko: "앱 다시 시작 중…", uk: "Перезапуск програм…").into();
        s.status = s.prog_label.clone();
        for &(id, _) in &targets {
            s.row_state.insert(id, RowBadge::Waiting);
        }
        targets
    };
    let h = hwnd as isize;
    post(h);

    thread::spawn(move || {
        let total = targets.len().max(1);
        #[cfg(debug_assertions)]
        if is_demo {
            for (idx, &(id, label)) in targets.iter().enumerate() {
                {
                    let mut s = st.lock().unwrap();
                    s.row_state.insert(id, RowBadge::Updating);
                    s.prog_label = tf!("Перезапуск: {label} ({} / {total})", "Restarting: {label}  ({} / {total})", ja: "再起動中: {label} ({} / {total})", pt: "Reiniciando: {label} ({} / {total})", zh: "正在重启：{label} ({} / {total})", es: "Reiniciando: {label} ({} / {total})", de: "Wird neu gestartet: {label} ({} / {total})", fr: "Redémarrage : {label} ({} / {total})", tr: "Yeniden başlatılıyor: {label} ({} / {total})", tw: "正在重新啟動：{label} ({} / {total})", ko: "다시 시작 중: {label} ({} / {total})", uk: "Перезапуск: {label} ({} / {total})", idx + 1);
                    s.prog_pct = (((idx * 100) + 50) / total).min(99) as u8;
                }
                post(h);
                thread::sleep(std::time::Duration::from_millis(260));
                let mut s = st.lock().unwrap();
                s.restart_needed.remove(id);
                s.restart_checked.remove(id);
                s.row_state.insert(id, RowBadge::Restarted);
                s.prog_pct = (((idx + 1) * 100) / total) as u8;
                drop(s);
                post(h);
            }
            let mut s = st.lock().unwrap();
            s.busy = false;
            s.prog_active = false;
            s.status = if s.restart_needed.is_empty() {
                t!("Демо: все обновлённые приложения перезапущены.", "Demo: all updated apps restarted.", tw: "示範：所有已更新的應用程式均已重新啟動。", uk: "Демо: усі оновлені програми перезапущено.").into()
            } else {
                restart_banner(s.restart_needed.len())
            };
            drop(s);
            post(h);
            return;
        }

        let mut errs: Vec<String> = vec![];
        for (idx, &(id, label)) in targets.iter().enumerate() {
            {
                let mut s = st.lock().unwrap();
                s.row_state.insert(id, RowBadge::Updating);
                s.prog_label = tf!("Перезапуск: {label} ({} / {total})", "Restarting: {label}  ({} / {total})", ja: "再起動中: {label} ({} / {total})", pt: "Reiniciando: {label} ({} / {total})", zh: "正在重启：{label} ({} / {total})", es: "Reiniciando: {label} ({} / {total})", de: "Wird neu gestartet: {label} ({} / {total})", fr: "Redémarrage : {label} ({} / {total})", tr: "Yeniden başlatılıyor: {label} ({} / {total})", tw: "正在重新啟動：{label} ({} / {total})", ko: "다시 시작 중: {label} ({} / {total})", uk: "Перезапуск: {label} ({} / {total})", idx + 1);
                s.prog_pct = (((idx * 100) + 50) / total).min(99) as u8;
            }
            post(h);
            if let Err(e) = restart_component(id) {
                errs.push(format!("{id}: {e}"));
            }
        }
        thread::sleep(std::time::Duration::from_millis(300));
        let comps = i18n::install::installed_components();
        let remaining = stale_components(&comps);
        let mut s = st.lock().unwrap();
        s.busy = false;
        s.prog_active = false;
        s.components = comps;
        for &(id, _) in &targets {
            if !remaining.contains(id) {
                s.row_state.insert(id, RowBadge::Restarted);
            } else {
                s.row_state.remove(id);
            }
        }
        apply_restart_state(&mut s, remaining);
        if !errs.is_empty() {
            s.has_error = true;
            s.status = errs.join("; ");
        } else if !s.restart_needed.is_empty() {
            s.has_error = false;
            s.status = restart_banner(s.restart_needed.len());
        } else {
            s.has_error = false;
            s.status = tf!(
                "Готово — все обновлённые приложения перезапущены ({}).",
                "Done — all updated apps restarted and are now running {}.",
                ja: "完了 — 更新されたアプリをすべて再起動しました ({})。",
                pt: "Concluído — todos os apps atualizados foram reiniciados ({}).",
                zh: "完成 — 所有已更新的应用已重启 ({})。",
                es: "Listo — todas las aplicaciones actualizadas se reiniciaron ({}).",
                de: "Fertig — alle aktualisierten Apps wurden neu gestartet ({}).",
                fr: "Terminé — toutes les applications mises à jour ont redémarré ({}).",
                tr: "Tamamlandı — güncellenen tüm uygulamalar yeniden başlatıldı ({}).",
                tw: "完成 — 所有已更新的應用程式均已重新啟動 ({})。",
                ko: "완료 — 업데이트된 모든 앱을 다시 시작했습니다 ({}).", uk: "Готово — усі оновлені програми перезапущено ({}).",
                update::tracked_version()
            );
        }
        drop(s);
        post(h);
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => { paint(hwnd); 0 }
        WM_UPD_DONE => { InvalidateRect(hwnd, null(), 0); 0 }
        WM_MOUSEMOVE => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
            let changed = ST.with_borrow(|c| c.as_ref().is_some_and(|st| {
                let mut s = st.lock().unwrap();
                let h = hit_at(x, y, !s.restart_needed.is_empty(), s.prog_active, s.components.len());
                let ch = s.hover != h;
                s.hover = h;
                ch
            }));
            if changed { InvalidateRect(hwnd, null(), 0); }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
            if let Some(st) = ST.with_borrow(|c| c.clone()) {
                let hit = {
                    let s = st.lock().unwrap();
                    hit_at(x, y, !s.restart_needed.is_empty(), s.prog_active, s.components.len())
                };
                if let Some(id) = hit {
                    match id {
                        ID_CHECK => spawn_check(hwnd, st),
                        ID_UPDATE => {
                            let ver = st.lock().unwrap().latest.clone();
                            if let Some(v) = ver {
                                spawn_apply(hwnd, st, v);
                            }
                        }
                        ID_RESTART_SEL => spawn_restart(hwnd, st, false),
                        ID_RESTART_ALL => spawn_restart(hwnd, st, true),
                        ID_AUTO => {
                            let want = !st.lock().unwrap().auto_on;
                            let r = update::set_autoupdate(want);
                            let mut s = st.lock().unwrap();
                            s.auto_on = i18n::install::autoupdate_enabled();
                            s.has_error = r.is_err();
                            s.status = match r { Ok(m) => m, Err(e) => i18n::install::friendly_update_error(&e) };
                            drop(s);
                            InvalidateRect(hwnd, null(), 0);
                        }
                        ID_NOTIFY => {
                            let want = !st.lock().unwrap().notify_on;
                            let r = update::set_notify_only(want);
                            let mut s = st.lock().unwrap();
                            s.notify_on = i18n::install::notify_only_enabled();
                            s.has_error = r.is_err();
                            s.status = match r { Ok(m) => m, Err(e) => i18n::install::friendly_update_error(&e) };
                            drop(s);
                            InvalidateRect(hwnd, null(), 0);
                        }
                        n if n >= ID_ROW_BASE => {
                            let idx = n - ID_ROW_BASE;
                            let mut s = st.lock().unwrap();
                            if let Some(&(cid, _)) = s.components.get(idx)
                                && s.restart_needed.contains(cid)
                            {
                                if !s.restart_checked.remove(cid) {
                                    s.restart_checked.insert(cid);
                                }
                                drop(s);
                                InvalidateRect(hwnd, null(), 0);
                            }
                        }
                        _ => {}
                    }
                }
            }
            0
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn localize_saved_note(note: &str) -> String {
    if note.is_empty() {
        String::new()
    } else if note == "Up to date" {
        t!("Установлена последняя версия", "Everything is up to date", ja: "最新バージョンです", pt: "Tudo atualizado", zh: "已是最新版本", es: "Todo está actualizado", de: "Alles auf dem neuesten Stand", fr: "Tout est à jour", tr: "Her şey güncel", tw: "已是最新版本", ko: "최신 버전입니다", uk: "Усе оновлено до останньої версії").into()
    } else if let Some(v) = note.strip_prefix("Update available: ") {
        tf!("Доступно обновление: {v}", "Update available: {v}", ja: "利用可能な更新: {v}", pt: "Atualização disponível: {v}", zh: "有可用更新：{v}", es: "Actualización disponible: {v}", de: "Update verfügbar: {v}", fr: "Mise à jour disponible : {v}", tr: "Güncelleme mevcut: {v}", tw: "有可用更新：{v}", ko: "업데이트 가능: {v}", uk: "Доступне оновлення: {v}")
    } else {
        note.to_string()
    }
}

pub(crate) fn run(#[cfg_attr(not(debug_assertions), allow(unused_variables))] demo: bool, apply_now: Option<String>) {
    let (checked, raw_latest, raw_note) = i18n::install::read_update_state();
    let cur_ver = i18n::install::parse_ver(&update::tracked_version());
    let latest = raw_latest.filter(|l| match (i18n::install::parse_ver(l), &cur_ver) {
        (Some(lv), Some(cv)) => lv > *cv,
        _ => true,
    });
    let note = if latest.is_none() && raw_note.starts_with("Update available:") {
        localize_saved_note("Up to date")
    } else {
        localize_saved_note(&raw_note)
    };
    let components = i18n::install::installed_components();
    #[cfg(debug_assertions)]
    let stale = if demo { HashSet::new() } else { stale_components(&components) };
    #[cfg(not(debug_assertions))]
    let stale = stale_components(&components);
    let restart_checked = stale.clone();
    #[cfg(debug_assertions)]
    let demo_pair = demo.then(|| (Some("v0.8.8".into()), t!("Демо-режим — доступно обновление v0.8.8", "Demo mode — update available: v0.8.8 (click Update now to preview progress & restart)", tw: "示範模式 — 有可用更新：v0.8.8", uk: "Деморежим — доступне оновлення v0.8.8 (натисніть «Оновити» для перегляду)").into()));
    #[cfg(not(debug_assertions))]
    let demo_pair: Option<(Option<String>, String)> = None;
    let (init_latest, init_status) = if let Some(pair) = demo_pair {
        pair
    } else if !stale.is_empty() {
        (latest, restart_banner(stale.len()))
    } else if !note.is_empty() {
        (latest, note)
    } else if let Some(v) = &latest {
        (latest.clone(), tf!("Доступно обновление: {v}", "Update available: {v}", ja: "利用可能な更新: {v}", pt: "Atualização disponível: {v}", zh: "有可用更新：{v}", es: "Actualización disponible: {v}", de: "Update verfügbar: {v}", fr: "Mise à jour disponible : {v}", tr: "Güncelleme mevcut: {v}", tw: "有可用更新：{v}", ko: "업데이트 가능: {v}", uk: "Доступне оновлення: {v}"))
    } else {
        (latest, t!("Нажмите «Проверить», чтобы найти обновления", "Click Check to look for updates", ja: "「確認」をクリックして更新を探します", pt: "Clique em Verificar para buscar atualizações", zh: "点击「检查更新」查找更新", es: "Haz clic en Comprobar para buscar actualizaciones", de: "Auf „Prüfen“ klicken, um nach Updates zu suchen", fr: "Cliquez sur Vérifier pour rechercher des mises à jour", tr: "Güncellemeleri aramak için Denetle’ye tıklayın", tw: "點選「檢查更新」尋找更新", ko: "‘확인’을 클릭하여 업데이트 찾기", uk: "Натисніть «Перевірити», щоб знайти оновлення").into())
    };
    let st = Arc::new(Mutex::new(State {
        #[cfg(debug_assertions)]
        demo,
        busy: false,
        has_error: false,
        status: init_status,
        latest: init_latest,
        checked,
        auto_on: i18n::install::autoupdate_enabled(),
        notify_on: i18n::install::notify_only_enabled(),
        prog_active: false,
        prog_label: String::new(),
        prog_pct: 0,
        components,
        row_state: HashMap::new(),
        restart_needed: stale,
        restart_checked,
        hover: None,
    }));
    ST.set(Some(st.clone()));

    unsafe {
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, zeroed());
        input.GdiplusVersion = 1;
        GdiplusStartup(&mut token, &input, null_mut());
        let hi = GetModuleHandleW(null());
        let cls = wide("WinRustUpdater");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed() });
        let s = ui::scale();
        SCALE.set(s);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: (UW_W * s) as i32, bottom: (UW_H * s) as i32 };
        AdjustWindowRect(&mut r, style, 0);
        let hwnd = CreateWindowExW(0, cls.as_ptr(), wide("WinRust Updater").as_ptr(), style | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, null_mut(), null_mut(), hi, null());
        winrust_common::icons::apply(hwnd, 1);
        DwmSetWindowAttribute(hwnd, 20, &1i32 as *const i32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, 35, &rgb(24, 24, 24) as *const u32 as *const _, 4);
        #[cfg(debug_assertions)]
        let skip_auto_check = demo;
        #[cfg(not(debug_assertions))]
        let skip_auto_check = false;
        if let Some(ver) = apply_now {
            let already = i18n::install::parse_ver(&update::tracked_version())
                .zip(i18n::install::parse_ver(&ver))
                .is_some_and(|(cur, tgt)| cur >= tgt);
            if !already {
                spawn_apply(hwnd, st, ver);
            }
        } else if !skip_auto_check && update::internet_online() {
            spawn_check(hwnd, st);
        }
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
