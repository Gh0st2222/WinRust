//! rust-settings: the rows of every page.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// Lit bars (1..=4) for a WLAN signal quality (0..=100).
pub(super) fn bars(q: u32) -> u32 {
    match q {
        0..=19 => 1,
        20..=44 => 2,
        45..=69 => 3,
        _ => 4,
    }
}

pub(super) fn wifi_note(n: &wifi::Net) -> String {
    use wifi::Sec::*;
    match (n.connected, &n.profile, n.sec) {
        (true, ..) => t!("Подключено  ·  правый клик: отключить, забыть", "Connected  ·  right click: disconnect, forget", ja: "接続済み  ·  右クリック: 切断、削除", pt: "Conectado  ·  botão direito: desconectar, esquecer", zh: "已连接  ·  右键：断开、忘记", es: "Conectado  ·  clic derecho: desconectar, olvidar", de: "Verbunden  ·  Rechtsklick: trennen, entfernen", fr: "Connecté  ·  clic droit\u{00a0}: déconnecter ou oublier", tr: "Bağlı · sağ tık: bağlantıyı kes, unut", tw: "已連線  ·  按右鍵：中斷連線、忘記網路", uk: "Підключено  ·  правий клік: відключити, забути").into(),
        (_, Some(_), _) => t!("Сохранена", "Saved", ja: "保存済み", pt: "Salva", zh: "已保存", es: "Guardada", de: "Gespeichert", fr: "Enregistré", tr: "Kaydedildi", tw: "已儲存", uk: "Збережено").into(),
        (_, _, None) if n.eap.is_some() => t!("Корпоративная (802.1X)  ·  имя и пароль", "Enterprise (802.1X)  ·  user name and password", ja: "エンタープライズ (802.1X)  ·  ユーザー名とパスワード", pt: "Empresarial (802.1X)  ·  nome de usuário e senha", zh: "企业级 (802.1X)  ·  用户名和密码", es: "Empresarial (802.1X)  ·  nombre de usuario y contraseña", de: "Unternehmen (802.1X)  ·  Benutzername und Kennwort", fr: "Entreprise (802.1X)  ·  nom d’utilisateur et mot de passe", tr: "Kurumsal (802.1X) · kullanıcı adı ve parola", tw: "企業版 (802.1X)  ·  使用者名稱與密碼", uk: "Корпоративна (802.1X)  ·  ім'я та пароль").into(),
        (_, _, None) => t!("Корпоративная, сертификатом: не поддерживается", "Enterprise with certificates: not supported", ja: "証明書を使うエンタープライズ: 非対応", pt: "Empresarial com certificados: sem suporte", zh: "证书认证的企业级网络：不支持", es: "Empresarial con certificados: no compatible", de: "Unternehmen mit Zertifikaten: nicht unterstützt", fr: "Entreprise avec certificats\u{00a0}: non pris en charge", tr: "Sertifikalı kurumsal ağ: desteklenmiyor", tw: "不支援使用憑證的企業網路", uk: "Корпоративна, із сертифікатом: не підтримується").into(),
        (_, _, Some(Open | Owe)) => t!("Открытая сеть", "Open network", ja: "オープン ネットワーク", pt: "Rede aberta", zh: "开放网络", es: "Red abierta", de: "Offenes Netzwerk", fr: "Réseau ouvert", tr: "Açık ağ", tw: "開放式網路", uk: "Відкрита мережа").into(),
        (_, _, Some(s)) => {
            let kind = match s {
                Wep { .. } => "WEP",
                Wpa { .. } => "WPA",
                Wpa3 => "WPA3",
                _ => "WPA2",
            };
            tf!("Защищена  ·  {}", "Secured  ·  {}", ja: "セキュリティ保護あり  ·  {}", pt: "Protegida  ·  {}", zh: "已加密  ·  {}", es: "Protegida  ·  {}", de: "Gesichert  ·  {}", fr: "Sécurisé  ·  {}", tr: "Güvenli · {}", tw: "已加密  ·  {}", uk: "Захищена  ·  {}", kind)
        }
    }
}

/// Adapters with their addresses, Wi-Fi on/off, the visible networks, then the system pages for VPN and proxy.
pub(super) fn network_rows() -> Vec<Row> {
    let mut rows = vec![];
    let adapters = net::adapters();
    if !adapters.is_empty() {
        rows.push(Row::Header(t!("Подключения", "Connections", ja: "接続", pt: "Conexões", zh: "连接", es: "Conexiones", de: "Verbindungen", fr: "Connexions", tr: "Bağlantılar", tw: "連線", uk: "Підключення").into()));
    }
    for a in adapters {
        let open = EXPANDED.with_borrow(|e| e.as_deref() == Some(a.name.as_str()));
        let details = if open { a.details() } else { vec![] };
        rows.push(Row::Adapter(a, open));
        rows.extend(details.into_iter().map(|(l, v)| Row::Info(l, v)));
    }
    let radio = wifi::radio();
    RADIO.set(radio);
    if let Some((_, hw)) = radio {
        rows.push(Row::Header("Wi-Fi".into()));
        let label = if hw { "Wi-Fi".into() } else { t!("Wi-Fi выключен кнопкой на устройстве", "Wi-Fi is off by the hardware switch", ja: "Wi-Fi がハードウェア スイッチでオフになっています", pt: "O Wi-Fi está desligado pela chave de hardware", zh: "Wi-Fi 已被硬件开关关闭", es: "El Wi-Fi está apagado con el interruptor físico", de: "Wi-Fi ist über den Hardwareschalter ausgeschaltet", fr: "Le Wi-Fi est désactivé par le commutateur matériel", tr: "Wi-Fi donanım anahtarıyla kapalı", tw: "Wi-Fi 已被硬體開關關閉", uk: "Wi-Fi вимкнено апаратним перемикачем на пристрої").into() };
        rows.push(Row::Switch(label, radio_on, Op::Radio));
        for n in wifi::list().into_iter().take(12) {
            let note = wifi_note(&n);
            rows.push(Row::Wifi(n, note));
        }
        if wifi::DENIED.load(std::sync::atomic::Ordering::Relaxed) {
            rows.push(Row::Info(t!("Список сетей скрыт Windows", "Windows hides the networks", ja: "Windows がネットワークを非表示にしています", pt: "O Windows oculta as redes", zh: "Windows 隐藏了网络列表", es: "Windows oculta las redes", de: "Windows blendet die Netzwerke aus", fr: "Windows masque les réseaux", tr: "Windows ağları gizliyor", tw: "Windows 已隱藏網路清單", uk: "Список мереж приховано Windows").into(), t!("включите геолокацию для приложений", "turn on location for desktop apps", ja: "アプリの位置情報を有効にしてください", pt: "ative a localização para aplicativos", zh: "请为桌面应用开启定位", es: "activa la ubicación para las aplicaciones de escritorio", de: "Standort für Desktop-Apps aktivieren", fr: "activez la localisation pour les applications de bureau", tr: "masaüstü uygulamaları için konumu aç", tw: "請為桌面應用程式開啟位置權限", uk: "увімкніть геолокацію для програм").into()));
        }
        if radio.is_some_and(|r| r.0 && r.1) {
            rows.push(Row::Cycle(t!("Другая сеть…", "Other network…", ja: "その他のネットワーク…", pt: "Outra rede…", zh: "其他网络…", es: "Otra red…", de: "Anderes Netzwerk …", fr: "Autre réseau…", tr: "Diğer ağ…", tw: "其他網路…", uk: "Інша мережа…").into(), String::new, Op::Hidden));
        }
    }
    rows.push(Row::Header(t!("Мобильная точка доступа", "Mobile hotspot", ja: "モバイル ホットスポット", pt: "Hotspot móvel", zh: "移动热点", es: "Punto de acceso móvil", de: "Mobiler Hotspot", fr: "Point d’accès mobile", tr: "Mobil erişim noktası", tw: "行動熱點", uk: "Мобільна точка доступу").into()));
    let hs = hotspot::state();
    let label = if hs.on.is_some() { t!("Раздавать интернет по Wi-Fi", "Share the internet over Wi-Fi", ja: "Wi-Fi でインターネットを共有", pt: "Compartilhar a internet por Wi-Fi", zh: "通过 Wi-Fi 共享网络", es: "Compartir internet por Wi-Fi", de: "Internet über Wi-Fi teilen", fr: "Partager la connexion Internet via le Wi-Fi", tr: "İnterneti Wi-Fi üzerinden paylaş", tw: "透過 Wi-Fi 分享網路", uk: "Роздавати інтернет через Wi-Fi") } else { t!("Точка доступа: нет подключения к интернету для раздачи", "Hotspot: no internet connection to share", ja: "ホットスポット: 共有できるインターネット接続がありません", pt: "Hotspot: sem conexão com a internet para compartilhar", zh: "移动热点：没有可共享的互联网连接", es: "Punto de acceso: no hay conexión a internet para compartir", de: "Hotspot: keine Internetverbindung zum Teilen", fr: "Point d’accès\u{00a0}: aucune connexion Internet à partager", tr: "Erişim noktası: paylaşılacak internet bağlantısı yok", tw: "行動熱點：沒有可分享的網際網路連線", uk: "Точка доступу: немає підключення до інтернету для роздачі") };
    rows.push(Row::Switch(label.into(), hot_on, Op::Hot));
    if hs.on.is_some() {
        rows.push(Row::Cycle(t!("Имя сети", "Network name", ja: "ネットワーク名", pt: "Nome da rede", zh: "网络名称", es: "Nombre de red", de: "Netzwerkname", fr: "Nom du réseau", tr: "Ağ adı", tw: "網路名稱", uk: "Назва мережі").into(), hot_name, Op::HotName));
        rows.push(Row::Cycle(t!("Пароль сети", "Network password", ja: "ネットワーク パスワード", pt: "Senha da rede", zh: "网络密码", es: "Contraseña de red", de: "Netzwerkkennwort", fr: "Mot de passe du réseau", tr: "Ağ parolası", tw: "網路密碼", uk: "Пароль мережі").into(), hot_pass, Op::HotPass));
    }
    if !hs.note.is_empty() {
        rows.push(Row::Info(t!("Последняя ошибка", "Last error", ja: "最後のエラー", pt: "Último erro", zh: "上次错误", es: "Último error", de: "Letzter Fehler", fr: "Dernière erreur", tr: "Son hata", tw: "上次錯誤", uk: "Остання помилка").into(), hs.note));
    }
    rows.push(Row::Header("VPN".into()));
    let vpns = ext::vpns();
    if vpns.is_empty() {
        rows.push(Row::Info(t!("VPN-подключения", "VPN connections", ja: "VPN 接続", pt: "Conexões VPN", zh: "VPN 连接", es: "Conexiones VPN", de: "VPN-Verbindungen", fr: "Connexions VPN", tr: "VPN bağlantıları", tw: "VPN 連線", uk: "VPN-підключення").into(), t!("не настроены", "none set up", ja: "未設定", pt: "nenhuma configurada", zh: "尚未设置", es: "ninguna configurada", de: "keine eingerichtet", fr: "aucune configuration", tr: "henüz ayarlanmamış", tw: "尚未設定", uk: "не налаштовано").into()));
    }
    for v in vpns {
        let state = if v.on { t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線", uk: "Підключено") } else { t!("Отключено", "Disconnected", ja: "切断", pt: "Desconectado", zh: "已断开", es: "Desconectado", de: "Getrennt", fr: "Déconnecté", tr: "Bağlı değil", tw: "已中斷連線", uk: "Відключено") };
        rows.push(Row::Item(v.name.clone(), state.into(), Cmd::Vpn(v)));
    }
    rows.push(Row::Header(t!("Прокси-сервер", "Proxy", ja: "プロキシ", pt: "Proxy", zh: "代理", tw: "Proxy", uk: "Проксі-сервер").into()));
    rows.push(toggle_row(t!("Использовать прокси-сервер", "Use a proxy server", ja: "プロキシ サーバーを使う", pt: "Usar um servidor proxy", zh: "使用代理服务器", es: "Usar un servidor proxy", de: "Proxyserver verwenden", fr: "Utiliser un serveur proxy", tr: "Proxy sunucusu kullan", tw: "使用 Proxy 伺服器", uk: "Використовувати проксі-сервер"), ext::INET, "ProxyEnable", 1, 0));
    rows.push(Row::Cycle(t!("Адрес прокси-сервера", "Proxy address", ja: "プロキシ アドレス", pt: "Endereço do proxy", zh: "代理地址", es: "Dirección del proxy", de: "Proxyadresse", fr: "Adresse du proxy", tr: "Proxy adresi", tw: "Proxy 位址", uk: "Адреса проксі-сервера").into(), ext::proxy_text, Op::Proxy));
    rows.push(Row::Cycle(t!("Скрипт настройки (PAC)", "Setup script (PAC)", ja: "セットアップ スクリプト (PAC)", pt: "Script de configuração (PAC)", zh: "设置脚本 (PAC)", es: "Script de configuración (PAC)", de: "Konfigurationsskript (PAC)", fr: "Script de configuration (PAC)", tr: "Kurulum betiği (PAC)", tw: "設定指令碼 (PAC)", uk: "Скрипт налаштування (PAC)").into(), ext::pac_text, Op::Pac));
    rows
}

pub(super) fn toggle_row(label: &str, key: &'static str, name: &'static str, on_when: u32, default: u32) -> Row {
    Row::Toggle { label: label.into(), key, name, on_when, default }
}

pub(super) fn display_rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let mut rows = vec![head(t!("Дисплеи", "Displays", ja: "ディスプレイ", pt: "Telas", zh: "显示器", es: "Pantallas", de: "Bildschirme", fr: "Écrans", tr: "Ekranlar", tw: "顯示器", ko: "디스플레이", uk: "Дисплеї"))];
    if display::layout().len() > 1 {
        rows.extend((0..4).map(Row::Arrange));
    }
    rows.extend([
        Row::Cycle(t!("Дисплей", "Display", ja: "ディスプレイ", pt: "Tela", zh: "显示器", es: "Pantalla", de: "Bildschirm", fr: "Écran", tr: "Ekran", tw: "顯示器", ko: "디스플레이", uk: "Дисплей").into(), monitor_text, Op::Monitor),
        Row::Cycle(t!("Несколько экранов", "Multiple displays", ja: "複数のディスプレイ", pt: "Várias telas", zh: "多显示器", es: "Varias pantallas", de: "Mehrere Bildschirme", fr: "Écrans multiples", tr: "Birden çok ekran", tw: "多個顯示器", ko: "다중 디스플레이", uk: "Кілька екранів").into(), topo_text, Op::Topology),
        Row::Cycle(t!("Основной дисплей", "Main display", ja: "メイン ディスプレイ", pt: "Tela principal", zh: "主显示器", es: "Pantalla principal", de: "Hauptbildschirm", fr: "Écran principal", tr: "Ana ekran", tw: "主顯示器", ko: "기본 디스플레이", uk: "Основний дисплей").into(), primary_text, Op::Primary),
        head(t!("Выбранный дисплей", "Selected display", ja: "選択したディスプレイ", pt: "Tela selecionada", zh: "所选显示器", es: "Pantalla seleccionada", de: "Ausgewählter Bildschirm", fr: "Écran sélectionné", tr: "Seçili ekran", tw: "選取的顯示器", ko: "선택한 디스플레이", uk: "Вибраний дисплей")),
        Row::Cycle(t!("Разрешение", "Resolution", ja: "解像度", pt: "Resolução", zh: "分辨率", es: "Resolución", de: "Auflösung", fr: "Résolution", tr: "Çözünürlük", tw: "解析度", ko: "해상도", uk: "Роздільна здатність").into(), res_text, Op::Res),
        Row::Cycle(t!("Частота обновления", "Refresh rate", ja: "リフレッシュ レート", pt: "Taxa de atualização", zh: "刷新率", es: "Frecuencia de actualización", de: "Bildwiederholrate", fr: "Fréquence de rafraîchissement", tr: "Yenileme hızı", tw: "重新整理率", ko: "새로 고침 빈도", uk: "Частота оновлення").into(), hz_text, Op::Hz),
        Row::Cycle(t!("Масштаб", "Scale", ja: "拡大縮小", pt: "Escala", zh: "缩放", es: "Escala", de: "Skalierung", fr: "Échelle", tr: "Ölçek", tw: "縮放比例", ko: "배율", uk: "Масштаб").into(), scale_text, Op::Scale),
        Row::Cycle(t!("Ориентация", "Orientation", ja: "向き", pt: "Orientação", zh: "方向", es: "Orientación", de: "Ausrichtung", tr: "Yön", tw: "顯示方向", ko: "화면 방향", uk: "Орієнтація").into(), orient_text, Op::Orient),
        Row::Switch(t!("HDR", "HDR", ja: "HDR", pt: "HDR", zh: "HDR", tw: "HDR", uk: "HDR").into(), hdr_on, Op::Hdr),
    ]);
    // the topbar's bar on a second display, or none there; the main display always keeps its own
    if display::layout().len() > 1 && topbar_installed() {
        rows.push(Row::Switch(t!("Панель задач на этом дисплее", "Taskbar on this display", ja: "このディスプレイにタスクバーを表示", pt: "Barra de tarefas nesta tela", zh: "在此显示器上显示任务栏", es: "Barra de tareas en esta pantalla", de: "Taskleiste auf diesem Bildschirm", fr: "Barre des tâches sur cet écran", tr: "Bu ekranda görev çubuğu", tw: "在此顯示器上顯示工作列", ko: "이 디스플레이에 작업 표시줄 표시", uk: "Панель завдань на цьому дисплеї").into(), bar_here_on, Op::BarHere));
    }
    rows.extend([
        head(t!("Цвет", "Colour", ja: "色", pt: "Cor", zh: "颜色", es: "Color", de: "Farbe", fr: "Couleur", tr: "Renk", tw: "色彩", ko: "색상", uk: "Колір")),
        Row::Cycle(t!("Ночной свет", "Night light", ja: "夜間モード", pt: "Luz noturna", zh: "夜间模式", es: "Luz nocturna", de: "Nachtlicht", fr: "Éclairage nocturne", tr: "Gece ışığı", tw: "夜間光線", ko: "야간 모드", uk: "Нічне світло").into(), ext::night_text, Op::Night),
    ]);
    rows
}

pub(super) fn sound_rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let mut rows = vec![
        head(t!("Вывод", "Output", ja: "出力", pt: "Saída", zh: "输出", es: "Salida", de: "Ausgabe", fr: "Sortie", tr: "Çıkış", tw: "輸出", ko: "출력", uk: "Вивід")),
        Row::Cycle(t!("Устройство вывода", "Output device", ja: "出力デバイス", pt: "Dispositivo de saída", zh: "输出设备", es: "Dispositivo de salida", de: "Ausgabegerät", fr: "Périphérique de sortie", tr: "Çıkış aygıtı", tw: "輸出裝置", ko: "출력 장치", uk: "Пристрій виводу").into(), out_dev_text, Op::OutDev),
        Row::Slider(t!("Громкость", "Volume", ja: "音量", pt: "Volume", zh: "音量", es: "Volumen", de: "Lautstärke", tr: "Ses düzeyi", tw: "音量", ko: "볼륨", uk: "Гучність").into(), audio::Src::Out),
        Row::Switch(t!("Без звука", "Mute", ja: "ミュート", pt: "Silenciar", zh: "静音", es: "Silenciar", de: "Stumm", fr: "Muet", tr: "Sessize al", tw: "靜音", ko: "음소거", uk: "Вимкнути звук").into(), sound_muted, Op::Mute),
        head(t!("Ввод", "Input", ja: "入力", pt: "Entrada", zh: "输入", es: "Entrada", de: "Eingabe", fr: "Entrée", tr: "Giriş", tw: "輸入", ko: "입력", uk: "Введення")),
        Row::Cycle(t!("Устройство ввода", "Input device", ja: "入力デバイス", pt: "Dispositivo de entrada", zh: "输入设备", es: "Dispositivo de entrada", de: "Eingabegerät", fr: "Périphérique d’entrée", tr: "Giriş aygıtı", tw: "輸入裝置", ko: "입력 장치", uk: "Пристрій вводу").into(), in_dev_text, Op::InDev),
        Row::Slider(t!("Микрофон", "Microphone", ja: "マイク", pt: "Microfone", zh: "麦克风", es: "Micrófono", de: "Mikrofon", tr: "Mikrofon", tw: "麥克風", ko: "마이크", uk: "Мікрофон").into(), audio::Src::Mic),
        Row::Switch(t!("Микрофон выключен", "Microphone muted", ja: "マイクをミュート中", pt: "Microfone silenciado", zh: "麦克风已静音", es: "Micrófono silenciado", de: "Mikrofon stummgeschaltet", fr: "Microphone coupé", tr: "Mikrofon sessizde", tw: "麥克風已靜音", ko: "마이크 음소거", uk: "Мікрофон вимкнено").into(), mic_muted, Op::MicMute),
        head(t!("Громкость приложений", "Volume per app", ja: "アプリごとの音量", pt: "Volume por app", zh: "应用音量", es: "Volumen por aplicación", de: "Lautstärke pro App", fr: "Volume par application", tr: "Uygulama başına ses düzeyi", tw: "應用程式音量", ko: "앱별 볼륨", uk: "Гучність програм")),
    ];
    let apps = audio::apps();
    if apps.is_empty() {
        rows.push(Row::Info(t!("Приложения со звуком", "Apps with sound", ja: "音を出しているアプリ", pt: "Apps com som", zh: "正在发声的应用", es: "Aplicaciones con sonido", de: "Apps mit Ton", fr: "Applications avec du son", tr: "Ses kullanan uygulamalar", tw: "正在播放音效的應用程式", uk: "Програми зі звуком").into(), t!("сейчас нет", "none right now", ja: "現在なし", pt: "nenhum no momento", zh: "当前没有", es: "ninguna por ahora", de: "derzeit keine", fr: "aucune pour le moment", tr: "şu anda yok", tw: "目前無項目", uk: "зараз немає").into()));
    }
    rows.extend(apps.into_iter().map(|(pid, name)| Row::Slider(name, audio::Src::App(pid))));
    rows
}

pub(super) fn power_rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    [
        vec![
            head(t!("Питание", "Power", ja: "電源", pt: "Energia", zh: "电源", es: "Energía", de: "Energie", fr: "Alimentation", tr: "Güç", tw: "電源", ko: "전원", uk: "Живлення")),
            Row::Cycle(t!("Батарея", "Battery", ja: "バッテリー", pt: "Bateria", zh: "电池", es: "Batería", de: "Akku", fr: "Batterie", tr: "Pil", tw: "電池", ko: "배터리", uk: "Батарея").into(), power::battery_text, Op::Nop),
            Row::Cycle(t!("Схема питания", "Power plan", ja: "電源プラン", pt: "Plano de energia", zh: "电源计划", es: "Plan de energía", de: "Energiesparplan", fr: "Mode de gestion de l’alimentation", tr: "Güç planı", tw: "電源計畫", ko: "전원 관리 옵션", uk: "Схема живлення").into(), power::plan_text, Op::Plan),
            Row::Cycle(t!("Отключать экран через", "Turn screen off after", ja: "ディスプレイの電源を切るまでの時間", pt: "Desligar a tela após", zh: "在此时间后关闭屏幕", es: "Apagar la pantalla después de", de: "Bildschirm ausschalten nach", fr: "Éteindre l’écran après", tr: "Ekranı şu süre sonra kapat", tw: "關閉螢幕時間", ko: "화면 끄기", uk: "Вимикати екран через").into(), screen_text, Op::Screen),
            Row::Cycle(t!("Переходить в сон через", "Sleep after", ja: "スリープするまでの時間", pt: "Suspender após", zh: "在此时间后进入睡眠", es: "Suspender después de", de: "Energiesparmodus nach", fr: "Mise en veille après", tr: "Şu süre sonra uykuya geç", tw: "進入睡眠時間", ko: "절전 모드 전환", uk: "Переходити в сон через").into(), sleep_text, Op::Sleep),
        ],
        power::lid_actions().map_or_else(Vec::new, |actions| vec![
            Row::Cycle(t!("Действие при закрытии крышки (от батареи)", "Lid close action (on battery)", ja: "カバーを閉じたときの動作（バッテリー使用時）", pt: "Ação ao fechar a tampa (na bateria)", cs: "Akce při zavření víka (na baterii)", es: "Acción al cerrar la tapa (con batería)", de: "Aktion beim Zuklappen (Akkubetrieb)", tr: "Kapak kapatma eylemi (pilde)", tw: "闔上蓋子時的動作（使用電池）", ko: "덮개를 닫을 때 수행할 작업(배터리 사용)", zh: "合上盖子时的操作（使用电池）", fr: "Action à la fermeture du capot (sur batterie)", uk: "Дія під час закриття кришки (від батареї)").into(), || power::lid_text(true), Op::Lid { battery: true, actions }),
            Row::Cycle(t!("Действие при закрытии крышки (от сети)", "Lid close action (plugged in)", ja: "カバーを閉じたときの動作（電源接続時）", pt: "Ação ao fechar a tampa (na tomada)", cs: "Akce při zavření víka (při napájení ze sítě)", es: "Acción al cerrar la tapa (con corriente)", de: "Aktion beim Zuklappen (Netzbetrieb)", tr: "Kapak kapatma eylemi (prize takılı)", tw: "闔上蓋子時的動作（接通電源）", ko: "덮개를 닫을 때 수행할 작업(전원 연결)", zh: "合上盖子时的操作（接通电源）", fr: "Action à la fermeture du capot (sur secteur)", uk: "Дія під час закриття кришки (від мережі)").into(), || power::lid_text(false), Op::Lid { battery: false, actions }),
        ]),
        vec![
            head(t!("Хранилище", "Storage", ja: "ストレージ", pt: "Armazenamento", zh: "存储", es: "Almacenamiento", de: "Speicher", fr: "Stockage", tr: "Depolama", tw: "儲存空間", uk: "Сховище")),
            toggle_row(t!("Контроль памяти (автоочистка)", "Storage Sense (auto cleanup)", ja: "ストレージ センサー (自動クリーンアップ)", pt: "Sensor de Armazenamento (limpeza automática)", zh: "存储感知（自动清理）", es: "Sensor de almacenamiento (limpieza automática)", de: "Speicheroptimierung (automatische Bereinigung)", fr: "Storage Sense (nettoyage automatique)", tr: "Akıllı Depolama (otomatik temizlik)", tw: "儲存空間感知器（自動清理）", uk: "Контроль пам'яті (автоочищення)"), STORAGE_SENSE, "01", 1, 0),
        ],
        power::drives()
            .into_iter()
            .map(|(l, free, total)| {
                // "Drive C: · Samsung SSD 990 PRO 2TB · SSD": the disk's model and type when Windows reports them
                let drive = drive_name(l);
                let label = match disk::text(l, total) {
                    Some(d) => format!("{drive} · {d}"),
                    None => drive,
                };
                Row::Info(label, tf!("{} свободно из {}", "{} free of {}", ja: "{} 空き / {}", pt: "{} livres de {}", zh: "{} 可用，共 {}", es: "{} libres de {}", de: "{} frei von {}", fr: "{} libres sur {}", tr: "{} boş / {} toplam", tw: "可用 {}，共 {}", uk: "{} вільно з {}", power::size(free), power::size(total)))
            })
            .collect(),
        vec![
            head(t!("Очистка диска", "Disk cleanup", ja: "ディスク クリーンアップ", pt: "Limpeza de disco", zh: "磁盘清理", es: "Limpeza de disco", de: "Datenträgerbereinigung", fr: "Nettoyage de disque", tr: "Disk temizleme", tw: "磁碟清理", uk: "Очищення диска")),
            Row::Item(t!("Временные файлы (старше суток)", "Temporary files (older than a day)", ja: "一時ファイル (1 日以上前)", pt: "Arquivos temporários (com mais de um dia)", zh: "临时文件（超过一天）", es: "Archivos temporales (de más de un día)", de: "Temporäre Dateien (älter als ein Tag)", fr: "Fichiers temporaires (de plus d’un jour)", tr: "Geçici dosyalar (bir günden eski)", tw: "暫存檔案（超過一天）", uk: "Тимчасові файли (старші за добу)").into(), ext::temp_text(), Cmd::CleanTemp),
            Row::Item(t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站", es: "Papelera de reciclaje", de: "Papierkorb", fr: "Corbeille", tr: "Geri Dönüşüm Kutusu", tw: "資源回收筒", ko: "휴지통", uk: "Кошик").into(), ext::bin_text(), Cmd::EmptyBin),
        ],
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(super) fn bt_rows() -> Vec<Row> {
    let s = bt::state();
    let head = |x: &str| Row::Header(x.into());
    let label = if s.bt.is_some() { "Bluetooth".into() } else { t!("Bluetooth: адаптера нет", "Bluetooth: no adapter", ja: "Bluetooth: アダプターなし", pt: "Bluetooth: sem adaptador", zh: "蓝牙：没有适配器", es: "Bluetooth: no hay adaptador", de: "Bluetooth: kein Adapter", fr: "Bluetooth\u{00a0}: aucun adaptateur", tr: "Bluetooth: bağdaştırıcı yok", tw: "藍牙：找不到介面卡", uk: "Bluetooth: адаптера немає").into() };
    let mut rows = vec![head("Bluetooth"), Row::Switch(label, bt_on, Op::Bt), Row::Switch(t!("Режим «в самолёте»", "Airplane mode", ja: "機内モード", pt: "Modo avião", zh: "飞行模式", es: "Modo avión", de: "Flugzeugmodus", fr: "Mode avion", tr: "Uçak modu", tw: "飛航模式", uk: "Режим польоту").into(), air_on, Op::Air)];
    if s.bt == Some(true) {
        rows.push(head(t!("Сопряжённые устройства", "Paired devices", ja: "ペアリング済みデバイス", pt: "Dispositivos pareados", zh: "已配对设备", es: "Dispositivos emparejados", de: "Gekoppelte Geräte", fr: "Appareils associés", tr: "Eşleştirilmiş aygıtlar", tw: "已配對裝置", uk: "Сполучені пристрої")));
        if s.paired.is_empty() {
            rows.push(Row::Info(t!("Устройства", "Devices", ja: "デバイス", pt: "Dispositivos", zh: "设备", es: "Dispositivos", de: "Geräte", fr: "Appareils", tr: "Aygıtlar", tw: "裝置", uk: "Пристрої").into(), t!("нет", "none", ja: "なし", pt: "nenhum", zh: "无", es: "ninguno", de: "keine", fr: "aucun", tr: "yok", tw: "無", uk: "немає").into()));
        }
        for d in &s.paired {
            let st = if d.connected { t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線", uk: "Підключено") } else { t!("Сопряжено", "Paired", ja: "ペアリング済み", pt: "Pareado", zh: "已配对", es: "Emparejado", de: "Gekoppelt", fr: "Associé", tr: "Eşleştirildi", tw: "已配對", uk: "Сполучено") };
            rows.push(Row::Item(d.name.clone(), st.into(), Cmd::BtDevice(d.id.clone())));
        }
        rows.push(head(t!("Устройства поблизости", "Nearby devices", ja: "近くのデバイス", pt: "Dispositivos próximos", zh: "附近的设备", es: "Dispositivos cercanos", de: "Geräte in der Nähe", fr: "Appareils à proximité", tr: "Yakındaki aygıtlar", tw: "附近的裝置", uk: "Пристрої поблизу")));
        rows.push(Row::Item(t!("Найти устройства", "Find devices", ja: "デバイスを検索", pt: "Procurar dispositivos", zh: "查找设备", es: "Buscar dispositivos", de: "Geräte suchen", fr: "Rechercher des appareils", tr: "Aygıtları bul", tw: "尋找裝置", uk: "Знайти пристрої").into(), if s.scanning { t!("поиск…", "searching…", ja: "検索中…", pt: "procurando…", zh: "正在搜索…", es: "buscando…", de: "Suche läuft …", fr: "recherche…", tr: "aranıyor…", tw: "正在搜尋…", uk: "пошук…").into() } else { String::new() }, Cmd::BtScan));
        for d in s.nearby.iter().filter(|d| !s.paired.iter().any(|p| p.id == d.id)) {
            rows.push(Row::Item(d.name.clone(), t!("Сопрячь", "Pair", ja: "ペアリング", pt: "Parear", zh: "配对", es: "Emparejar", de: "Koppeln", fr: "Associer", tr: "Eşleştir", tw: "配對", uk: "Сполучити").into(), Cmd::BtPair(d.id.clone())));
        }
        // Explorer's tray icon for this is gone without Explorer (#341)
        rows.push(head(t!("Передача файлов", "File transfer", ja: "ファイル転送", pt: "Transferência de arquivos", zh: "文件传输", es: "Transferencia de archivos", de: "Dateiübertragung", fr: "Transfert de fichiers", tr: "Dosya aktarımı", tw: "檔案傳輸", uk: "Передача файлів")));
        rows.push(Row::Item(t!("Отправить файлы", "Send files", ja: "ファイルを送信", pt: "Enviar arquivos", zh: "发送文件", es: "Enviar archivos", de: "Dateien senden", fr: "Envoyer des fichiers", tr: "Dosya gönder", tw: "傳送檔案", uk: "Надіслати файли").into(), String::new(), Cmd::BtFiles("-send")));
        rows.push(Row::Item(t!("Получить файлы", "Receive files", ja: "ファイルを受信", pt: "Receber arquivos", zh: "接收文件", es: "Recibir archivos", de: "Dateien empfangen", fr: "Recevoir des fichiers", tr: "Dosya al", tw: "接收檔案", uk: "Отримати файли").into(), String::new(), Cmd::BtFiles("-receive")));
    }
    rows
}

/// Version, size and install date, whatever of them the program registered (#357).
pub(super) fn app_info(a: &ext::App) -> String {
    let size = if a.kb == 0 { String::new() } else { format!("{:.1} MB", a.kb as f64 / 1024.0) };
    let d = &a.date;
    let date = if d.len() == 8 && d.bytes().all(|c| c.is_ascii_digit()) { format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]) } else { String::new() };
    [a.version.clone(), size, date].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

pub(super) fn filter_apps(a: &mut App, text: &str) {
    a.app_query = text.trim().to_lowercase();
    // A different app can now occupy the same row. Require a fresh confirmation.
    (a.scroll, a.hover, a.armed) = (0, None, None);
}

pub(super) fn apps_rows(apps: &[ext::App], query: &str, by_date: bool) -> Vec<Row> {
    let mut list: Vec<_> = apps.iter().filter(|a| query.is_empty() || a.search_name.contains(query)).collect();
    let count = if query.is_empty() { apps.len().to_string() } else { format!("{} / {}", list.len(), apps.len()) };
    let mut rows = vec![Row::Header(tf!("Установленные программы: {}", "Installed programs: {}", ja: "インストール済みのプログラム: {}", pt: "Programas instalados: {}", zh: "已安装程序：{}", es: "Programas instalados: {}", de: "Installierte Programme: {}", fr: "Programmes installés\u{00a0}: {}", tr: "Kurulu programlar: {}", tw: "已安裝程式：{}", uk: "Установлені програми: {}", count))];
    let order = if by_date { t!("по дате установки", "install date", ja: "インストール日", pt: "data de instalação", zh: "安装日期", es: "fecha de instalación", de: "nach Installationsdatum", fr: "date d’installation", tr: "kurulum tarihi", tw: "安裝日期", uk: "за датою встановлення") } else { t!("по имени", "name", ja: "名前", pt: "nome", zh: "名称", es: "nombre", de: "nach Name", fr: "nom", tr: "ad", tw: "名稱", uk: "за назвою") };
    rows.push(Row::Item(t!("Сортировка", "Sort by", ja: "並べ替え", pt: "Classificar por", zh: "排序方式", es: "Ordenar por", de: "Sortieren nach", fr: "Trier par", tr: "Sırala", tw: "排序方式", uk: "Сортування").into(), order.into(), Cmd::AppsSort));
    if list.is_empty() && !query.is_empty() {
        rows.push(Row::Info(t!("Ничего не найдено", "No matching apps", ja: "該当するアプリはありません", pt: "Nenhum aplicativo encontrado", zh: "没有匹配的应用", es: "No se encontraron aplicaciones", de: "Keine passenden Apps", fr: "Aucune application trouvée", tr: "Eşleşen uygulama yok", tw: "沒有符合的應用程式", ko: "일치하는 앱 없음", uk: "Нічого не знайдено").into(), String::new()));
    }
    if by_date {
        list.sort_by(|a, b| b.date.cmp(&a.date)); // newest first, undated last
    }
    rows.extend(list.into_iter().map(|a| Row::Item(a.name.clone(), app_info(a), Cmd::Uninstall(a.uninstall.clone(), a.icon.clone()))));
    rows
}

pub(super) fn wu_rows() -> Vec<Row> {
    let s = wu::state();
    let found = s.found.clone().unwrap_or_default();
    let status = match (&s.busy, &s.found) {
        (Some(b), _) => b.clone(),
        (_, None) => t!("Ещё не проверялось", "Not checked yet", ja: "まだ確認していません", pt: "Ainda não verificado", zh: "尚未检查", es: "Aún sin comprobar", de: "Noch nicht geprüft", fr: "Pas encore vérifié", tr: "Henüz kontrol edilmedi", tw: "尚未檢查", uk: "Ще не перевірялося").into(),
        (_, Some(_)) if wu::available(&found) == 0 => t!("Всё установлено", "Up to date", ja: "最新の状態です", pt: "Atualizado", zh: "已是最新", es: "Al día", de: "Auf dem neuesten Stand", fr: "À jour", tr: "Güncel", tw: "已是最新狀態", uk: "Усе встановлено").into(),
        (_, Some(_)) => tf!("Доступно обновлений: {}", "Updates available: {}", ja: "利用可能な更新プログラム: {}", pt: "Atualizações disponíveis: {}", zh: "可用更新：{}", es: "Actualizaciones disponibles: {}", de: "Verfügbare Updates: {}", fr: "Mises à jour disponibles\u{00a0}: {}", tr: "Mevcut güncellemeler: {}", tw: "有可用更新：{}", uk: "Доступно оновлень: {}", wu::available(&found)),
    };
    let mut rows = vec![Row::Header(t!("Центр обновления Windows", "Windows Update", ja: "Windows Update", pt: "Windows Update", zh: "Windows 更新", tw: "Windows Update", uk: "Центр оновлення Windows").into()), Row::Info(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態", uk: "Стан").into(), status)];
    if !s.note.is_empty() {
        rows.push(Row::Info(t!("Результат", "Result", ja: "結果", pt: "Resultado", zh: "结果", es: "Resultado", de: "Ergebnis", fr: "Résultat", tr: "Sonuç", tw: "結果", uk: "Результат").into(), s.note.clone()));
    }
    for f in found.iter().filter(|f| !f.optional).take(30) {
        rows.push(Row::Info(t!("Обновление", "Update", ja: "更新", pt: "Atualizar", zh: "更新", es: "Actualizar", fr: "Mettre à jour", tr: "Güncelle", tw: "更新", uk: "Оновлення").into(), f.title.clone()));
    }
    let idle = s.busy.is_none();
    if idle {
        rows.push(Row::Item(t!("Проверить наличие обновлений", "Check for updates", ja: "更新プログラムのチェック", pt: "Verificar atualizações", zh: "检查更新", es: "Buscar actualizaciones", de: "Nach Updates suchen", fr: "Rechercher des mises à jour", tr: "Güncellemeleri denetle", tw: "檢查更新", uk: "Перевірити наявність оновлень").into(), String::new(), Cmd::Check));
        if wu::available(&found) > 0 {
            rows.push(Row::Item(t!("Скачать и установить", "Download and install", ja: "ダウンロードしてインストール", pt: "Baixar e instalar", zh: "下载并安装", es: "Descargar e instalar", de: "Herunterladen und installieren", fr: "Télécharger et installer", tr: "İndir ve yükle", tw: "下載並安裝", uk: "Завантажити та встановити").into(), t!("нужны права администратора", "needs administrator rights", ja: "管理者権限が必要です", pt: "requer direitos de administrador", zh: "需要管理员权限", es: "necesita permisos de administrador", de: "erfordert Administratorrechte", fr: "droits d’administrateur requis", tr: "yönetici izni gerekiyor", tw: "需要系統管理員權限", uk: "потрібні права адміністратора").into(), Cmd::Install));
        }
    }
    // the optional ones, as the Settings app's "Optional updates": nothing is picked until the user picks it
    let group = |driver: bool| found.iter().filter(move |f| f.optional && f.driver == driver);
    for (driver, name) in [(true, t!("Обновления драйверов", "Driver updates", ja: "ドライバー更新プログラム", pt: "Atualizações de driver", zh: "驱动程序更新", tw: "驅動程式更新", uk: "Оновлення драйверів")), (false, t!("Другие обновления", "Other updates", ja: "その他の更新プログラム", pt: "Outras atualizações", zh: "其他更新", tw: "其他更新", uk: "Інші оновлення"))] {
        let n = group(driver).count();
        if n > 0 {
            rows.push(Row::Header(format!("{name} ({n})")));
            rows.extend(group(driver).take(30).map(|f| Row::Optional(f.id.clone(), f.title.clone(), s.picked.contains(&f.id))));
        }
    }
    if idle && found.iter().any(|f| f.optional) {
        let picked = s.picked.len();
        let label = t!("Установить выбранные", "Install selected", ja: "選択した項目をインストール", pt: "Instalar selecionadas", zh: "安装所选更新", tw: "安裝所選項目", uk: "Установити вибрані");
        rows.push(if picked == 0 {
            Row::Info(label.into(), t!("отметьте нужные обновления", "select the updates you want", ja: "インストールする更新プログラムを選択してください", pt: "selecione as atualizações desejadas", zh: "选择要安装的更新", tw: "勾選您要安裝的更新", uk: "виберіть потрібні оновлення").into())
        } else {
            Row::Item(label.into(), tf!("выбрано: {}", "selected: {}", ja: "選択: {}", pt: "selecionadas: {}", zh: "已选择：{}", tw: "已選取：{}", uk: "вибрано: {}", picked), Cmd::InstallPicked)
        });
    }
    rows
}

pub(super) fn menu_rows() -> Vec<Row> {
    let list = menu::entries();
    let mut rows = vec![
        Row::Header(t!("Пункты программ в меню правой кнопки", "What programs add to the right-click menu", ja: "プログラムが右クリック メニューに追加する項目", pt: "O que os programas adicionam ao menu do botão direito", zh: "程序添加到右键菜单的项目", es: "Lo que los programas añaden al menú contextual", de: "Was Programme zum Rechtsklick-Menü hinzufügen", fr: "Quels programmes ajoutent des éléments au menu contextuel", tr: "Programların sağ tık menüsüne ekledikleri", tw: "程式新增至右鍵選單的項目", uk: "Пункти програм у меню правої кнопки").into()),
        Row::Info(t!("Когда подействует", "Takes effect", ja: "反映されるタイミング", pt: "Quando vale", zh: "生效时间", es: "Se aplica", de: "Wirksam", fr: "Prise en compte", tr: "Şu zaman uygulanır", tw: "生效時機", uk: "Коли подіє").into(), t!("после перезапуска проводника или входа", "after the file manager restarts or you sign in again", ja: "ファイル マネージャーの再起動か再サインイン後", pt: "após reiniciar o gerenciador de arquivos ou entrar de novo", zh: "重启文件管理器或重新登录后", es: "cuando se reinicia el administrador de archivos o vuelves a iniciar sesión", de: "nach einem Neustart des Dateimanagers oder erneuter Anmeldung", fr: "après le redémarrage du gestionnaire de fichiers ou une nouvelle ouverture de session", tr: "dosya yöneticisi yeniden başlayınca veya tekrar oturum açınca", tw: "重新啟動檔案管理器或重新登入後", uk: "після перезапуску Провідника або повторного входу").into()),
    ];
    rows.extend(list.into_iter().map(Row::Menu));
    rows
}

pub(super) fn shortcuts_rows() -> Vec<Row> {
    use winrust_common::shortcuts::{self as sc, TOOLS};
    let installed = sc::tool_exe().is_some();
    let custom = sc::ALL.iter().filter(|&&a| sc::get(a) != a.default()).count();
    let status = if custom == 0 {
        t!("По умолчанию", "Defaults", ja: "既定", pt: "Padrão", zh: "默认", tw: "預設", uk: "За замовчуванням").into()
    } else {
        tf!("Изменено: {}", "Modified: {}", ja: "変更: {}", pt: "Alterados: {}", zh: "已修改：{}", tw: "已修改：{}", uk: "Змінено: {}", custom)
    };
    let action_label = if installed {
        t!("Открыть настройку клавиш…", "Open WinRust Shortcuts…", ja: "ショートカット設定を開く…", pt: "Abrir Atalhos da WinRust…", zh: "打开快捷键设置工具…", tw: "開啟 WinRust 快速鍵…", uk: "Відкрити налаштування клавіш…")
    } else {
        t!("Открыть shortcuts.txt в Блокноте…", "Edit shortcuts.txt in Notepad…", ja: "メモ帳で shortcuts.txt を編集…", pt: "Editar shortcuts.txt no Bloco de Notas…", zh: "用记事本编辑 shortcuts.txt…", tw: "以記事本編輯 shortcuts.txt…", uk: "Відкрити shortcuts.txt у Блокноті…")
    };
    let mut rows = vec![
        Row::Item(action_label.into(), status, Cmd::OpenShortcuts(None)),
        Row::Info(
            t!("Когда подействует", "Takes effect", ja: "反映されるタイミング", pt: "Quando vale", zh: "生效时间", tw: "生效時機", uk: "Коли подіє").into(),
            t!("сразу в запущенных инструментах, перезапуск не нужен", "immediately in running tools, no restart needed", ja: "実行中のツールに即座に反映（再起動不要）", pt: "imediatamente nas ferramentas abertas, sem reiniciar", zh: "在运行中的工具里立即生效，无需重启", tw: "立即套用至執行中的工具，無需重新啟動", uk: "одразу в запущених інструментах, перезапуск не потрібен").into(),
        ),
    ];
    let tools: Vec<_> = TOOLS.into_iter().filter(|t| t.is_installed()).collect();
    if tools.is_empty() {
        rows.push(Row::Info(t!("Установленные инструменты", "Installed tools", ja: "インストール済みツール", pt: "Ferramentas instaladas", zh: "已安装工具", tw: "已安裝的工具", uk: "Установлені інструменти").into(), t!("Не найдены", "None found", ja: "見つかりません", pt: "Nenhuma encontrada", zh: "未找到", tw: "找不到項目", uk: "Не знайдено").into()));
        return rows;
    }
    for tool in tools {
        rows.push(Row::Header(tool.name().into()));
        for &act in &sc::ALL {
            if act.tool() == tool {
                rows.push(Row::Item(act.label().into(), sc::get(act).display(), Cmd::OpenShortcuts(Some(tool.id()))));
            }
        }
    }
    rows
}

/// The rows of the pages that change by themselves; the others are built once.
pub(super) fn dynamic(page: usize, apps: &mut Option<Vec<ext::App>>) -> Option<Vec<Row>> {
    match page {
        0 => Some(display_rows()),
        1 => Some(sound_rows()),
        2 => Some(power_rows()),
        NET_PAGE => Some(network_rows()),
        BT_PAGE => Some(bt_rows()),
        APPS_PAGE => {
            let list = apps.get_or_insert_with(ext::programs);
            Some(APP.with_borrow(|a| apps_rows(list, &a.app_query, BY_DATE.load(std::sync::atomic::Ordering::Relaxed))))
        }
        WU_PAGE => Some(wu_rows()),
        DEFAULT_APPS_PAGE => Some(default_apps::rows()),
        MENU_PAGE => Some(menu_rows()),
        SECURITY_PAGE => Some(security::rows()),
        SHORTCUTS_PAGE => Some(shortcuts_rows()),
        WINRUST_UPDATE_PAGE => Some(winrust_update_rows()),
        _ => None,
    }
}

/// The processor model from the registry ("" when Windows does not say).
pub(super) fn cpu_name() -> String {
    sys::string(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").map(|s| s.trim().to_string()).unwrap_or_default()
}

/// RelationProcessorCore records among the relationships of a GetLogicalProcessorInformationEx buffer.
pub(super) fn core_records(rels: &[i32]) -> u32 {
    rels.iter().filter(|&&r| r == RelationProcessorCore).count() as u32
}

/// Physical cores, counted from the RelationProcessorCore records (0 when the call fails).
pub(super) fn cpu_cores() -> u32 {
    let mut len = 0u32;
    unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut len) };
    if len == 0 {
        return 0;
    }
    let mut buf = vec![0u8; len as usize];
    if unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, buf.as_mut_ptr().cast(), &mut len) } == 0 {
        return 0;
    }
    // records are as long as their Size says, shorter than the struct (a core's is 48 bytes, the struct 80): read only the
    // Relationship and Size at the head of each, or the last core is lost
    let (mut rels, mut off) = (vec![], 0usize);
    let field = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
    while off + 8 <= len as usize {
        let size = field(off + 4) as usize;
        if size < 8 || off + size > len as usize {
            break;
        }
        rels.push(field(off) as i32);
        off += size;
    }
    core_records(&rels)
}

/// Logical processors on the machine, across all processor groups (0 when the call fails).
pub(super) fn logical_processors() -> u32 {
    use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
}

/// "Intel Core i7 (ядер: 8, логических процессоров: 16)"; a count the system did not give is left out.
pub(super) fn cpu_text(name: &str, cores: u32, logical: u32) -> String {
    let name = if name.trim().is_empty() { "?" } else { name };
    match (cores, logical) {
        (0, 0) => name.to_string(),
        (c, 0) => tf!("{} (ядер: {})", "{} (cores: {})", ja: "{} (コア: {})", pt: "{} (núcleos: {})", zh: "{}（核心：{}）", es: "{} (núcleos: {})", de: "{} (Kerne: {})", fr: "{} (cœurs : {})", tr: "{} (çekirdek: {})", tw: "{}（核心：{}）", uk: "{} (ядер: {})", name, c),
        (0, l) => tf!("{} (логических процессоров: {})", "{} (logical processors: {})", ja: "{} (論理プロセッサ: {})", pt: "{} (processadores lógicos: {})", zh: "{}（逻辑处理器：{}）", es: "{} (procesadores lógicos: {})", de: "{} (logische Prozessoren: {})", fr: "{} (processeurs logiques : {})", tr: "{} (mantıksal işlemci: {})", tw: "{}（邏輯處理器：{}）", uk: "{} (логічних процесорів: {})", name, l),
        (c, l) => tf!("{} (ядер: {}, логических процессоров: {})", "{} (cores: {}, logical processors: {})", ja: "{} (コア: {}、論理プロセッサ: {})", pt: "{} (núcleos: {}, processadores lógicos: {})", zh: "{}（核心：{}，逻辑处理器：{}）", es: "{} (núcleos: {}, procesadores lógicos: {})", de: "{} (Kerne: {}, logische Prozessoren: {})", fr: "{} (cœurs : {}, processeurs logiques : {})", tr: "{} (çekirdek: {}, mantıksal işlemci: {})", tw: "{}（核心：{}，邏輯處理器：{}）", uk: "{} (ядер: {}, логічних процесорів: {})", name, c, l),
    }
}

/// "Диск C:", the name of a drive's row (System and About).
fn drive_name(l: char) -> String {
    tf!("Диск {}:", "Drive {}:", ja: "ドライブ {}:", pt: "Unidade {}:", zh: "驱动器 {}:", es: "Unidad {}:", de: "Laufwerk {}:", fr: "Lecteur {}\u{00a0}:", tr: "Sürücü {}:", tw: "磁碟機 {}:", uk: "Диск {}:", l)
}

/// "300.0 GB из 500.0 GB занято" for one fixed drive.
pub(super) fn drive_used(free: u64, total: u64) -> String {
    tf!("{} из {} занято", "{} of {} used", ja: "{} 中 {} を使用", pt: "{} de {} usado", zh: "已用 {} / 共 {}", es: "{} de {} en uso", de: "{} von {} belegt", fr: "{} sur {} utilisés", tr: "{} dolu / {} toplam", tw: "已用 {} / 共 {}", uk: "{} із {} зайнято", power::size(total.saturating_sub(free)), power::size(total))
}

/// The Storage section of About: one row per fixed drive with how much of it is used.
pub(super) fn about_storage_rows() -> Vec<Row> {
    let drives = power::drives();
    if drives.is_empty() {
        return vec![];
    }
    let mut rows = vec![Row::Header(t!("Хранилище", "Storage", ja: "ストレージ", pt: "Armazenamento", zh: "存储", es: "Almacenamiento", de: "Speicher", fr: "Stockage", tr: "Depolama", tw: "儲存空間", uk: "Сховище").into())];
    rows.extend(drives.into_iter().map(|(l, free, total)| Row::Info(drive_name(l), drive_used(free, total))));
    rows
}

pub(super) fn pages() -> Vec<Page> {
    let reg = |n| sys::string(HKEY_LOCAL_MACHINE, NT, n).unwrap_or_default();
    let build: u32 = reg("CurrentBuild").parse().unwrap_or(0);
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let ram = if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 { gb(mem.ullTotalPhys) } else { "?".into() };
    let cpu = cpu_text(&cpu_name(), cpu_cores(), logical_processors());
    let head = |s: &str| Row::Header(s.into());
    vec![
        Page { title: t!("Экран", "Display", ja: "ディスプレイ", pt: "Tela", zh: "显示器", es: "Pantalla", de: "Bildschirm", fr: "Écran", tr: "Ekran", tw: "顯示器", ko: "디스플레이", uk: "Екран").into(), rows: display_rows() },
        Page { title: t!("Звук", "Sound", ja: "サウンド", pt: "Som", zh: "声音", es: "Sonido", fr: "Son", tr: "Ses", tw: "音效", ko: "소리", uk: "Звук").into(), rows: sound_rows() },
        Page { title: t!("Питание и диски", "Power & storage", ja: "電源とストレージ", pt: "Energia e armazenamento", zh: "电源和存储", es: "Energía y almacenamiento", de: "Energie und Speicher", fr: "Alimentation et stockage", tr: "Güç ve depolama", tw: "電源與儲存空間", ko: "전원 및 저장소", uk: "Живлення та диски").into(), rows: power_rows() },
        Page { title: t!("Сеть", "Network", ja: "ネットワーク", pt: "Rede", zh: "网络", es: "Red", de: "Netzwerk", fr: "Réseau", tr: "Ağ", tw: "網路", ko: "네트워크", uk: "Мережа").into(), rows: network_rows() },
        Page { title: "Bluetooth".into(), rows: bt_rows() },
        Page { title: t!("Приложения", "Apps", ja: "アプリ", pt: "Apps", zh: "应用", es: "Aplicaciones", fr: "Applications", tr: "Uygulamalar", tw: "應用程式", ko: "앱", uk: "Програми").into(), rows: vec![] }, // read when the page opens
        Page { title: t!("Приложения по умолчанию", "Default apps", ja: "既定のアプリ", pt: "Aplicativos padrão", zh: "默认应用", es: "Aplicaciones predeterminadas", de: "Standard-Apps", fr: "Applications par défaut", tr: "Varsayılan uygulamalar", tw: "預設應用程式", ko: "기본 앱", uk: "Програми за замовчуванням").into(), rows: vec![] }, // read live
        Page { title: t!("Центр обновления", "Windows Update", ja: "Windows Update", pt: "Windows Update", zh: "Windows 更新", ko: "Windows 업데이트", tw: "Windows Update", uk: "Центр оновлення").into(), rows: wu_rows() },
        Page {
            title: t!("Персонализация", "Personalization", ja: "個人用設定", pt: "Personalização", zh: "个性化", es: "Personalización", de: "Personalisierung", fr: "Personnalisation", tr: "Kişiselleştirme", tw: "個人化", ko: "개인 설정", uk: "Персоналізація").into(),
            rows: {
                let mut rows = vec![head(t!("Стиль WinRust", "WinRust style", ja: "WinRust のスタイル", pt: "Estilo WinRust", zh: "WinRust 风格", es: "Estilo WinRust", de: "WinRust-Stil", fr: "Style WinRust", tr: "WinRust stili", tw: "WinRust 風格", ko: "WinRust 스타일", uk: "Стиль WinRust"))];
                rows.extend((0..look::GALLERY_SLOTS).map(Row::Styles));
                if winrust_common::style::style().glass() {
                    rows.extend([
                        head(t!("Стекло Oxid", "Oxid glass", ja: "Oxid のガラス", pt: "Vidro Oxid", zh: "Oxid 玻璃", es: "Cristal Oxid", de: "Oxid-Glas", fr: "Verre Oxid", tr: "Oxid camı", tw: "Oxid 玻璃", uk: "Скло Oxid")),
                        Row::Switch(t!("Матовое стекло", "Frosted glass", ja: "すりガラス", pt: "Vidro fosco", zh: "磨砂玻璃", es: "Cristal esmerilado", de: "Milchglas", fr: "Verre dépoli", tr: "Buzlu cam", tw: "霧面玻璃", uk: "Матове скло").into(), || Some(winrust_common::style::glass_cfg().liquid), Op::GlassFrost),
                        Row::Switch(t!("Стекло в реальном времени", "Real-time glass", ja: "リアルタイム ガラス", pt: "Vidro em tempo real", zh: "实时玻璃", es: "Cristal en tiempo real", de: "Echtzeit-Glas", fr: "Verre en temps réel", tr: "Gerçek zamanlı cam", tw: "即時玻璃", uk: "Скло в реальному часі").into(), || Some(winrust_common::style::glass_cfg().live), Op::GlassLive),
                    ]);
                }
                rows.push(head(t!("Свои цвета", "Your colors", ja: "カスタム カラー", pt: "Suas cores", zh: "自定义颜色", es: "Tus colores", de: "Eigene Farben", fr: "Vos couleurs", tr: "Renkleriniz", tw: "自訂色彩", ko: "사용자 색상", uk: "Власні кольори")));
                rows.extend((0..2).map(Row::Swatches));
                rows.push(Row::Item(t!("Вернуть цвета темы", "Back to the theme's colors", ja: "テーマの色に戻す", pt: "Voltar às cores do tema", zh: "恢复主题颜色", es: "Volver a los colores del tema", de: "Zurück zu den Farben des Designs", fr: "Rétablir les couleurs du thème", tr: "Temanın renklerine dön", tw: "還原為佈景主題色彩", ko: "테마 색상으로 되돌리기", uk: "Повернути кольори теми").into(), String::new(), Cmd::ResetColors));
                rows.extend(look::bar_rows());
                rows.extend([
                head(t!("Фон рабочего стола", "Desktop background", ja: "デスクトップの背景", pt: "Plano de fundo", zh: "桌面背景", es: "Fondo de escritorio", de: "Desktophintergrund", fr: "Arrière-plan du bureau", tr: "Masaüstü arka planı", tw: "桌面背景", ko: "바탕 화면 배경", uk: "Тло робочого стола")),
            ]);
            rows.extend((0..4).map(Row::Preview));
            rows.extend([
                Row::Item(t!("Выбрать картинку…", "Choose a picture…", ja: "画像を選択…", pt: "Escolher imagem…", zh: "选择图片…", es: "Elegir una imagen…", de: "Bild auswählen …", fr: "Choisir une image…", tr: "Bir resim seç…", tw: "選擇圖片…", ko: "사진 선택…", uk: "Вибрати зображення…").into(), String::new(), Cmd::Wallpaper),
                head(t!("Оформление", "Appearance", ja: "外観", pt: "Aparência", zh: "外观", es: "Apariencia", de: "Darstellung", fr: "Apparence", tr: "Görünüm", tw: "外觀", ko: "모양", uk: "Оформлення")),
                toggle_row(t!("Тёмная тема для приложений", "Dark theme for apps", ja: "アプリのダーク テーマ", pt: "Tema escuro para apps", zh: "应用深色主题", es: "Tema oscuro para las aplicaciones", de: "Dunkles Design für Apps", fr: "Thème sombre pour les applications", tr: "Uygulamalar için koyu tema", tw: "應用程式深色主題", ko: "앱에 어두운 테마 사용", uk: "Темна тема для програм"), PERSONALIZE, "AppsUseLightTheme", 0, 1),
                toggle_row(t!("Тёмная тема для системы", "Dark theme for the system", ja: "システムのダーク テーマ", pt: "Tema escuro para o sistema", zh: "系统深色主题", es: "Tema oscuro para el sistema", de: "Dunkles Design für das System", fr: "Thème sombre pour le système", tr: "Sistem için koyu tema", tw: "系統深色主題", ko: "시스템에 어두운 테마 사용", uk: "Темна тема для системи"), PERSONALIZE, "SystemUsesLightTheme", 0, 1),
                toggle_row(t!("Эффекты прозрачности", "Transparency effects", ja: "透明効果", pt: "Efeitos de transparência", zh: "透明效果", es: "Efectos de transparencia", de: "Transparenzeffekte", fr: "Effets de transparence", tr: "Saydamlık efektleri", tw: "透明效果", ko: "투명 효과", uk: "Ефекти прозорості"), PERSONALIZE, "EnableTransparency", 1, 1),
                toggle_row(t!("Акцентный цвет на заголовках окон", "Accent color on title bars", ja: "タイトル バーにアクセント カラーを表示", pt: "Cor de destaque nas barras de título", zh: "标题栏上的强调色", es: "Color de énfasis en las barras de título", de: "Akzentfarbe auf Titelleisten", fr: "Couleur d’accentuation des barres de titre", tr: "Başlık çubuklarında vurgu rengi", tw: "標題列上的輔色", uk: "Колір акценту на заголовках вікон"), r"Software\Microsoft\Windows\DWM", "ColorPrevalence", 1, 0),
                Row::Item(t!("Шрифт интерфейса…", "UI font…", ja: "UI フォント…", pt: "Fonte da interface…", zh: "界面字体…", es: "Fuente de la interfaz…", de: "UI-Schriftart …", fr: "Police de l’interface…", tr: "Arayüz yazı tipi…", tw: "介面字型…", ko: "UI 글꼴…", uk: "Шрифт інтерфейсу…").into(), winrust_common::style::ui_face().to_string(), Cmd::UiFont),
                Row::Item(t!("Сбросить шрифт интерфейса", "Reset UI font", ja: "UI フォントをリセット", pt: "Redefinir fonte da interface", zh: "重置界面字体", es: "Restablecer fuente de la interfaz", de: "UI-Schriftart zurücksetzen", fr: "Réinitialiser la police de l’interface", tr: "Arayüz yazı tipini sıfırla", tw: "重設介面字型", ko: "UI 글꼴 재설정", uk: "Скинути шрифт інтерфейсу").into(), t!("По умолчанию", "Default", tw: "預設", uk: "За замовчуванням").into(), Cmd::ResetUiFont),
                Row::Cycle(t!("Вид навигации", "Navigation layout", ja: "ナビゲーション レイアウト", pt: "Layout de navegação", zh: "导航布局", es: "Diseño de navegación", de: "Navigationslayout", fr: "Disposition de navigation", tr: "Gezinme düzeni", tw: "導覽版面", ko: "탐색 레이아웃", uk: "Вигляд навігації").into(), layout_text, Op::SettingsLayout),
                    head(t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言", es: "Idioma", de: "Sprache", fr: "Langue", tr: "Dil", tw: "語言", ko: "언어", uk: "Мова")),
                Row::Cycle(t!("Язык интерфейса", "Interface language", ja: "表示言語", pt: "Idioma da interface", zh: "界面语言", es: "Idioma de la interfaz", de: "Sprache der Oberfläche", fr: "Langue de l’interface", tr: "Arayüz dili", tw: "介面語言", ko: "인터페이스 언어", uk: "Мова інтерфейсу").into(), lang_text, Op::UiLang),
                ]);
            rows.extend(live::rows());
                rows
            },
        },
        Page { title: t!("Меню правой кнопки", "Right-click menu", ja: "右クリック メニュー", pt: "Menu do botão direito", zh: "右键菜单", es: "Menú contextual", de: "Kontextmenü", fr: "Menu contextuel", tr: "Sağ tık menüsü", tw: "右鍵選單", ko: "마우스 오른쪽 버튼 메뉴", uk: "Меню правої кнопки").into(), rows: menu_rows() },
        Page { title: t!("Безопасность", "Security", ja: "セキュリティ", pt: "Segurança", zh: "安全", es: "Seguridad", de: "Sicherheit", fr: "Sécurité", tr: "Güvenlik", tw: "安全性", ko: "보안", uk: "Безпека").into(), rows: security::rows() },
        Page { title: t!("Горячие клавиши", "Shortcuts", ja: "ショートカット", pt: "Atalhos", zh: "快捷键", tw: "快速鍵", uk: "Гарячі клавіші").into(), rows: shortcuts_rows() },
        Page { title: t!("Обновления WinRust", "WinRust Updates", ja: "WinRust 更新", pt: "Atualizações do WinRust", zh: "WinRust 更新", es: "Actualizaciones de WinRust", de: "WinRust-Updates", fr: "Mises à jour WinRust", tr: "WinRust Güncellemeleri", tw: "WinRust 更新", ko: "WinRust 업데이트", uk: "Оновлення WinRust").into(), rows: winrust_update_rows() },
        Page {
            title: t!("О системе", "About", ja: "バージョン情報", pt: "Sobre", zh: "关于", es: "Acerca de", de: "Info", fr: "À propos", tr: "Hakkında", tw: "關於", ko: "정보", uk: "Про систему").into(),
            rows: {
                let mut rows = vec![
                    head(t!("Устройство", "Device", ja: "デバイス", pt: "Dispositivo", zh: "设备", es: "Dispositivo", de: "Gerät", fr: "Appareil", tr: "Aygıt", tw: "裝置", uk: "Пристрій")),
                    Row::Info(t!("Имя компьютера", "Computer name", ja: "コンピューター名", pt: "Nome do computador", zh: "计算机名", es: "Nombre del equipo", de: "Computername", fr: "Nom de l’ordinateur", tr: "Bilgisayar adı", tw: "電腦名稱", uk: "Ім'я комп'ютера").into(), std::env::var("COMPUTERNAME").unwrap_or_default()),
                    Row::Info(t!("Процессор", "Processor", ja: "プロセッサ", pt: "Processador", zh: "处理器", es: "Procesador", de: "Prozessor", fr: "Processeur", tr: "İşlemci", tw: "處理器", uk: "Процесор").into(), cpu),
                    Row::Info(t!("Оперативная память", "Memory", ja: "メモリ", pt: "Memória", zh: "内存", es: "Memoria", de: "Arbeitsspeicher", fr: "Mémoire", tr: "Bellek", tw: "記憶體", uk: "Оперативна пам'ять").into(), ram),
                ];
                rows.extend(about_storage_rows());
                rows.extend([
                    head("Windows"),
                    Row::Info(t!("Выпуск", "Edition", ja: "エディション", pt: "Edição", zh: "发行版", es: "Edición", fr: "Édition", tr: "Sürüm", tw: "發行版本", uk: "Випуск").into(), os_name(&reg("ProductName"), build)),
                    Row::Info(t!("Версия", "Version", ja: "バージョン", pt: "Versão", zh: "版本", es: "Versión", tr: "Versiyon", tw: "版本", uk: "Версія").into(), reg("DisplayVersion")),
                    Row::Info(t!("Сборка", "Build", ja: "ビルド", pt: "Compilação", zh: "内部版本", es: "Compilación", fr: "Numéro de build", tr: "Derleme", tw: "組建", uk: "Збірка").into(), reg("CurrentBuild")),
                    head("WinRust"),
                    Row::Info(t!("Версия", "Version", ja: "バージョン", pt: "Versão", zh: "版本", es: "Versión", tr: "Versiyon", tw: "版本", uk: "Версія").into(), winrust_version()),
                    // About keeps installed version visible; update controls live on the WinRust Updates page.
                ]);
                rows
            },
        },
    ]
}

/// The topbar is installed: only it reads the list of displays without a taskbar.
fn topbar_installed() -> bool {
    std::path::PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into())).join(r"topbar\topbar.exe").is_file()
}

#[derive(Clone, Default)]
struct WrCheck {
    busy: bool,
    is_error: bool,
    prog_label: Option<String>,
    prog_pct: u8,
    latest: Option<String>,
    note: String,
}

static WR_CHECK: std::sync::Mutex<Option<WrCheck>> = std::sync::Mutex::new(None);

fn localize_saved_note(note: &str) -> String {
    if note.is_empty() {
        String::new()
    } else if note == "Up to date" {
        t!("Установлена последняя версия", "Up to date", ja: "最新です", pt: "Atualizado", zh: "已是最新", es: "Al día", de: "Aktuell", fr: "À jour", tr: "Güncel", tw: "已是最新", ko: "최신 상태입니다", uk: "Встановлено останню версію").into()
    } else if let Some(v) = note.strip_prefix("Update available: ") {
        tf!("Доступно обновление: {v}", "Update available: {v}", ja: "利用可能な更新: {v}", pt: "Atualização disponível: {v}", zh: "有可用更新：{v}", es: "Actualización disponible: {v}", de: "Update verfügbar: {v}", fr: "Mise à jour disponible : {v}", tr: "Güncelleme mevcut: {v}", tw: "有可用更新：{v}", ko: "업데이트 가능: {v}", uk: "Доступне оновлення: {v}")
    } else {
        note.to_string()
    }
}

fn current_wr_state() -> WrCheck {
    if let Some(c) = WR_CHECK.lock().unwrap().clone() {
        return c;
    }
    let (_ts, raw_latest, raw_note) = winrust_common::install::read_update_state();
    let cur = winrust_common::install::installed_version().and_then(|v| winrust_common::install::parse_ver(&v));
    let latest = raw_latest.filter(|l| {
        match (winrust_common::install::parse_ver(l), &cur) {
            (Some(lv), Some(cv)) => lv > *cv,
            _ => true,
        }
    });
    let note = if latest.is_none() && raw_note.starts_with("Update available:") {
        localize_saved_note("Up to date")
    } else {
        localize_saved_note(&raw_note)
    };
    WrCheck { latest, note, ..Default::default() }
}

/// Automatically checks once when entering the WinRust Updates page if no previous check has been recorded yet.
pub(super) fn maybe_auto_check_winrust() {
    if WR_CHECK.lock().unwrap().is_some() {
        return;
    }
    let (checked, latest, note) = winrust_common::install::read_update_state();
    if checked.is_none() && latest.is_none() && note.is_empty() {
        check_winrust_unelevated();
    }
}

pub(super) fn check_winrust_unelevated() {
    {
        let mut g = WR_CHECK.lock().unwrap();
        if g.as_ref().is_some_and(|c| c.busy) {
            return;
        }
        *g = Some(WrCheck {
            busy: true,
            is_error: false,
            prog_label: None,
            prog_pct: 0,
            latest: g.as_ref().and_then(|c| c.latest.clone()),
            note: t!("Проверка обновлений…", "Checking for updates…", ja: "更新を確認中…", pt: "Verificando atualizações…", zh: "正在检查更新…", es: "Buscando actualizaciones…", de: "Nach Updates wird gesucht…", fr: "Recherche de mises à jour…", tr: "Güncellemeler denetleniyor…", tw: "正在檢查更新…", ko: "업데이트 확인 중…", uk: "Перевірка оновлень…").into(),
        });
    }
    ping();
    let installed = winrust_version();
    std::thread::spawn(move || {
        let res = winrust_common::install::check_latest_unelevated(&installed);
        let next = match res {
            Ok(Some(v)) => WrCheck {
                busy: false,
                is_error: false,
                prog_label: None,
                prog_pct: 0,
                latest: Some(v.clone()),
                note: tf!("Доступно обновление: {v}", "Update available: {v}", ja: "利用可能な更新: {v}", pt: "Atualização disponível: {v}", zh: "有可用更新：{v}", es: "Actualización disponible: {v}", de: "Update verfügbar: {v}", fr: "Mise à jour disponible : {v}", tr: "Güncelleme mevcut: {v}", tw: "有可用更新：{v}", ko: "업데이트 가능: {v}", uk: "Доступне оновлення: {v}"),
            },
            Ok(None) => WrCheck {
                busy: false,
                is_error: false,
                prog_label: None,
                prog_pct: 0,
                latest: None,
                note: t!("Установлена последняя версия", "Up to date", ja: "最新です", pt: "Atualizado", zh: "已是最新", es: "Al día", de: "Aktuell", fr: "À jour", tr: "Güncel", tw: "已是最新", ko: "최신 상태입니다", uk: "Встановлено останню версію").into(),
            },
            Err(e) => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: None,
                note: e,
            },
        };
        *WR_CHECK.lock().unwrap() = Some(next);
        ping();
    });
}

pub(super) fn winrust_update_rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let st = current_wr_state();
    let statuses = winrust_common::install::component_statuses(st.latest.as_deref());
    let stale_count = statuses.iter().filter(|(_, _, cs)| *cs == winrust_common::install::CompState::RestartNeeded).count();

    let status = if st.busy || st.is_error {
        st.note.clone()
    } else if let Some(v) = &st.latest {
        tf!("Доступно обновление: {v}", "Update available: {v}", ja: "利用可能な更新: {v}", pt: "Atualização disponível: {v}", zh: "有可用更新：{v}", es: "Actualización disponible: {v}", de: "Update verfügbar: {v}", fr: "Mise à jour disponible : {v}", tr: "Güncelleme mevcut: {v}", tw: "有可用更新：{v}", ko: "업데이트 가능: {v}", uk: "Доступне оновлення: {v}")
    } else if stale_count > 0 {
        if stale_count == 1 {
            t!("1 приложение нужно перезапустить, чтобы применить обновление", "1 running app needs to restart to apply the update", ja: "更新を適用するため、実行中のアプリ 1 件の再起動が必要です", pt: "1 app em execução precisa reiniciar para aplicar a atualização", zh: "有 1 个正在运行的应用需要重启以应用更新", es: "1 aplicación en ejecución debe reiniciarse para aplicar la actualización", de: "1 laufende App muss neu gestartet werden, um das Update anzuwenden", fr: "1 application en cours doit redémarrer pour appliquer la mise à jour", tr: "Güncellemeyi uygulamak için çalışan 1 uygulamanın yeniden başlatılması gerekiyor", tw: "有 1 個執行中的應用程式需要重新啟動以套用更新", ko: "업데이트를 적용하려면 실행 중인 앱 1개를 다시 시작해야 합니다", uk: "1 запущену програму потрібно перезапустити, щоб застосувати оновлення").into()
        } else {
            tf!("Нужно перезапустить приложений: {stale_count}, чтобы применить обновление", "{stale_count} running apps need to restart to apply the update", ja: "更新を適用するため、実行中のアプリ {stale_count} 件の再起動が必要です", pt: "{stale_count} apps em execução precisam reiniciar para aplicar a atualização", zh: "有 {stale_count} 个正在运行的应用需要重启以应用更新", es: "{stale_count} aplicaciones en ejecución deben reiniciarse para aplicar la actualización", de: "{stale_count} laufende Apps müssen neu gestartet werden, um das Update anzuwenden", fr: "{stale_count} applications en cours doivent redémarrer pour appliquer la mise à jour", tr: "Güncellemeyi uygulamak için çalışan {stale_count} uygulamanın yeniden başlatılması gerekiyor", tw: "有 {stale_count} 個執行中的應用程式需要重新啟動以套用更新", ko: "업데이트를 적용하려면 실행 중인 앱 {stale_count}개를 다시 시작해야 합니다", uk: "Потрібно перезапустити програм: {stale_count}, щоб застосувати оновлення")
        }
    } else if !st.note.is_empty() {
        st.note.clone()
    } else {
        t!("Не проверялось", "Not checked yet", ja: "まだ確認されていません", pt: "Ainda não verificado", zh: "尚未检查", es: "Aún no comprobado", de: "Noch nicht geprüft", fr: "Pas encore vérifié", tr: "Henüz denetlenmedi", tw: "尚未檢查", ko: "아직 확인하지 않음", uk: "Ще не перевірялося").into()
    };

    let mut rows = vec![
        head("WinRust"),
        Row::Info(t!("Установленная версия", "Installed version", ja: "インストール済みバージョン", pt: "Versão instalada", zh: "已安装版本", es: "Versión instalada", de: "Installierte Version", fr: "Version installée", tr: "Kurulu sürüm", tw: "已安裝版本", ko: "설치된 버전", uk: "Встановлена версія").into(), winrust_version()),
        Row::Info(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", de: "Status", fr: "État", tr: "Durum", tw: "狀態", ko: "상태", uk: "Стан").into(), status),
    ];
    if let Some(label) = &st.prog_label {
        rows.push(Row::Progress(label.clone(), st.prog_pct));
    }
    rows.push(Row::Switch(
        t!("Автообновление (при запуске и раз в час при сети)", "Auto-update (at boot and hourly when online)", ja: "自動更新 (起動時とオンライン時に1時間ごと)", pt: "Atualização automática (ao iniciar e a cada hora online)", zh: "自动更新（启动时及联网后每小时）", es: "Actualización automática (al iniciar y cada hora con conexión)", de: "Auto-Update (beim Start und stündlich bei Verbindung)", fr: "Mise à jour auto (au démarrage et toutes les heures en ligne)", tr: "Otomatik güncelleme (açılışta ve çevrimiçiyken saatlik)", tw: "自動更新（開機時及連線後每小時）", ko: "자동 업데이트 (부팅 시 및 온라인 상태일 때 매시간)", uk: "Автооновлення (під час запуску та щогодини за наявності мережі)").into(),
        winrust_autoupdate_on,
        Op::WinRustAutoUpdate,
    ));
    rows.push(Row::Switch(
        t!("Только уведомлять (спрашивать перед установкой)", "Notify only (ask before installing)", ja: "通知のみ (インストール前に確認)", pt: "Apenas notificar (perguntar antes de instalar)", zh: "仅通知（安装前询问）", es: "Solo notificar (preguntar antes de instalar)", de: "Nur benachrichtigen (vor Installation fragen)", fr: "Notifier seulement (demander avant d’installer)", tr: "Yalnızca bildir (yüklemeden önce sor)", tw: "僅通知（安裝前詢問）", ko: "알림만 표시 (설치 전 확인)", uk: "Лише сповіщати (питати перед встановленням)").into(),
        winrust_notify_only_on,
        Op::WinRustNotifyOnly,
    ));
    if !st.busy {
        rows.push(Row::Item(
            t!("Проверить обновления WinRust", "Check for WinRust updates", ja: "WinRust の更新を確認", pt: "Procurar atualizações do WinRust", zh: "检查 WinRust 更新", es: "Buscar actualizaciones de WinRust", de: "Nach WinRust-Updates suchen", fr: "Rechercher des mises à jour de WinRust", tr: "WinRust güncellemelerini denetle", tw: "檢查 WinRust 更新", ko: "WinRust 업데이트 확인", uk: "Перевірити оновлення WinRust").into(),
            String::new(),
            Cmd::WinRustUpdate,
        ));
        if let Some(v) = &st.latest {
            rows.push(Row::Item(
                tf!("Обновить сейчас ({v})", "Update now ({v})", ja: "今すぐ更新 ({v})", pt: "Atualizar agora ({v})", zh: "立即更新 ({v})", es: "Actualizar ahora ({v})", de: "Jetzt aktualisieren ({v})", fr: "Mettre à jour maintenant ({v})", tr: "Şimdi güncelle ({v})", tw: "立即更新 ({v})", ko: "지금 업데이트 ({v})", uk: "Оновити зараз ({v})"),
                String::new(),
                Cmd::WinRustApply(v.clone()),
            ));
        }
        if stale_count > 0 {
            rows.push(Row::Item(
                t!("Перезапустить все обновлённые приложения", "Restart all updated apps", ja: "更新されたアプリをすべて再起動", pt: "Reiniciar todos os apps atualizados", zh: "重启所有已更新的应用", es: "Reiniciar todas las aplicaciones actualizadas", de: "Alle aktualisierten Apps neu starten", fr: "Redémarrer toutes les applications mises à jour", tr: "Güncellenen tüm uygulamaları yeniden başlat", tw: "重新啟動所有已更新的應用程式", ko: "업데이트된 모든 앱 다시 시작", uk: "Перезапустити всі оновлені програми").into(),
                tf!("{stale_count}", "{stale_count}", tw: "{stale_count}", uk: "{stale_count}"),
                Cmd::WinRustRestartAll,
            ));
        }
    }

    rows.push(head(if stale_count > 0 {
        t!("Установленные компоненты — нажмите, чтобы перезапустить", "Installed components — click an app to restart it", ja: "インストール済みコンポーネント — クリックして再起動", pt: "Componentes instalados — clique para reiniciar", zh: "已安装组件 — 点击单个应用进行重启", es: "Componentes instalados — haz clic para reiniciar", de: "Installierte Komponenten — zum Neustarten klicken", fr: "Composants installés — cliquez pour redémarrer", tr: "Kurulu bileşenler — yeniden başlatmak için tıklayın", tw: "已安裝元件 — 點選應用程式即可重新啟動", ko: "설치된 구성 요소 — 클릭하여 앱 다시 시작", uk: "Встановлені компоненти — натисніть, щоб перезапустити")
    } else {
        t!("Установленные компоненты", "Installed components", ja: "インストール済みコンポーネント", pt: "Componentes instalados", zh: "已安装组件", es: "Componentes instalados", de: "Installierte Komponenten", fr: "Composants installés", tr: "Kurulu bileşenler", tw: "已安裝元件", ko: "설치된 구성 요소", uk: "Встановлені компоненти")
    }));

    let checked_any = st.latest.is_some() || !st.note.is_empty();
    if statuses.is_empty() {
        rows.push(Row::Info(t!("Компоненты", "Components", ja: "コンポーネント", pt: "Componentes", zh: "组件", es: "Componentes", de: "Komponenten", fr: "Composants", tr: "Bileşenler", tw: "元件", ko: "구성 요소", uk: "Компоненти").into(), t!("Не найдено", "None found", ja: "見つかりません", pt: "Nenhum encontrado", zh: "未找到", es: "No se encontraron", de: "Keine gefunden", fr: "Aucun trouvé", tr: "Bulunamadı", tw: "找不到", ko: "없음", uk: "Не знайдено").into()));
    } else {
        for (id, label, cs) in statuses {
            match cs {
                winrust_common::install::CompState::RestartNeeded if !st.busy => {
                    rows.push(Row::Item(
                        label.into(),
                        t!("Нужен перезапуск", "Restart needed", ja: "再起動が必要", pt: "Reinício necessário", zh: "需要重启", es: "Reinicio necesario", de: "Neustart erforderlich", fr: "Redémarrage requis", tr: "Yeniden başlatma gerekli", tw: "需要重新啟動", ko: "다시 시작 필요", uk: "Потрібен перезапуск").into(),
                        Cmd::WinRustRestart(id),
                    ));
                }
                winrust_common::install::CompState::RestartNeeded => {
                    rows.push(Row::Info(label.into(), t!("Перезапуск…", "Restarting…", ja: "再起動中…", pt: "Reiniciando…", zh: "正在重启…", es: "Reiniciando…", de: "Wird neu gestartet…", fr: "Redémarrage…", tr: "Yeniden başlatılıyor…", tw: "正在重新啟動…", ko: "다시 시작 중…", uk: "Перезапуск…").into()));
                }
                winrust_common::install::CompState::UpdateAvailable => {
                    rows.push(Row::Info(label.into(), t!("Есть обновление", "Update available", ja: "更新あり", pt: "Atualização disponível", zh: "有可用更新", es: "Actualización disponible", de: "Update verfügbar", fr: "Mise à jour disponible", tr: "Güncelleme mevcut", tw: "有可用更新", ko: "업데이트 가능", uk: "Є оновлення").into()));
                }
                winrust_common::install::CompState::UpToDate if !checked_any => {
                    rows.push(Row::Info(label.into(), t!("Установлено", "Installed", ja: "インストール済み", pt: "Instalado", zh: "已安装", es: "Instalado", de: "Installiert", fr: "Installé", tr: "Yüklü", tw: "已安裝", ko: "설치됨", uk: "Встановлено").into()));
                }
                winrust_common::install::CompState::UpToDate => {
                    rows.push(Row::Info(label.into(), t!("Актуально", "Up to date", ja: "最新です", pt: "Atualizado", zh: "已是最新", es: "Al día", de: "Aktuell", fr: "À jour", tr: "Güncel", tw: "已是最新", ko: "최신", uk: "Актуально").into()));
                }
            }
        }
    }
    rows
}

pub(super) fn winrust_version() -> String {
    winrust_common::install::installed_version().unwrap_or_else(|| "-".into())
}

pub(super) fn winrust_autoupdate_on() -> Option<bool> {
    winrust_common::install::autoupdate_state()
}

pub(super) fn set_winrust_autoupdate(on: bool) {
    run_winrust(if on { "autoupdate on" } else { "autoupdate off" });
}

pub(super) fn winrust_notify_only_on() -> Option<bool> {
    winrust_common::install::self_exe().is_file().then(winrust_common::install::notify_only_enabled)
}

pub(super) fn set_winrust_notify_only(on: bool) {
    run_winrust(if on { "autoupdate notify on" } else { "autoupdate notify off" });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ElevatedErr {
    Missing,
    Canceled,
    Blocked,
    Failed,
}

/// Runs `exe` with `args_str` silently elevated (`runas` + `SW_HIDE`), distinguishing user cancel vs antivirus/missing exe.
fn run_elevated_hidden(exe: &std::path::Path, args_str: &str) -> Result<u32, ElevatedErr> {
    use windows_sys::Win32::{
        Foundation::GetLastError,
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
    };
    if !exe.is_file() {
        return Err(ElevatedErr::Missing);
    }
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let args = wide(args_str);
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = args.as_ptr();
    sei.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut sei) } == 0 || sei.hProcess.is_null() {
        let err = unsafe { GetLastError() };
        return Err(match err {
            1223 => ElevatedErr::Canceled, // ERROR_CANCELLED
            225 | 226 => ElevatedErr::Blocked, // ERROR_VIRUS_INFECTED | ERROR_VIRUS_DELETED
            2 | 3 => ElevatedErr::Missing, // ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND
            _ => ElevatedErr::Failed,
        });
    }
    let mut code = 1u32;
    unsafe {
        WaitForSingleObject(sei.hProcess, INFINITE);
        let read = GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        if read != 0 { Ok(code) } else { Err(ElevatedErr::Failed) }
    }
}

/// Applies a detected update silently in-place inside Settings (never opens `WinRust Updater.exe` GUI).
pub(super) fn run_winrust_apply(version: String) {
    {
        let mut g = WR_CHECK.lock().unwrap();
        if g.as_ref().is_some_and(|c| c.busy) {
            return;
        }
        *g = Some(WrCheck {
            busy: true,
            is_error: false,
            prog_label: Some(tf!("Обновление WinRust до {version}…", "Updating WinRust to {version}…", ja: "WinRust を {version} に更新中…", pt: "Atualizando o WinRust para {version}…", zh: "正在将 WinRust 更新到 {version}…", es: "Actualizando WinRust a {version}…", de: "WinRust wird auf {version} aktualisiert…", fr: "Mise à jour de WinRust vers {version}…", tr: "WinRust {version} sürümüne güncelleniyor…", tw: "正在將 WinRust 更新至 {version}…", ko: "WinRust를 {version}(으)로 업데이트 중…", uk: "Оновлення WinRust до {version}…")),
            prog_pct: 5,
            latest: Some(version.clone()),
            note: tf!("Обновление до {version}…", "Updating to {version}…", ja: "{version} に更新中…", pt: "Atualizando para {version}…", zh: "正在更新到 {version}…", es: "Actualizando a {version}…", de: "Wird auf {version} aktualisiert…", fr: "Mise à jour vers {version}…", tr: "{version} sürümüne güncelleniyor…", tw: "正在更新至 {version}…", ko: "{version}(으)로 업데이트 중…", uk: "Оновлення до {version}…"),
        });
    }
    ping();

    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done_anim = done.clone();
    let v_anim = version.clone();
    std::thread::spawn(move || {
        let mut pct = 5u8;
        while !done_anim.load(std::sync::atomic::Ordering::Relaxed) && pct < 92 {
            std::thread::sleep(std::time::Duration::from_millis(360));
            pct = (pct + 4).min(92);
            let mut g = WR_CHECK.lock().unwrap();
            // Re-check after locking so a completed update cannot be overwritten with busy progress.
            if done_anim.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            if let Some(c) = g.as_mut() {
                c.prog_pct = pct;
                c.prog_label = Some(tf!("Обновление WinRust до {v_anim}…", "Updating WinRust to {v_anim}…", ja: "WinRust を {v_anim} に更新中…", pt: "Atualizando o WinRust para {v_anim}…", zh: "正在将 WinRust 更新到 {v_anim}…", es: "Actualizando WinRust a {v_anim}…", de: "WinRust wird auf {v_anim} aktualisiert…", fr: "Mise à jour de WinRust vers {v_anim}…", tr: "WinRust {v_anim} sürümüne güncelleniyor…", tw: "正在將 WinRust 更新至 {v_anim}…", ko: "WinRust를 {v_anim}(으)로 업데이트 중…", uk: "Оновлення WinRust до {v_anim}…"));
            }
            drop(g);
            ping();
        }
    });

    std::thread::spawn(move || {
        let started_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let self_exe = winrust_common::install::self_exe();
        let upd_exe = winrust_common::install::updater_exe();
        let primary = if self_exe.is_file() { self_exe.clone() } else { upd_exe.clone() };
        let args = format!("autoupdate approved {version}");
        let mut code = run_elevated_hidden(&primary, &args);
        let mut used_legacy = false;
        // Legacy v0.8.6/v0.8.7/v0.8.8 WinRust.exe exits with code 2 on `autoupdate approved`: fall back silently.
        if code == Ok(2) {
            if upd_exe.is_file() && upd_exe != primary {
                code = run_elevated_hidden(&upd_exe, &args);
            } else if self_exe.is_file() {
                used_legacy = true;
                code = run_elevated_hidden(&self_exe, "autoupdate");
                if code == Ok(0) {
                    code = run_elevated_hidden(&self_exe, "autoupdate");
                }
            }
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);

        let now_ver = winrust_common::install::installed_version().unwrap_or_default();
        let reached_target = winrust_common::install::parse_ver(&now_ver)
            .zip(winrust_common::install::parse_ver(&version))
            .is_some_and(|(cur, tgt)| cur >= tgt);
        let (disk_ts, _, disk_note) = winrust_common::install::read_update_state();
        let fresh_disk_err = disk_ts.is_some_and(|ts| ts >= started_at)
            && !disk_note.is_empty()
            && disk_note != "Up to date"
            && !disk_note.starts_with("Update available:");
        let log_note = winrust_common::install::read_last_install_log_autoupdate().unwrap_or_default();
        let err_detail = if fresh_disk_err {
            winrust_common::install::friendly_update_error(&disk_note)
        } else if !log_note.is_empty() && !log_note.ends_with("up to date") {
            winrust_common::install::friendly_update_error(&log_note)
        } else if used_legacy && !winrust_common::install::autoupdate_enabled() {
            t!(
                "Включите автообновление, чтобы обновиться с этой старой версии WinRust.",
                "Enable Auto-update to apply this update from the older installed WinRust release.",
                ja: "旧バージョンの WinRust から更新するには自動更新を有効にしてください。",
                pt: "Ative a atualização automática para atualizar a partir desta versão antiga.",
                zh: "请启用自动更新以从此旧版 WinRust 完成更新。",
                es: "Activa la actualización automática para actualizar desde esta versión anterior de WinRust.",
                de: "Aktivieren Sie Auto-Update, um von dieser älteren WinRust-Version zu aktualisieren.",
                fr: "Activez la mise à jour automatique pour mettre à jour depuis cette ancienne version de WinRust.",
                tr: "Bu eski WinRust sürümünden güncellemek için Otomatik güncellemeyi etkinleştirin.",
                tw: "請啟用自動更新以從此舊版 WinRust 完成更新。",
                ko: "이전 WinRust 버전에서 업데이트하려면 자동 업데이트를 켜세요.", uk: "Увімкніть автооновлення, щоб оновитися з цієї старішої версії WinRust."
            ).into()
        } else {
            t!("Ошибка обновления. Попробуйте снова позже.", "Update failed. Please try again later.", ja: "更新に失敗しました。しばらくしてから再試行してください。", pt: "Falha na atualização. Tente novamente mais tarde.", zh: "更新失败，请稍后重试。", es: "Error al actualizar. Inténtalo más tarde.", de: "Update fehlgeschlagen. Bitte später erneut versuchen.", fr: "Échec de la mise à jour. Réessayez plus tard.", tr: "Güncelleme başarısız. Lütfen daha sonra tekrar deneyin.", tw: "更新失敗，請稍後再試。", ko: "업데이트에 실패했습니다. 잠시 후 다시 시도하세요.", uk: "Помилка оновлення. Спробуйте пізніше.").into()
        };

        let next = match code {
            Err(ElevatedErr::Canceled) => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: Some(version),
                note: t!("Обновление отменено.", "Update canceled.", ja: "更新がキャンセルされました。", pt: "Atualização cancelada.", zh: "已取消更新。", es: "Actualización cancelada.", de: "Update abgebrochen.", fr: "Mise à jour annulée.", tr: "Güncelleme iptal edildi.", tw: "已取消更新。", ko: "업데이트가 취소되었습니다.", uk: "Оновлення скасовано.").into(),
            },
            Err(ElevatedErr::Missing) => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: Some(version),
                note: t!("WinRust.exe не найден (возможно, удалён антивирусом).", "WinRust.exe not found (it may have been quarantined by antivirus).", ja: "WinRust.exe が見つかりません (ウイルス対策に隔離された可能性があります)。", pt: "WinRust.exe não encontrado (pode ter sido removido pelo antivírus).", zh: "未找到 WinRust.exe（可能已被杀毒软件隔离）。", es: "No se encontró WinRust.exe (puede haber sido bloqueado por el antivirus).", de: "WinRust.exe nicht gefunden (möglicherweise vom Antivirus entfernt).", fr: "WinRust.exe introuvable (peut-être mis en quarantaine par l’antivirus).", tr: "WinRust.exe bulunamadı (antivirüs tarafından karantinaya alınmış olabilir).", tw: "找不到 WinRust.exe（可能已被防毒軟體隔離）。", ko: "WinRust.exe를 찾을 수 없습니다 (백신에 의해 격리되었을 수 있습니다).", uk: "WinRust.exe не знайдено (можливо, видалений антивірусом).").into(),
            },
            Err(ElevatedErr::Blocked) => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: Some(version),
                note: t!("Обновление заблокировано антивирусом.", "Update blocked by antivirus.", ja: "更新がウイルス対策ソフトによってブロックされました。", pt: "Atualização bloqueada pelo antivírus.", zh: "更新被杀毒软件阻止。", es: "Actualización bloqueada por el antivirus.", de: "Update vom Antivirus blockiert.", fr: "Mise à jour bloquée par l’antivirus.", tr: "Güncelleme antivirüs tarafından engellendi.", tw: "更新遭防毒軟體封鎖。", ko: "백신 프로그램에 의해 업데이트가 차단되었습니다.", uk: "Оновлення заблоковано антивірусом.").into(),
            },
            Ok(0) if reached_target => WrCheck {
                busy: false,
                is_error: false,
                prog_label: None,
                prog_pct: 100,
                latest: None,
                note: t!("Обновление завершено", "Update complete", ja: "更新が完了しました", pt: "Atualização concluída", zh: "更新完成", es: "Actualización completada", de: "Update abgeschlossen", fr: "Mise à jour terminée", tr: "Güncelleme tamamlandı", tw: "更新完成", ko: "업데이트 완료", uk: "Оновлення завершено").into(),
            },
            Ok(_) | Err(ElevatedErr::Failed) => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: Some(version),
                note: err_detail,
            },
        };
        *WR_CHECK.lock().unwrap() = Some(next);
        ping();
    });
}

/// Restarts one stale component (or all stale components when `id` is `None`) silently in-place from Settings.
pub(super) fn run_winrust_restart(id: Option<&'static str>) {
    {
        let mut g = WR_CHECK.lock().unwrap();
        if g.as_ref().is_some_and(|c| c.busy) {
            return;
        }
        let msg: String = t!("Перезапуск приложений…", "Restarting apps…", ja: "アプリを再起動中…", pt: "Reiniciando apps…", zh: "正在重启应用…", es: "Reiniciando aplicaciones…", de: "Apps werden neu gestartet…", fr: "Redémarrage des applications…", tr: "Uygulamalar yeniden başlatılıyor…", tw: "正在重新啟動應用程式…", ko: "앱 다시 시작 중…", uk: "Перезапуск програм…").into();
        *g = Some(WrCheck {
            busy: true,
            is_error: false,
            prog_label: Some(msg.clone()),
            prog_pct: 40,
            latest: None,
            note: msg,
        });
    }
    ping();

    std::thread::spawn(move || {
        let target = id.unwrap_or("all");
        let arg = format!("autoupdate restart {target}");
        let self_exe = winrust_common::install::self_exe();
        let upd_exe = winrust_common::install::updater_exe();
        let primary = if self_exe.is_file() { self_exe.clone() } else { upd_exe.clone() };
        let mut code = run_elevated_hidden(&primary, &arg);
        // Legacy v0.8.6/v0.8.7/v0.8.8 WinRust.exe does not have `autoupdate restart` (or may be missing): use our own elevated helper.
        if matches!(code, Ok(2) | Err(ElevatedErr::Missing)) {
            if let Ok(me) = std::env::current_exe() {
                code = run_elevated_hidden(&me, &format!("--restart-component {target}"));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let comps = winrust_common::install::installed_components();
        let still_stale = winrust_common::install::stale_components(&comps);
        let target_still_stale = match id {
            Some(cid) => still_stale.contains(cid),
            None => !still_stale.is_empty(),
        };
        let next = match code {
            Err(ElevatedErr::Canceled) => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: None,
                note: t!("Перезапуск отменён.", "Restart canceled.", ja: "再起動がキャンセルされました。", pt: "Reinício cancelado.", zh: "已取消重启。", es: "Reinicio cancelado.", de: "Neustart abgebrochen.", fr: "Redémarrage annulé.", tr: "Yeniden başlatma iptal edildi.", tw: "已取消重新啟動。", ko: "다시 시작이 취소되었습니다.", uk: "Перезапуск скасовано.").into(),
            },
            Ok(0) if !target_still_stale => WrCheck {
                busy: false,
                is_error: false,
                prog_label: None,
                prog_pct: 100,
                latest: None,
                note: t!("Готово — обновлённые приложения перезапущены.", "Done — updated apps restarted.", ja: "完了 — 更新されたアプリを再起動しました。", pt: "Concluído — apps atualizados reiniciados.", zh: "完成 — 已重启更新后的应用。", es: "Listo — aplicaciones actualizadas reiniciadas.", de: "Fertig — aktualisierte Apps wurden neu gestartet.", fr: "Terminé — applications mises à jour redémarrées.", tr: "Tamamlandı — güncellenen uygulamalar yeniden başlatıldı.", tw: "完成 — 已重新啟動更新後的應用程式。", ko: "완료 — 업데이트된 앱을 다시 시작했습니다.", uk: "Готово — оновлені програми перезапущено.").into(),
            },
            _ => WrCheck {
                busy: false,
                is_error: true,
                prog_label: None,
                prog_pct: 0,
                latest: None,
                note: t!("Не удалось перезапустить все приложения.", "Could not restart all apps.", ja: "一部のアプリを再起動できませんでした。", pt: "Não foi possível reiniciar todos os apps.", zh: "无法重启所有应用。", es: "No se pudieron reiniciar todas las aplicaciones.", de: "Nicht alle Apps konnten neu gestartet werden.", fr: "Impossible de redémarrer toutes les applications.", tr: "Tüm uygulamalar yeniden başlatılamadı.", tw: "無法重新啟動所有應用程式。", ko: "일부 앱을 다시 시작하지 못했습니다.", uk: "Не вдалося перезапустити всі програми.").into(),
            },
        };
        *WR_CHECK.lock().unwrap() = Some(next);
        ping();
    });
}

/// Runs `WinRust.exe` with `args` silently elevated (used by the Auto-update switch).
pub(super) fn run_winrust(args: &'static str) {
    let exe = winrust_common::install::self_exe();
    if !exe.is_file() {
        return;
    }
    let toggle = matches!(args, "autoupdate on" | "autoupdate off" | "autoupdate notify on" | "autoupdate notify off");
    std::thread::spawn(move || {
        let code = run_elevated_hidden(&exe, args);
        let notice = match code {
            Err(_) => Some(t!("Команда не запущена или отменена.", "The command was canceled or could not start.", tw: "已取消操作或無法啟動 WinRust。", uk: "Команду не запущено або скасовано.")),
            Ok(0) => None,
            Ok(_) if toggle => Some(t!("Не удалось изменить все параметры обновления. Проверьте задачу WinRust-update.", "The update preference or scheduled task could not be changed. Check WinRust-update.", tw: "更新設定或排程工作未能變更，請檢查 WinRust-update 排程。", uk: "Не вдалося змінити всі параметри оновлення. Перевірте завдання WinRust-update.")),
            Ok(_) => None,
        };
        if let Some(msg) = notice {
            unsafe { MessageBoxW(std::ptr::null_mut(), wide(msg).as_ptr(), wide("WinRust").as_ptr(), MB_ICONWARNING) };
        }
        ping();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_text_shows_the_counts_that_are_known() {
        assert_eq!(cpu_text("Intel Core i7", 8, 16), "Intel Core i7 (ядер: 8, логических процессоров: 16)");
        assert_eq!(cpu_text("Intel Core i7", 8, 0), "Intel Core i7 (ядер: 8)");
        assert_eq!(cpu_text("Intel Core i7", 0, 16), "Intel Core i7 (логических процессоров: 16)");
        assert_eq!(cpu_text("Intel Core i7", 0, 0), "Intel Core i7");
        assert_eq!(cpu_text("", 0, 0), "?");
    }

    #[test]
    fn core_records_count_only_processor_cores() {
        assert_eq!(core_records(&[RelationProcessorCore, RelationProcessorCore, 2, RelationProcessorCore]), 3);
        assert_eq!(core_records(&[]), 0);
    }

    #[test]
    fn drive_used_reports_the_used_share() {
        assert_eq!(drive_used(200 << 30, 500 << 30), "300.0 GB из 500.0 GB занято");
        assert_eq!(drive_used(600 << 30, 500 << 30), "0.0 GB из 500.0 GB занято");
    }
}
