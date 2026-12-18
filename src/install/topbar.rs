//! topbar: the bottom bar instead of the taskbar, plus reshell hotkeys and the PowerShell profile block.
use crate::*;

pub(crate) fn bar_dir() -> PathBuf {
    program_files().join("topbar")
}

pub(crate) const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

// topbar.cfg next to topbar.exe (the bar re-reads it every few seconds). Missing file = OneDrive hidden.
pub(crate) fn cfg_path() -> PathBuf {
    bar_dir().join("topbar.cfg")
}

pub(crate) fn od_hidden() -> bool {
    fs::read_to_string(cfg_path()).map_or(true, |c| !c.contains("hide_onedrive=0"))
}

pub(crate) fn set_od_hidden(v: bool) -> Result<(), String> {
    fs::create_dir_all(bar_dir()).and_then(|_| fs::write(cfg_path(), format!("hide_onedrive={}\n", v as u8))).map_err(|e| e.to_string())
}

// PowerShell profile block (profile.ps1 next to this file: zoxide, grep->rg, ll->eza, cat->bat) that lives exactly as long as topbar is installed.
// Written to Windows PowerShell 5.1 and, if installed, pwsh 7 (each has its own $PROFILE).
// The profile is the signed-in user's (session.rs), also when UAC was answered with another administrator.
pub(crate) fn ps_strip() -> String {
    format!(r"{} $t=[string]$(if(Test-Path $p){{Get-Content $p -Raw}}); $t=[regex]::Replace($t,'(?s)# >>> topbar >>>.*?# <<< topbar <<<\r?\n?','');", profile_path())
}
pub(crate) const PS_BLOCK: &str = include_str!("profile.ps1");
pub(crate) const SHELLS: [&str; 2] = ["powershell", "pwsh"];

// Where scripts are not allowed (the Windows default is Restricted) a profile only prints an error in every new window, so
// there the block is not written and an earlier one is taken out. Process scope is ours, not the user's: skipped.
pub(crate) fn profile_install() -> Result<(), String> {
    let add = "New-Item -Force -ItemType Directory (Split-Path $p) | Out-Null; Set-Content $p ($t.TrimEnd() + [Environment]::NewLine + $b) -Encoding utf8";
    let remove = "if($t.Trim()){Set-Content $p $t -Encoding utf8}else{Remove-Item $p}";
    shells_run(&format!("{}$b=@'\n{PS_BLOCK}'@; $e=Get-ExecutionPolicy -List | Where-Object {{$_.Scope -ne 'Process' -and $_.ExecutionPolicy -ne 'Undefined'}} | Select-Object -First 1; if([string]$e.ExecutionPolicy -match '^(RemoteSigned|Unrestricted|Bypass)$'){{{add}}}elseif((Test-Path $p) -and ([string](Get-Content $p -Raw)).Contains('# >>> topbar >>>')){{{remove}}}", ps_strip()))
}

pub(crate) fn profile_uninstall() -> Result<(), String> {
    // delete the file if nothing but our block was in it
    shells_run(&format!("{} if($t.Trim()){{Set-Content $p $t -Encoding utf8}}elseif(Test-Path $p){{Remove-Item $p}}", ps_strip()))
}

/// Runs `script` in every shell. Only the first (always present) can fail the call: a missing pwsh is not an error.
pub(crate) fn shells_run(script: &str) -> Result<(), String> {
    let r = run(SHELLS[0], &["-NoProfile", "-Command", script]);
    let _ = run(SHELLS[1], &["-NoProfile", "-Command", script]);
    r
}

pub(crate) fn bar_install() -> Result<(), String> {
    with_payload(&["topbar.exe", "rs-du.exe", "reshell.exe", "oxid-settings.exe"], |d| {
        fs::create_dir_all(bar_dir()).map_err(|e| e.to_string())?;
        let _ = run("taskkill", &["/f", "/im", "oxid-settings.exe"]);
        put(&d.join("oxid-settings.exe"), &bar_dir().join("oxid-settings.exe"))?;
        let dst = bar_dir().join("topbar.exe");
        let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
        put(&d.join("topbar.exe"), &dst)?;
        fs::create_dir_all(tm_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rs-du.exe"), &tm_dir().join("rs-du.exe"))?; // topbar menu "Чистильщик диска"
        let rsh = bar_dir().join("reshell.exe"); // Win+1/2/3 desktop hotkeys, no args = hotkeys
        let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
        put(&d.join("reshell.exe"), &rsh)?;
        if logon_task("reshell", &rsh) {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
        } else {
            run("reg", &["add", RUN_KEY, "/v", "reshell", "/t", "REG_SZ", "/d", &format!("\"{}\"", rsh.display()), "/f"])?; // fallback
        }
        let _ = winrust_common::launch::program(&rsh.to_string_lossy());
        run(dst.to_str().unwrap(), &["--restore"])?; // clean state in case a killed instance left the taskbar hidden
        // The bar runs elevated (a task with the highest run level starts it at logon without a UAC prompt): that lets it close
        // elevated windows and click elevated apps' tray icons. It starts everything else through explorer, i.e. unelevated.
        // Fallback when the task cannot be made: the plain Run key and a normal-rights bar.
        if user_task("topbar", &dst, "", true, crate::task::When::Logon).is_ok() && crate::task::run("topbar").is_ok() {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
        } else {
            WARN.lock().unwrap().push(t!("задача topbar не создана: запуск через Run, без прав администратора", "topbar task was not created: it starts via Run, without administrator rights", ja: "topbar タスクを作成できませんでした: 管理者権限なしで Run 経由で起動します", pt: "a tarefa topbar não foi criada: ela inicia pelo Run, sem direitos de administrador", zh: "topbar 计划任务未创建：它将通过 Run 启动，没有管理员权限", es: "no se creó la tarea topbar: se inicia mediante Run, sin permisos de administrador", de: "Aufgabe topbar wurde nicht erstellt: Sie startet über Run, ohne Administratorrechte", fr: "la tâche topbar n’a pas été créée : elle démarre via Run, sans droits d’administrateur", tr: "topbar görevi oluşturulamadı: yönetici izni olmadan Çalıştır üzerinden başlayacak", tw: "未建立 topbar 排程工作：它將透過 Run 機碼啟動，且不具系統管理員權限").into());
            run("reg", &["add", RUN_KEY, "/v", "topbar", "/t", "REG_SZ", "/d", &format!("\"{}\"", dst.display()), "/f"])?;
            let _ = winrust_common::launch::program(&dst.to_string_lossy()); // normal user token, like rs-launcher
        }
        soft(t!("профиль PowerShell не записан", "PowerShell profile was not written", ja: "PowerShell プロファイルを書き込めませんでした", pt: "o perfil do PowerShell não foi gravado", zh: "PowerShell 配置文件未写入", es: "no se escribió el perfil de PowerShell", de: "Das PowerShell-Profil wurde nicht geschrieben", fr: "le profil PowerShell n’a pas été écrit", tr: "PowerShell profili yazılamadı", tw: "未寫入 PowerShell 設定檔"), profile_install()); // a shell nicety, must not fail the bar install
        Ok(())
    })
}

pub(crate) fn bar_uninstall() -> Result<(), String> {
    let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
    let _ = crate::task::delete("topbar");
    let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
    let _ = crate::task::delete("reshell");
    let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
    let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
    let _ = run("taskkill", &["/f", "/im", "oxid-settings.exe"]);
    let _ = profile_uninstall();
    let r = run(bar_dir().join("topbar.exe").to_str().unwrap(), &["--restore"]); // a killed bar cannot restore the taskbar itself
    if !rx_dir().join("rust-explorer.exe").is_file() {
        winrust_common::settings::ensure_explorer_shell(); // with rust-explorer still there, rs-shell keeps the session
    }
    let _ = fs::remove_dir_all(bar_dir());
    cleaner_release(tm_dir().join("rtaskmgr-win32.exe").is_file());
    r
}
