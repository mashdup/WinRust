//! rust-settings: the text prompt and the Wi-Fi dialogs.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

// Keep the search box in the fixed title area when the list scrolls.
pub(super) fn search_rect(cw: i32, dpi: i32) -> (RECT, RECT) {
    let p = |n: i32| n * dpi / 96;
    let (l, right) = col(cw, dpi);
    let width = ((right - l) / 2).min(p(320));
    let r = RECT { left: right - width, top: p(24), right, bottom: p(64) };
    let indent = if width >= p(244) { 110 } else { 34 };
    (r, RECT { left: r.left + p(indent), top: p(34), right: right - p(8), bottom: p(56) })
}

pub(super) unsafe fn open_app_search(hwnd: HWND) {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let (dpi, font) = APP.with_borrow(|a| (a.dpi, a.fonts[0]));
        let (_, e) = search_rect(rc.right, dpi);
        let style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32;
        let ed = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), style, e.left, e.top, e.right - e.left, e.bottom - e.top, hwnd, APP_SEARCH as HMENU, GetModuleHandleW(null()), null());
        if ed.is_null() { return; }
        SendMessageW(ed, WM_SETFONT, font as usize, 0);
        SendMessageW(ed, EM_LIMITTEXT, 256, 0);
        EDIT_PROC.store(SetWindowLongPtrW(ed, GWLP_WNDPROC, edit_proc as *const () as isize), std::sync::atomic::Ordering::Relaxed);
        SetFocus(ed);
    }
}

pub(super) static EDIT_PROC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The field's own procedure, which keeps Enter and Esc (a single-line edit only beeps at them) for the window.
pub(super) unsafe extern "system" fn edit_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_KEYDOWN && GetDlgCtrlID(h) == APP_SEARCH {
            match wp as u16 {
                VK_ESCAPE if GetWindowTextLengthW(h) > 0 => { SetWindowTextW(h, wide("").as_ptr()); return 0; }
                VK_RETURN => { SetFocus(GetParent(h)); return 0; }
                VK_ESCAPE | VK_UP | VK_DOWN => { PostMessageW(GetParent(h), msg, wp, lp); return 0; }
                VK_F | VK_A if GetKeyState(VK_CONTROL as i32) < 0 => { SendMessageW(h, EM_SETSEL, 0, -1); return 0; }
                _ => {}
            }
        }
        match msg {
            WM_KEYDOWN if wp == VK_RETURN as usize || wp == VK_ESCAPE as usize => {
                PostMessageW(GetParent(h), WM_EDIT_KEY, wp, 0); // posted: the field is destroyed there
                0
            }
            WM_CHAR if wp == 13 || wp == 27 || (matches!(wp, 1 | 6) && GetDlgCtrlID(h) == APP_SEARCH) => 0,
            _ => CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(EDIT_PROC.load(std::sync::atomic::Ordering::Relaxed)), h, msg, wp, lp),
        }
    }
}

pub(super) unsafe fn close_prompt(hwnd: HWND) {
    unsafe {
        let ed = APP.with_borrow_mut(|a| {
            a.prompt = None;
            std::mem::take(&mut a.edit)
        });
        if ed != 0 {
            SetWindowTextW(ed as HWND, wide("").as_ptr());
            DestroyWindow(ed as HWND);
            SetFocus(hwnd);
        }
    }
}

/// Shows the prompt with an empty text field (hidden characters for a password).
pub(super) unsafe fn open_prompt(hwnd: HWND, pr: Prompt) {
    unsafe {
        close_prompt(hwnd);
        let key = matches!(pr, Prompt::Key(..) | Prompt::EapPass(..) | Prompt::HotPass);
        let limit = match pr {
            Prompt::Ssid => 32,
            Prompt::Proxy(_) => 300,
            Prompt::EapUser(_) => 64,
            Prompt::HotName => 32,
            Prompt::HotPass => 63,
            _ => 128,
        };
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let (dpi, font) = APP.with_borrow(|a| (a.dpi, a.fonts[0]));
        let (_, e) = bar(rc.right, rc.bottom, dpi);
        let style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32 | if key { ES_PASSWORD as u32 } else { 0 };
        let ed = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), style, e.left, e.top, e.right - e.left, e.bottom - e.top, hwnd, null_mut(), GetModuleHandleW(null()), null());
        if ed.is_null() {
            return;
        }
        SendMessageW(ed, WM_SETFONT, font as usize, 0);
        SendMessageW(ed, EM_LIMITTEXT, limit, 0);
        SendMessageW(ed, EM_SETMARGINS, 3, (6 * dpi / 96 * 0x10001) as isize); // left and right
        EDIT_PROC.store(SetWindowLongPtrW(ed, GWLP_WNDPROC, edit_proc as *const () as isize), std::sync::atomic::Ordering::Relaxed);
        SetFocus(ed);
        APP.with_borrow_mut(|a| (a.prompt, a.edit, a.msg) = (Some(pr), ed as isize, None));
        InvalidateRect(hwnd, null(), 0);
    }
}

/// The field's text; the buffer it passed through is wiped (it may be a password).
pub(super) unsafe fn edit_text(ed: isize) -> String {
    unsafe {
        let mut buf = vec![0u16; 320];
        let n = GetWindowTextW(ed as HWND, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        let s = String::from_utf16_lossy(&buf[..n]);
        buf.fill(0);
        s
    }
}

/// A connection was started: the bottom bar says so until its result comes (or 30 s pass).
pub(super) unsafe fn start_wait(hwnd: HWND, ssid: String, profile: String, new: bool) {
    unsafe {
        APP.with_borrow_mut(|a| {
            a.msg = Some(tf!("Подключение к «{}»…", "Connecting to \"{}\"…", ja: "「{}」に接続中…", pt: "Conectando a \"{}\"…", zh: "正在连接“{}”…", es: "Conectando a «{}»…", de: "Verbindung mit „{}“ wird hergestellt …", fr: "Connexion à « {} »…", tr: "\"{}\" ağına bağlanılıyor…", tw: "正在連線至「{}”…", ssid));
            a.connecting = Some((ssid, profile, new));
        });
        SetTimer(hwnd, 3, 30_000, None);
    }
}

/// A new network: saves its profile and connects, or shows why not.
pub(super) unsafe fn add_network(hwnd: HWND, n: &wifi::Net, sec: wifi::Sec, key: &str, hidden: bool) -> bool {
    unsafe {
        match wifi::add_and_connect(&n.ssid, &n.raw, sec, key, hidden, Some(&n.iface)) {
            Ok(p) => {
                close_prompt(hwnd);
                start_wait(hwnd, n.ssid.clone(), p, true);
                true
            }
            Err(e) => {
                APP.with_borrow_mut(|a| a.msg = Some(e));
                false
            }
        }
    }
}

/// Enter in the prompt: the hidden network's name leads to its password; a password saves the network and connects.
pub(super) unsafe fn submit_prompt(hwnd: HWND) {
    unsafe {
        let ed = APP.with_borrow(|a| a.edit);
        let mut s = edit_text(ed);
        match APP.with_borrow_mut(|a| a.prompt.take()) {
            Some(Prompt::Ssid) if s.trim().is_empty() || s.len() > 32 => {
                APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::Ssid), Some(t!("Имя сети: от 1 до 32 байт", "Network name: 1 to 32 bytes", ja: "ネットワーク名: 1 ～ 32 バイト", pt: "Nome da rede: de 1 a 32 bytes", zh: "网络名称：1 到 32 字节", es: "Nombre de red: de 1 a 32 bytes", de: "Netzwerkname: 1 bis 32 Byte", fr: "Nom du réseau : 1 à 32 octets", tr: "Ağ adı: 1-32 bayt", tw: "網路名稱：1 至 32 位元組").into())));
            }
            Some(Prompt::Ssid) => {
                let n = wifi::Net { raw: s.as_bytes().to_vec(), ssid: s.clone(), quality: 0, connected: false, profile: None, sec: Some(wifi::Sec::Wpa2 { tkip: false }), eap: None, iface: std::mem::zeroed() };
                open_prompt(hwnd, Prompt::Key(n, true));
            }
            Some(Prompt::Proxy(pac)) => {
                let v = s.trim().to_string();
                if if pac { ext::valid_pac(&v) } else { ext::valid_proxy(&v) } {
                    ext::set_proxy(pac, &v);
                    close_prompt(hwnd);
                    refresh_page(hwnd);
                } else {
                    APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::Proxy(pac)), Some(t!("Неверный адрес", "Not a valid address", ja: "無効なアドレスです", pt: "Endereço inválido", zh: "地址无效", es: "No es una dirección válida", de: "Keine gültige Adresse", fr: "Adresse non valide", tr: "Geçerli bir adres değil", tw: "位址無效").into())));
                }
            }
            Some(Prompt::HotName) if !hotspot::valid_ssid(&s) => {
                APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::HotName), Some(t!("Имя сети: от 1 до 32 байт", "Network name: 1 to 32 bytes", ja: "ネットワーク名: 1 ～ 32 バイト", pt: "Nome da rede: de 1 a 32 bytes", zh: "网络名称：1 到 32 字节", es: "Nombre de red: de 1 a 32 bytes", de: "Netzwerkname: 1 bis 32 Byte", fr: "Nom du réseau : 1 à 32 octets", tr: "Ağ adı: 1-32 bayt", tw: "網路名稱：1 至 32 位元組").into())));
            }
            Some(Prompt::HotPass) if !hotspot::valid_pass(&s) => {
                APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::HotPass), Some(t!("Пароль: от 8 до 63 символов латиницей", "Password: 8 to 63 ASCII characters", ja: "パスワード: ASCII 8 ～ 63 文字", pt: "Senha: de 8 a 63 caracteres ASCII", zh: "密码：8 到 63 个 ASCII 字符", es: "Contraseña: de 8 a 63 caracteres ASCII", de: "Kennwort: 8 bis 63 ASCII-Zeichen", fr: "Mot de passe : 8 à 63 caractères ASCII", tr: "Parola: 8-63 ASCII karakter", tw: "密碼：8 至 63 個 ASCII 字元").into())));
                SendMessageW(ed as HWND, EM_SETSEL, 0, -1);
            }
            Some(Prompt::HotName) => {
                close_prompt(hwnd);
                hotspot::configure(Some(s.trim().to_string()), None, ping);
            }
            Some(Prompt::HotPass) => {
                close_prompt(hwnd);
                hotspot::configure(None, Some(s.clone()), ping);
            }
            Some(Prompt::EapUser(n)) if s.trim().is_empty() => APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::EapUser(n)), Some(t!("Введите имя пользователя", "Enter the user name", ja: "ユーザー名を入力してください", pt: "Digite o nome de usuário", zh: "输入用户名", es: "Escribe el nombre de usuario", de: "Benutzernamen eingeben", fr: "Saisissez le nom d’utilisateur", tr: "Kullanıcı adını gir", tw: "請輸入使用者名稱").into()))),
            Some(Prompt::EapUser(n)) => open_prompt(hwnd, Prompt::EapPass(n, s.trim().to_string())),
            Some(Prompt::EapPass(n, user)) => match wifi::add_eap_and_connect(&n.ssid, &n.raw, n.eap.unwrap_or("WPA2"), &user, &s, false, Some(&n.iface)) {
                Ok(profile) => {
                    close_prompt(hwnd);
                    start_wait(hwnd, n.ssid.clone(), profile, true);
                }
                Err(e) => {
                    APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::EapPass(n, user)), Some(e)));
                    SendMessageW(ed as HWND, EM_SETSEL, 0, -1);
                }
            },
            Some(Prompt::Key(n, hidden)) => {
                let sec = if hidden && s.is_empty() { wifi::Sec::Open } else { n.sec.unwrap_or(wifi::Sec::Wpa2 { tkip: false }) };
                if !add_network(hwnd, &n, sec, &s, hidden) {
                    APP.with_borrow_mut(|a| a.prompt = Some(Prompt::Key(n, hidden)));
                    SendMessageW(ed as HWND, EM_SETSEL, 0, -1);
                }
            }
            None => {}
        }
        s.as_bytes_mut().fill(0);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// A click on a Wi-Fi network.
pub(super) unsafe fn wifi_click(hwnd: HWND, n: wifi::Net) {
    unsafe {
        close_prompt(hwnd);
        match (&n.profile, n.sec) {
            _ if n.connected => APP.with_borrow_mut(|a| a.msg = Some(t!("Отключить или забыть: правая кнопка мыши", "Disconnect or forget: right click", ja: "切断または削除: 右クリック", pt: "Desconectar ou esquecer: botão direito", zh: "断开或忘记：右键", es: "Desconectar u olvidar: clic derecho", de: "Trennen oder entfernen: Rechtsklick", fr: "Déconnecter ou oublier : clic droit", tr: "Bağlantıyı kesmek veya unutmak için sağ tıkla", tw: "中斷連線或忘記網路：按右鍵").into())),
            (Some(p), _) => {
                if wifi::connect(p, &n.iface) {
                    start_wait(hwnd, n.ssid.clone(), p.clone(), false);
                }
            }
            (None, Some(s)) if !s.needs_key() => drop(add_network(hwnd, &n, s, "", false)),
            (None, Some(_)) => open_prompt(hwnd, Prompt::Key(n, false)),
            (None, None) if n.eap.is_some() => open_prompt(hwnd, Prompt::EapUser(n)),
            (None, None) => APP.with_borrow_mut(|a| a.msg = Some(t!("Эта сеть входит сертификатом: такие сети не поддерживаются", "This network signs in with a certificate: not supported", ja: "このネットワークは証明書でサインインします: 非対応です", pt: "Esta rede entra com um certificado: sem suporte", zh: "此网络使用证书登录：不支持", es: "Esta red inicia sesión con un certificado: no compatible", de: "Dieses Netzwerk meldet sich mit einem Zertifikat an: nicht unterstützt", fr: "La connexion à ce réseau utilise un certificat : non pris en charge", tr: "Bu ağ sertifikayla oturum açıyor: desteklenmiyor", tw: "此網路使用憑證登入：不支援").into())),
        }
        SetTimer(hwnd, 2, 1500, None); // look again soon: the list changes as the connection goes
    }
}

/// Right click on a saved network: disconnect / connect, forget.
pub(super) unsafe fn wifi_menu(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let device = APP.with_borrow(|a| {
            (x >= a.dpi * SIDE / 96).then(|| row_at_scrolled(a, y)).flatten().and_then(|i| match a.pages.get(a.page)?.rows.get(i)? {
                Row::Item(name, _, Cmd::BtDevice(id)) => Some((name.clone(), id.clone())),
                _ => None,
            })
        });
        if let Some((name, id)) = device {
            let (on, remove) = (wide(t!("Подключить", "Connect", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線")), wide(t!("Удалить устройство", "Remove device", ja: "デバイスを削除", pt: "Remover dispositivo", zh: "删除设备", es: "Quitar dispositivo", de: "Gerät entfernen", fr: "Supprimer l’appareil", tr: "Cihazı kaldır", tw: "移除裝置")));
            let m = CreatePopupMenu();
            AppendMenuW(m, MF_STRING, 1, on.as_ptr());
            AppendMenuW(m, MF_STRING, 2, remove.as_ptr());
            let mut pt = POINT { x, y };
            ClientToScreen(hwnd, &mut pt);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
            DestroyMenu(m);
            match cmd {
                1 => bt::connect(name, ping),
                2 => bt::unpair(id, ping),
                _ => {}
            }
            return;
        }
        let hit = APP.with_borrow(|a| {
            (x >= a.dpi * SIDE / 96).then(|| row_at_scrolled(a, y)).flatten().and_then(|i| match a.pages.get(a.page)?.rows.get(i)? {
                Row::Wifi(n, _) if n.profile.is_some() => Some(n.clone()),
                _ => None,
            })
        });
        let Some(n) = hit else { return };
        let Some(profile) = n.profile.clone() else { return };
        let (on, off, forget) = (wide(t!("Подключить", "Connect", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線")), wide(t!("Отключить", "Disconnect", ja: "切断", pt: "Desconectar", zh: "断开连接", es: "Desconectar", de: "Trennen", fr: "Déconnecter", tr: "Bağlantıyı kes", tw: "中斷連線")), wide(t!("Забыть сеть", "Forget network", ja: "ネットワークを削除", pt: "Esquecer rede", zh: "忘记网络", es: "Olvidar red", de: "Netzwerk entfernen", fr: "Oublier le réseau", tr: "Ağı unut", tw: "忘記網路")));
        let m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, if n.connected { off.as_ptr() } else { on.as_ptr() });
        AppendMenuW(m, MF_STRING, 2, forget.as_ptr());
        let mut pt = POINT { x, y };
        ClientToScreen(hwnd, &mut pt);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
        DestroyMenu(m);
        match cmd {
            1 if n.connected => drop(wifi::disconnect()),
            1 => wifi_click(hwnd, n),
            2 => drop(wifi::forget(&profile)),
            _ => return,
        }
        SetTimer(hwnd, 2, 1500, None);
        InvalidateRect(hwnd, null(), 0);
    }
}
