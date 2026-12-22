//! Expanded area of the existing progress window. A confirmation belongs to one
//! prompt and one selected program. Choosing another program always clears it.
use super::*;
use crate::in_use::{Choice, Lookup, Notice, Owner};
use std::rc::Rc;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action { None, Pause, Cancel, Reply(Choice), Previous, Next, Switch, Close, Confirm, Back }

#[derive(Clone)]
enum Mode { Choose, Confirm, Checking(Rc<Lookup>), Requested, Manual }

#[derive(Clone)]
pub(super) struct Panel {
    pub notice: Notice,
    index: usize,
    mode: Mode,
}

pub(super) unsafe fn resize(hw: HWND, expanded: bool) {
    let mut r = RECT::default();
    GetWindowRect(hw, &mut r);
    let height = ui::sc(if expanded { 420 } else { 236 });
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(MonitorFromWindow(hw, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
        r.top = r.top.min(monitor.rcWork.bottom - height).max(monitor.rcWork.top);
    }
    SetWindowPos(hw, ptr::null_mut(), r.left, r.top, r.right - r.left, height, SWP_NOACTIVATE | SWP_NOZORDER);
}

fn button(rc: RECT, top: i32, index: i32, count: i32) -> RECT {
    let gap = ui::sc(8);
    let width = (rc.right - ui::sc(48) - gap * (count - 1)) / count;
    let left = ui::sc(24) + index * (width + gap);
    RECT { left, top, right: left + width, bottom: top + ui::sc(32) }
}

impl Panel {
    pub fn new(notice: Notice) -> Self { Self { notice, index: 0, mode: Mode::Choose } }

    fn owners(&self) -> &[Owner] { self.notice.owners.as_deref().unwrap_or_default() }

    pub fn buttons(&self, rc: RECT) -> Vec<(Action, RECT, &'static str)> {
        let row = rc.bottom - ui::sc(54);
        let mut buttons = vec![
            (Action::Reply(Choice::Retry), button(rc, row, 0, 4), t!("Повторить", "Retry", ja: "再試行", pt: "Tentar de novo", zh: "重试", cs: "Opakovat", es: "Reintentar", de: "Wiederholen", fr: "Réessayer", tr: "Yeniden dene", tw: "重試", ko: "다시 시도", uk: "Повторити")),
            (Action::Reply(Choice::Skip), button(rc, row, 1, 4), t!("Пропустить", "Skip", ja: "スキップ", pt: "Ignorar", zh: "跳过", cs: "Přeskočit", es: "Omitir", de: "Überspringen", fr: "Ignorer", tr: "Atla", tw: "略過", ko: "건너뛰기", uk: "Пропустити")),
            (Action::Reply(Choice::SkipAll), button(rc, row, 2, 4), t!("Пропустить все", "Skip all", ja: "すべてスキップ", pt: "Ignorar tudo", zh: "全部跳过", cs: "Přeskočit vše", es: "Omitir todo", de: "Alle überspr.", fr: "Tout ignorer", tr: "Tümünü atla", tw: "全部略過", ko: "모두 건너뛰기", uk: "Пропустити все")),
            (Action::Cancel, button(rc, row, 3, 4), t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", cs: "Zrušit", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", ko: "취소", uk: "Скасувати")),
        ];
        let Some(owner) = self.owners().get(self.index) else { return buttons };
        if self.owners().len() > 1 {
            for (action, offset, label) in [(Action::Previous, 64, "‹"), (Action::Next, 24, "›")] {
                let right = rc.right - ui::sc(offset);
                buttons.push((action, RECT { left: right - ui::sc(32), right, top: ui::sc(178), bottom: ui::sc(210) }, label));
            }
        }
        let action = |index| button(rc, row - ui::sc(44), index, 3);
        if owner.has_window() {
            buttons.push((Action::Switch, action(0), t!("Перейти к окну", "Switch to app", ja: "アプリに切替", pt: "Ir para o app", zh: "切换到程序", cs: "Přejít do aplikace", es: "Ir a la aplicación", de: "Zur App", fr: "Voir l’application", tr: "Uygulamaya geç", tw: "切換到程式", ko: "앱으로 전환", uk: "Перейти до вікна")));
        }
        if matches!(self.mode, Mode::Confirm) {
            // A double click on Close lands on Back, never on Confirm.
            buttons.push((Action::Confirm, action(1), t!("Закрыть", "Confirm close", ja: "閉じる", pt: "Confirmar", zh: "确认关闭", cs: "Potvrdit zavření", es: "Confirmar cierre", de: "Schließen", fr: "Confirmer", tr: "Kapatmayı onayla", tw: "確認關閉", ko: "닫기 확인", uk: "Закрити")));
            buttons.push((Action::Back, action(2), t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回", cs: "Zpět", es: "Volver", de: "Zurück", fr: "Retour", tr: "Geri", tw: "返回", ko: "뒤로", uk: "Назад")));
        } else if matches!(self.mode, Mode::Choose) && owner.can_close {
            buttons.push((Action::Close, action(2), t!("Закрыть приложение", "Close app", ja: "アプリを閉じる", pt: "Fechar app", zh: "关闭占用程序", cs: "Zavřít aplikaci", es: "Cerrar aplicación", de: "App schließen", fr: "Fermer l’application", tr: "Uygulamayı kapat", tw: "關閉佔用程式", ko: "앱 닫기", uk: "Закрити програму")));
        }
        buttons
    }

    pub unsafe fn paint(&self, dc: HDC, rc: RECT, hot: Action) {
        let p = ui::pal();
        let pad = ui::sc(24);
        let line = |y, right, s: &str, color| {
            ui::text(dc, s, RECT { left: pad, top: ui::sc(y), right, bottom: ui::sc(y + 22) }, color, DT_LEFT);
        };
        let right = rc.right - pad;
        ui::fill(dc, RECT { left: pad, top: ui::sc(146), right, bottom: ui::sc(147) }, winrust_common::style::mix(p.bg, p.text, 0.15), 0);
        let path = &self.notice.path;
        line(154, right, &path.file_name().unwrap_or(path.as_os_str()).to_string_lossy(), p.text);
        if let Some(owner) = self.owners().get(self.index) {
            let count = self.owners().len();
            let pos = if count > 1 { format!("{}/{}   ", self.index + 1, count) } else { String::new() };
            let label = format!("{pos}{}  (PID {})", owner.name, owner.id.pid);
            line(182, if count > 1 { right - ui::sc(80) } else { right }, &label, p.text);
            match self.mode {
                Mode::Confirm => {
                    line(212, right, t!("Можно потерять несохранённые данные.", "Closing this app may lose unsaved changes.", ja: "アプリを閉じると未保存の変更が失われる場合があります。", pt: "Fechar o app pode causar a perda de alterações não salvas.", zh: "关闭此程序可能会丢失未保存的内容。", cs: "Zavřením aplikace můžete přijít o neuložené změny.", es: "Al cerrar la aplicación, podrías perder los cambios sin guardar.", de: "Beim Schließen können ungespeicherte Änderungen verloren gehen.", fr: "Fermer l’application peut entraîner la perte des modifications non enregistrées.", tr: "Uygulamayı kapatırsanız kaydedilmemiş değişiklikler kaybolabilir.", tw: "關閉此程式可能會遺失尚未儲存的內容。", ko: "앱을 닫으면 저장하지 않은 변경 내용이 손실될 수 있습니다.", uk: "Можна втратити незбережені дані."), p.accent);
                    line(235, right, t!("Лучше перейти в приложение, сохранить и закрыть его.", "Switch to the app first, save your work and close it yourself.", ja: "まずアプリに切り替え、作業を保存してから手動で閉じてください。", pt: "Vá para o app, salve seu trabalho e feche-o manualmente.", zh: "建议先切换到程序，保存内容后自行关闭。", cs: "Přejděte do aplikace, uložte práci a zavřete ji ručně.", es: "Ve a la aplicación, guarda tu trabajo y ciérrala manualmente.", de: "Zur App wechseln, Arbeit speichern und die App selbst schließen.", fr: "Passez à l’application, enregistrez votre travail et fermez-la vous-même.", tr: "Önce uygulamaya geçin, çalışmanızı kaydedip uygulamayı kendiniz kapatın.", tw: "建議先切換到程式，儲存內容後自行關閉。", ko: "먼저 앱으로 전환해 작업을 저장하고 직접 닫으세요.", uk: "Краще перейти до програми, зберегти дані та закрити її самостійно."), p.text);
                }
                Mode::Checking(_) => {
                    line(217, right, t!("Проверка приложения…", "Checking that this app still uses the file…", ja: "アプリがまだファイルを使用中か確認しています…", pt: "Verificando se o app ainda usa o arquivo…", zh: "正在核对程序是否仍占用此文件…", cs: "Ověřuje se, zda aplikace soubor stále používá…", es: "Comprobando si la aplicación aún usa el archivo…", de: "Prüfe, ob die App die Datei noch verwendet…", fr: "Vérification de l’utilisation du fichier par l’application…", tr: "Uygulamanın dosyayı hâlâ kullanıp kullanmadığı denetleniyor…", tw: "正在核對程式是否仍佔用此檔案…", ko: "앱이 아직 파일을 사용 중인지 확인하는 중…", uk: "Перевірка програми…"), p.dim);
                }
                Mode::Requested => {
                    line(217, right, t!("Запрос отправлен. После закрытия нажмите «Повторить».", "Close requested. Once the app closes, choose Retry.", ja: "終了を要求しました。アプリが閉じたら「再試行」を選んでください。", pt: "Fechamento solicitado. Quando o app fechar, clique em “Tentar de novo”.", zh: "已请求关闭。请处理程序的保存提示，关闭后点「重试」。", cs: "Požádáno o zavření. Po zavření aplikace zvolte Opakovat.", es: "Se solicitó el cierre. Cuando se cierre, pulsa «Reintentar».", de: "Schließen angefordert. Danach „Wiederholen“ wählen.", fr: "Fermeture demandée. Une fois l’application fermée, cliquez sur « Réessayer ».", tr: "Kapatma isteği gönderildi. Uygulama kapanınca “Yeniden dene”yi seçin.", tw: "已請求關閉。請處理儲存提示，關閉後點「重試」。", ko: "종료를 요청했습니다. 앱이 닫히면 ‘다시 시도’를 선택하세요.", uk: "Запит надіслано. Коли програма закриється, натисніть «Повторити»."), p.dim);
                }
                Mode::Choose if owner.can_close => {}
                _ => {
                    line(217, right, t!("Закрыть не удалось. Перейдите в приложение и закройте его.", "Cannot close this app here. Switch to it and close it manually.", ja: "ここでは閉じられません。アプリに切り替えて手動で閉じてください。", pt: "Não é possível fechar o app aqui. Vá até ele e feche-o manualmente.", zh: "无法在这里关闭此程序。请切换到程序后手动关闭。", cs: "Zde nelze aplikaci zavřít. Přejděte do ní a zavřete ji ručně.", es: "No se puede cerrar aquí. Ve a la aplicación y ciérrala manualmente.", de: "Hier nicht möglich. Zur App wechseln und sie selbst schließen.", fr: "Fermeture impossible ici. Passez à l’application et fermez-la manuellement.", tr: "Buradan kapatılamıyor. Uygulamaya geçip kendiniz kapatın.", tw: "無法在這裡關閉此程式。請切換到程式後手動關閉。", ko: "여기서는 닫을 수 없습니다. 앱으로 전환해 직접 닫으세요.", uk: "Не вдалося закрити. Перейдіть до програми та закрийте її вручну."), p.dim);
                }
            }
        } else {
            let message = if self.notice.owners.is_some() {
                t!("Приложение не определено.", "Could not identify the app using this file.", ja: "このファイルを使用中のアプリを特定できませんでした。", pt: "Não foi possível identificar o app que usa este arquivo.", zh: "未识别到具体占用程序。", cs: "Nepodařilo se zjistit, která aplikace soubor používá.", es: "No se pudo identificar la aplicación que usa este archivo.", de: "Die App, die diese Datei verwendet, konnte nicht ermittelt werden.", fr: "Impossible d’identifier l’application qui utilise ce fichier.", tr: "Dosyayı kullanan uygulama belirlenemedi.", tw: "未識別出佔用程式。", ko: "이 파일을 사용하는 앱을 확인할 수 없습니다.", uk: "Програму не визначено.")
            } else {
                t!("Поиск приложений…", "Looking for apps using this file…", ja: "このファイルを使用中のアプリを検索しています…", pt: "Procurando apps que usam este arquivo…", zh: "正在查找占用程序…", cs: "Hledají se aplikace, které soubor používají…", es: "Buscando aplicaciones que usan este archivo…", de: "Suche nach Apps, die diese Datei verwenden…", fr: "Recherche des applications qui utilisent ce fichier…", tr: "Dosyayı kullanan uygulamalar aranıyor…", tw: "正在尋找佔用程式…", ko: "이 파일을 사용하는 앱을 찾는 중…", uk: "Пошук програм…")
            };
            line(182, right, message, p.dim);
        }
        for (action, rect, label) in self.buttons(rc) {
            draw_button(dc, rect, label, action == Action::Reply(Choice::Retry), hot == action);
        }
    }

    pub fn back(&mut self) -> bool {
        if !matches!(self.mode, Mode::Confirm | Mode::Checking(_)) { return false; }
        self.mode = Mode::Choose;
        true
    }

    // Recheck the lock after consent. Leaving this panel drops the lookup and
    // its result, so a late response cannot close an app after Cancel or Skip.
    pub fn poll_close(&mut self) -> bool {
        let Mode::Checking(lookup) = &self.mode else { return false };
        let Some(owners) = lookup.poll() else { return false };
        let selected = &self.owners()[self.index];
        self.mode = if owners.iter().any(|o| o.id == selected.id && o.can_close) && selected.request_close() {
            Mode::Requested
        } else {
            Mode::Manual
        };
        true
    }

    pub fn click(&mut self, action: Action) {
        if let Action::Reply(choice) = action { return jobs::answer(self.notice.id, choice); }
        let Some(owner) = self.owners().get(self.index) else { return };
        self.mode = match action {
            Action::Previous | Action::Next => {
                let count = self.owners().len();
                self.index = (self.index + if action == Action::Next { 1 } else { count - 1 }) % count;
                Mode::Choose
            }
            Action::Close if owner.can_close => Mode::Confirm,
            Action::Confirm if matches!(self.mode, Mode::Confirm) => {
                Mode::Checking(Rc::new(Lookup::start(&self.notice.path)))
            }
            Action::Switch if !owner.switch_to() => Mode::Manual,
            _ => Mode::Choose,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_requires_a_distinct_click_and_confirmation_follows_the_selection() {
        let mut panel = Panel::new(Notice { id: 1, path: "a.txt".into(), owners: Some(vec![Owner::sample(), Owner::sample()]) });
        let rc = RECT { right: 484, bottom: 381, ..Default::default() };
        let rect = |p: &Panel, a| p.buttons(rc).into_iter().find(|b| b.0 == a).map(|b| b.1);
        assert!(rect(&panel, Action::Confirm).is_none());
        let close = rect(&panel, Action::Close).unwrap();
        panel.click(Action::Close);
        assert!(rect(&panel, Action::Switch).is_some());
        assert!(rect(&panel, Action::Confirm).unwrap().right < close.left);
        assert_eq!(rect(&panel, Action::Back).unwrap().left, close.left);
        panel.click(Action::Next);
        assert_eq!(panel.index, 1);
        assert!(rect(&panel, Action::Confirm).is_none());
        panel.click(Action::Close);
        assert!(panel.back());
        assert!(rect(&panel, Action::Confirm).is_none());
    }
}
