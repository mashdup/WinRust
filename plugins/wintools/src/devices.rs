//! Devices grouped by class (absent ones too on request), problem codes, enable/disable, rescan, and Windows' own
//! driver update, rollback and removal. Changes need administrator.
use crate::gui::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use winrust_common::{t, tf};

/// Disabling one of these can leave no screen, disk or input to undo it with.
const PROTECTED: [&str; 11] = ["system", "computer", "diskdrive", "display", "keyboard", "mouse", "hidclass", "hdc", "scsiadapter", "volume", "processor"];

#[derive(Clone)]
struct Dev {
    data: SP_DEVINFO_DATA,
    name: String,
    class: String,
    maker: String,
    hwid: String,
    problem: u32,
    absent: bool,
}

thread_local! {
    static DEVS: RefCell<Vec<Dev>> = const { RefCell::new(Vec::new()) };
    static SET: Cell<HDEVINFO> = const { Cell::new(0 as HDEVINFO) };
    static CTL: Cell<[isize; 2]> = const { Cell::new([0; 2]) }; // tree, info
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
}

fn ctl_h(i: usize) -> HWND {
    CTL.get()[i] as HWND
}

fn property(set: HDEVINFO, d: &SP_DEVINFO_DATA, what: u32) -> String {
    let mut b = [0u16; 512];
    let ok = unsafe { SetupDiGetDeviceRegistryPropertyW(set, d, what, null_mut(), b.as_mut_ptr().cast(), 1022, null_mut()) } != 0;
    if ok { from_w(&b) } else { String::new() } // a multi-string gives its first line
}

fn load() {
    if SET.get() != 0 as HDEVINFO {
        unsafe { SetupDiDestroyDeviceInfoList(SET.get()) };
    }
    let present = if HIDDEN.get() { 0 } else { DIGCF_PRESENT };
    let set = unsafe { SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | present) };
    SET.set(set);
    let mut devs = vec![];
    for i in 0.. {
        let mut d: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        d.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInfo(set, i, &mut d) } == 0 {
            break;
        }
        let mut name = property(set, &d, SPDRP_FRIENDLYNAME);
        if name.is_empty() {
            name = property(set, &d, SPDRP_DEVICEDESC);
        }
        let (mut status, mut problem) = (0, 0);
        // no status at all = the device is not there now
        let absent = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, d.DevInst, 0) } != 0;
        if absent || status & DN_HAS_PROBLEM == 0 {
            problem = 0;
        }
        devs.push(Dev { data: d, name, class: property(set, &d, SPDRP_CLASS), maker: property(set, &d, SPDRP_MFG), hwid: property(set, &d, SPDRP_HARDWAREID), problem, absent });
    }
    let tree = ctl_h(0);
    send(tree, TVM_DELETEITEM, 0, TVI_ROOT);
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, d) in devs.iter().enumerate() {
        let mut b = [0u16; 256];
        let ok = unsafe { SetupDiGetClassDescriptionW(&d.data.ClassGuid, b.as_mut_ptr(), 256, null_mut()) } != 0;
        groups.entry(if ok { from_w(&b) } else { t!("Другие устройства", "Other devices").into() }).or_default().push(i);
    }
    DEVS.set(devs.clone());
    for (class, mut ids) in groups {
        ids.sort_by_key(|&i| devs[i].name.to_lowercase());
        let top = node(tree, 0, &class, -1, true);
        let mut broken = false;
        for i in ids {
            let d = &devs[i];
            broken |= d.problem != 0;
            let label = match (d.absent, d.problem) {
                (true, _) => format!("{} ({})", d.name, t!("отсутствует", "not connected")),
                (false, 0) => d.name.clone(),
                _ => format!("⚠ {}", d.name),
            };
            node(tree, top, &label, i as isize, false);
        }
        if broken {
            expand(tree, top);
        }
    }
    set_text(ctl_h(1), "");
}

fn selected_dev() -> Option<Dev> {
    let item = tree_next(ctl_h(0), TVGN_CARET, 0);
    let i = tree_param(ctl_h(0), item).filter(|&i| i >= 0)? as usize;
    DEVS.with_borrow(|v| v.get(i).cloned())
}

fn problem_text(code: u32) -> String {
    match code {
        0 => t!("Работает нормально", "Working properly").into(),
        22 => t!("Отключено (код 22)", "Disabled (code 22)").into(),
        28 => t!("Нет драйвера (код 28)", "No driver (code 28)").into(),
        c => tf!("Ошибка, код {c}", "Problem, code {c}"),
    }
}

fn describe() {
    let s = selected_dev().map_or(String::new(), |d| {
        let status = if d.absent { t!("Не подключено", "Not connected").into() } else { problem_text(d.problem) };
        format!("{}\r\n\r\n{}: {}\r\n{}: {}\r\n{}: {}\r\nID: {}", d.name, t!("Состояние", "Status"), status, t!("Изготовитель", "Manufacturer"), d.maker, t!("Класс", "Class"), d.class, d.hwid)
    });
    set_text(ctl_h(1), &s);
}

fn change(h: HWND, enable: bool) {
    let Some(d) = selected_dev() else { return };
    if !enable {
        if PROTECTED.contains(&d.class.to_lowercase().as_str()) {
            return info(h, t!("Это устройство нужно самой системе, отключать его здесь нельзя", "Windows needs this device; it cannot be disabled here"));
        }
        if !confirm(h, &tf!("Отключить «{}»?", "Disable '{}'?", d.name)) {
            return;
        }
    }
    let mut p: SP_PROPCHANGE_PARAMS = unsafe { std::mem::zeroed() };
    p.ClassInstallHeader = SP_CLASSINSTALL_HEADER { cbSize: size_of::<SP_CLASSINSTALL_HEADER>() as u32, InstallFunction: DIF_PROPERTYCHANGE };
    p.StateChange = if enable { DICS_ENABLE } else { DICS_DISABLE };
    p.Scope = DICS_FLAG_GLOBAL;
    let ok = unsafe {
        SetupDiSetClassInstallParamsW(SET.get(), &d.data, &p.ClassInstallHeader, size_of::<SP_PROPCHANGE_PARAMS>() as u32) != 0 && SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, SET.get(), &d.data) != 0
    };
    if ok {
        load();
    } else {
        let code = std::io::Error::last_os_error();
        info(h, &format!("{code}\n\n{}", t!("Нужны права администратора: меню «Действие».", "Administrator rights are needed: see the Action menu.")));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Driver {
    Update,
    Rollback,
    Uninstall,
}

/// Windows' own driver calls (newdev.dll), so its wizard, checks and restore points apply.
fn driver(h: HWND, what: Driver) {
    let Some(d) = selected_dev() else { return };
    let protected = PROTECTED.contains(&d.class.to_lowercase().as_str()) && !d.absent;
    if what == Driver::Uninstall && protected {
        return info(h, t!("Это устройство нужно самой системе, удалять его здесь нельзя", "Windows needs this device; it cannot be removed here"));
    }
    let ask = match what {
        Driver::Update => None,
        Driver::Rollback => Some(tf!("Откатить драйвер «{}» к предыдущему?", "Roll '{}' back to its previous driver?", d.name)),
        Driver::Uninstall => Some(tf!("Удалить устройство «{}»?", "Remove the device '{}'?", d.name)),
    };
    if ask.is_some_and(|q| !confirm(h, &q)) {
        return;
    }
    let mut reboot = 0;
    let ok = unsafe {
        match what {
            Driver::Update => DiShowUpdateDevice(h, SET.get(), &d.data, 0, &mut reboot),
            Driver::Rollback => DiRollbackDriver(SET.get(), &d.data, h, 0, &mut reboot),
            Driver::Uninstall => DiUninstallDevice(h, SET.get(), &d.data, 0, &mut reboot),
        }
    } != 0;
    if !ok {
        let code = std::io::Error::last_os_error();
        // the wizard reports "cancelled" when it is just closed
        if code.raw_os_error() != Some(ERROR_CANCELLED as i32) {
            info(h, &format!("{code}\n\n{}", t!("Нужны права администратора: меню «Действие».", "Administrator rights are needed: see the Action menu.")));
        }
        return;
    }
    if reboot != 0 {
        info(h, t!("Изменения вступят в силу после перезагрузки", "The change takes effect after a restart"));
    }
    load();
}

fn rescan() {
    let mut root = 0;
    unsafe {
        if CM_Locate_DevNodeW(&mut root, null(), 0) == 0 {
            CM_Reenumerate_DevNode(root, CM_REENUMERATE_SYNCHRONOUS);
        }
    }
    load();
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            let tree = tree(h, 1);
            let info = ctl(h, "EDIT", "", (ES_MULTILINE | ES_READONLY) as u32, WS_EX_CLIENTEDGE, 2);
            CTL.set([tree as isize, info as isize]);
            menu(h, &[(t!("Действие", "Action"), &[
                (1, t!("Включить", "Enable")),
                (2, t!("Отключить…", "Disable…")),
                (0, ""),
                (6, t!("Обновить драйвер…", "Update driver…")),
                (7, t!("Откатить драйвер…", "Roll back driver…")),
                (8, t!("Удалить устройство…", "Uninstall device…")),
                (0, ""),
                (9, t!("Показать или скрыть отсутствующие", "Show or hide absent devices")),
                (3, t!("Искать новое оборудование", "Scan for hardware changes")),
                (4, t!("Обновить\tF5", "Refresh\tF5")),
                (5, t!("Перезапустить от администратора", "Restart as administrator")),
            ])]);
            load();
        }
        WM_SIZE => {
            let (cx, cy) = client(h);
            place(ctl_h(0), 0, 0, cx * 3 / 5, cy);
            place(ctl_h(1), cx * 3 / 5, 0, cx - cx * 3 / 5, cy);
        }
        WM_NOTIFY => {
            if notification(lp) == (1, TVN_SELCHANGEDW) {
                describe();
            }
        }
        // menu and keys only: a control with the same id (the path field, the details box) sends WM_COMMAND too
        WM_COMMAND if lp == 0 => match wp & 0xffff {
            1 => change(h, true),
            2 => change(h, false),
            3 => rescan(),
            4 => load(),
            5 => elevate(h, "devices"),
            6 => driver(h, Driver::Update),
            7 => driver(h, Driver::Rollback),
            8 => driver(h, Driver::Uninstall),
            9 => {
                HIDDEN.set(!HIDDEN.get());
                load();
            }
            _ => {}
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}

pub fn run() {
    let h = window("wintools-devices", t!("Диспетчер устройств", "Device Manager"), 860, 600, proc, MAIN, 0);
    crate::gui::run(h, &[(false, VK_F5, 4)]);
}
