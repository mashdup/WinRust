//! rust-explorer: the main window's message handlers
//! (one function per arm of `proc`; shares the parent's items through `super::*`).
#![allow(unsafe_op_in_unsafe_fn)] // the arms sat inside an unsafe block

use super::*;

pub(super) static TX: std::sync::OnceLock<std::sync::mpsc::Sender<(u32, usize, PathBuf)>> = std::sync::OnceLock::new();

thread_local! { static RETRY: std::cell::RefCell<Option<(usize, String, String)>> = const { std::cell::RefCell::new(None) }; } // a rename refused for bad characters: (row, name it was for, typed text) to reopen the editor on (#683)

pub(super) unsafe fn on_create(h: HWND) -> LRESULT {
        ui::set_dpi(GetDpiForWindow(h));
        let inst = GetModuleHandleW(ptr::null());
        // desktop mode has no tab bar / address bar: the null handles are harmless to every SendMessage below
        let (mut tab, mut edit) = (0 as HWND, 0 as HWND);
        if !desk() {
            ui::dark_title(h);
            // the chrome (tabs, toolbar, address pill) is one painted window; the address box is a real edit inside its pill
            tab = CreateWindowExW(0, w("RxChrome").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, 0, 0, 0, 0, h, 0 as _, inst, ptr::null());
            ui::nav_init(CreateWindowExW(0, w("RxNav").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, h, 0 as _, inst, ptr::null()));
            edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, 0, 0, 0, tab, 0 as _, inst, ptr::null());
            EDIT_OLD.store(SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize), std::sync::atomic::Ordering::Relaxed);
        }
        let view = if desk() { LVS_ICON | WS_CLIPCHILDREN } else { LVS_REPORT };
        let mut glist: HWND = ptr::null_mut();
        let mut ghiml: isize = 0;
        let list = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | view | if desk() { 0 } else { LVS_OWNERDATA } | LVS_EDITLABELS | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS, 0, 0, 0, 0, h, 0 as _, inst, ptr::null());
        put(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
        let mut fi: SHFILEINFOW = std::mem::zeroed();
        let il = SHGetFileInfoW(w("C:\\").as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON);
        put(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, il as isize);
        if desk() {
            SetWindowTheme(list, w("Explorer").as_ptr(), ptr::null()); // modern translucent selection instead of classic solid blue
            apply_icon_size(list);
            // transparent background (the desktop paints it) and shadowed labels, readable on light wallpapers too
            let ex = LVS_EX_TRANSPARENTBKGND | 0x0080_0000; // LVS_EX_TRANSPARENTSHADOWTEXT
            put(list, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
            for msg in [LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR] { put(list, msg, 0, CLR_NONE); }
            put(list, LVM_SETTEXTCOLOR, 0, 0x00FF_FFFF);
            desk_alpha::attach(list);
            reload_wall();
            // like explorer's desktop: wallpaper apps look for a SHELLDLL_DefView under Progman
            CreateWindowExW(0, w("SHELLDLL_DefView").as_ptr(), ptr::null(), WS_CHILD, 0, 0, 0, 0, h, 0 as _, inst, ptr::null());
            watch_desktop(h as isize);
            SetTimer(h, 7, 2000, None); // live wallpaper on / off (desk::check_live)
        } else {
            SetTimer(h, 11, 1500, None); // refresh_if_changed
            THUMB_PX.store(ui::sc(saved_thumb_size()), Relaxed);
            let himl = ImageList_Create(thumb(), thumb(), ILC_COLOR32, 64, 64);
            put(list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, himl as isize);
            let _ = TX.set(sh::start_thumbs(h as isize));
            ST.with_borrow_mut(|st| st.himl = himl as isize);
            // the same columns, in the same order, as Explorer's details view
            col(list, 0, t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름"), ui::sc(360), false);
            col(list, 1, t!("Дата изменения", "Date modified", ja: "更新日時", pt: "Data de modificação", zh: "修改日期", es: "Fecha de modificación", de: "Änderungsdatum", fr: "Date de modification", tr: "Değiştirilme tarihi", tw: "修改日期"), ui::sc(160), false);
            col(list, 2, t!("Тип", "Type", ja: "種類", pt: "Tipo", zh: "类型", es: "Tipo", de: "Typ", tr: "Tür", tw: "類型", ko: "유형"), ui::sc(140), false);
            col(list, 3, t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기"), ui::sc(96), true);
            ui::style_browser_list(list, edit);
            if single_click() { put(list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_ONECLICKACTIVATE as usize, LVS_EX_ONECLICKACTIVATE as isize); }
            preview::attach(list);
            // the grouped icon view: a real list view (not LVS_OWNERDATA) because only that draws, folds and unfolds the
            // system's own groups; it is shown instead of `list` while the folder is grouped by date in the icon view
            glist = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | LVS_ICON | LVS_EDITLABELS | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS, 0, 0, 0, 0, h, 0 as _, inst, ptr::null());
            put(glist, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
            // own image list with `GROUP_HEAD_PAD` blank pixels above each picture (see pad_group)
            let gl = ImageList_Create(thumb(), thumb() + ui::sc(GROUP_HEAD_PAD), ILC_COLOR32, 64, 64);
            ghiml = gl as isize;
            put(glist, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, gl as isize);
            ui::style_browser_list(glist, edit);
            if single_click() { put(glist, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_ONECLICKACTIVATE as usize, LVS_EX_ONECLICKACTIVATE as isize); }
            preview::attach(glist);
        }
        ST.with_borrow_mut(|st| { st.list = list; st.main_list = list; st.glist = glist; st.ghiml = ghiml; st.tab = tab; st.edit = edit; st.tabs = vec![PathBuf::new()]; });
        if !desk() { ui::place_edit(tab); }
        clipcue::listen(h); // cut / copied files wait with a cue (#681)
        let _ = sh::register_drop(list as _, h as isize);
        if !glist.is_null() { let _ = sh::register_drop(glist as _, h as isize); }
        if !desk() { let _ = sh::register_drop(ui::nav_window() as _, h as isize); } // drops onto the left pane's folders
        if !desk() { let _ = sh::register_tab_drop(tab as _, h as isize); } // files dropped onto a tab go to its folder
        if desk() && icons_hidden() { ShowWindow(list, SW_HIDE); }
        // live wallpaper: the list is see-through (colour key), so over empty desktop OLE finds the wallpaper window under it,
        // and walks up from there to the desktop window: it must accept the drop too
        if desk() { let _ = sh::register_drop(h as _, h as isize); }
        let (start, pick) = if desk() { (sh::desktop_dirs().into_iter().next().unwrap_or_default(), None) } else { window_target() };
        load(h, start);
        // the list is still 0x0 here, so scrolling to the row now is lost: select it once the window is shown and sized
        if let Some(name) = pick { PostMessageW(h, WM_SELECT, Box::into_raw(Box::new(name)) as usize, 0); }
        if desk() {
            use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos};
            let mut dirs: Vec<PathBuf> = [&FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos].iter().filter_map(|id| sh::known_dir(id)).collect();
            dirs.extend(pins::load(&[]));
            shellwin::register_resident(&dirs);
        } else {
            shellwin::navigated(&cur_dir());
            shellwin::register(h as isize);
        }
        0
}

pub(super) unsafe fn on_ui(h: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match wp {
            1 => { let n = ST.with_borrow(|st| st.tabs.len()); if (lp as usize) < n { tab_select(h, lp as usize); } }
            2 => tab_close_at(h, lp as usize),
            3 => tab_new(),
            4 => nav(h, true),
            5 => nav(h, false),
            6 => { if let Some(p) = up_target(&cur_dir()) { load(h, p) } }
            7 => { ui::nav_refresh(); reload(h) }
            8 => toggle_view(h),
            9 => search_focus(),
            10..=14 => {
                let (list, dir, paths) = selected();
                match wp {
                    10 | 11 if !paths.is_empty() => match real_paths(&paths) { Ok(p) => { let _ = sh::clip_set(h, &p, wp == 10 && !in_zip()); } Err(e) => warn(h, &e) },
                    12 if !this_pc(&dir) => { paste(h, &dir); reload(h); }
                    13 if !this_pc(&dir) && !in_zip() => {
                        let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
                        if i >= 0 { SetFocus(list); put(list, LVM_EDITLABELW, i as usize, 0); }
                    }
                    14 if !paths.is_empty() && !in_zip() => { delete_to_bin(h, &paths, &dir); reload(h); }
                    _ => {}
                }
            }
            20 if ui::nav_path(lp as usize).is_some_and(|p| p.as_os_str() == ui::MAPDRIVE) => map_drive_dialog(h),
            20 => { if let Some(p) = ui::nav_path(lp as usize) { if is_bin(&p) { activate(h, p, true); } else { load(h, p); } } } // a folder in the left pane
            23 => bg_menu(h, None), // the folder menu: a long list leaves no empty spot to right-click (#320)
            21 => { if let Some(p) = ui::crumb_path(lp as usize) { load(h, p); } } // a part of the path in the address pill
            _ => {}
        }
        0
}

/// A rename typed with bad characters was refused: say why (as Explorer does), then reopen the editor on the same row;
/// LVN_BEGINLABELEDIT puts the typed text back and selects it (#683).
pub(super) unsafe fn retry_rename(h: HWND) {
    let Some((i, _, _)) = RETRY.with_borrow(|r| r.clone()) else { return };
    warn(h, t!("Имя файла не может содержать ни один из следующих символов:\n\\ / : * ? \" < > |", "A file name can't contain any of the following characters:\n\\ / : * ? \" < > |", ja: "ファイル名に次の文字を含めることはできません:\n\\ / : * ? \" < > |", pt: "Um nome de arquivo não pode conter nenhum dos seguintes caracteres:\n\\ / : * ? \" < > |", zh: "文件名不能包含以下任何字符:\n\\ / : * ? \" < > |", es: "Un nombre de archivo no puede contener ninguno de los siguientes caracteres:\n\\ / : * ? \" < > |", de: "Ein Dateiname darf keines der folgenden Zeichen enthalten:\n\\ / : * ? \" < > |", fr: "Un nom de fichier ne peut contenir aucun des caractères suivants :\n\\ / : * ? \" < > |", tr: "Dosya adı aşağıdaki karakterlerden hiçbirini içeremez:\n\\ / : * ? \" < > |", tw: "檔案名稱不能包含以下任何字元:\n\\ / : * ? \" < > |"));
    let list = ST.with_borrow(|st| st.list);
    SetFocus(list);
    put(list, LVM_EDITLABELW, i, 0); // LVN_BEGINLABELEDIT consumes RETRY and restores the text
    RETRY.with_borrow_mut(|r| *r = None); // still there: the editor never opened, do not restore it on a later rename
}

pub(super) unsafe fn on_notify(h: HWND, lp: LPARAM) -> LRESULT {
        let nm = &*(lp as *const NMHDR);
        let list = ST.with_borrow(|st| st.list);
        match nm.code {
            NM_CUSTOMDRAW if nm.hwndFrom == list && !desk() => return ui::list_draw(lp), // the rows are painted by hand
            LVN_ITEMCHANGING => {
                // a date heading is a handle, not a file: clicking it must not select or focus it
                let lv = &*(lp as *const NMLISTVIEW);
                if lv.uChanged & LVIF_STATE != 0 && lv.uNewState & LVIS_SELECTED != 0 && lv.uOldState & LVIS_SELECTED == 0 {
                    let hdr = ST.with_borrow(|st| usize::try_from(lv.iItem).ok().and_then(|i| st.rows.get(i)).is_some_and(|r| r.hdr));
                    if hdr { return 1; }
                }
            }
            LVN_ITEMCHANGED | LVN_ODSTATECHANGED => { ui::status_dirty(h); if desk() { desk_alpha::request_render(list); } }
            // typing a letter jumps to the next row that starts with it (#81): a virtual list asks us to search
            LVN_ODFINDITEMW if nm.hwndFrom == list => {
                let f = &*(lp as *const NMLVFINDITEMW);
                if f.lvfi.flags & (LVFI_STRING | LVFI_PARTIAL) == 0 || f.lvfi.psz.is_null() { return -1; }
                let mut n = 0;
                while *f.lvfi.psz.add(n) != 0 { n += 1; }
                let q = String::from_utf16_lossy(std::slice::from_raw_parts(f.lvfi.psz, n)).to_lowercase();
                return ST.with_borrow(|st| {
                    let len = st.rows.len();
                    let start = usize::try_from(f.iStart).unwrap_or(0);
                    let drives = this_pc(&st.dir) && !ui::searching();
                    (0..len).map(|k| (start + k) % len).find(|&i| {
                        let row = &st.rows[i];
                        !row.hdr && (row.name.to_lowercase().starts_with(&q)
                            || (drives && ui::drive_text(&row.name, 0).to_lowercase().starts_with(&q)))
                    }).map_or(-1, |i| i as isize)
                });
            }
            LVN_GETDISPINFOW => {
                let it = &mut (*(lp as *mut NMLVDISPINFOW)).item;
                // a request that arrives while ST is borrowed is skipped; icon extraction runs outside the borrow (#722)
                let need_icon = ST.with(|c| {
                    let Ok(mut st) = c.try_borrow_mut() else { return None };
                    let State { dir, rows, labels, thumbs, .. } = &mut *st;
                    let drives = this_pc(dir) && !ui::searching();
                    let i = usize::try_from(it.iItem).ok()?;
                    let n = rows.len();
                    let r = rows.get_mut(i)?;
                    if it.mask & LVIF_TEXT != 0 && it.cchTextMax > 0 {
                        let s = if drives { ui::drive_text(&r.name, it.iSubItem) }
                            else if r.hdr { if it.iSubItem == 0 { r.name[1..].to_string() } else { String::new() } }
                            else { match it.iSubItem { 0 if *thumbs => {
                                // thumbnail labels are built only for the items the list asks for (visible ones)
                                if labels.len() != n { labels.resize(n, String::new()); }
                                if labels[i].is_empty() { labels[i] = ui::thumb_label(list, &shown_name(&r.name, false)); }
                                labels[i].clone()
                            }, 0 => shown_name(&r.name, desk()), 1 => date_text(r.time), 2 => type_text(&r.name, r.dir), _ if r.dir && r.size == 0 => String::new(), _ => size_text(r.size) } };
                        let u: Vec<u16> = s.encode_utf16().take(it.cchTextMax as usize - 1).collect();
                        ptr::copy_nonoverlapping(u.as_ptr(), it.pszText, u.len());
                        *it.pszText.add(u.len()) = 0;
                    }
                    if r.hdr { if it.mask & LVIF_IMAGE != 0 { it.iImage = I_IMAGENONE; } return None; }
                    // the thumbnail view's own drawing dims a cut file's picture (LVIS_CUT); the details rows are painted by hand (ui.rs)
                    if it.mask & LVIF_STATE != 0 && it.stateMask & LVIS_CUT != 0 && !drives && clipcue::state(&dir.join(&r.name)) == clipcue::CUT { it.state |= LVIS_CUT; }
                    if it.mask & LVIF_IMAGE != 0 && *thumbs && !drives {
                        if r.thumb == -2 {
                            r.thumb = -1;
                            if let Some(tx) = TX.get() { let _ = tx.send((GEN.load(std::sync::atomic::Ordering::Relaxed), i, dir.join(&r.name))); }
                        }
                        it.iImage = if r.thumb >= 0 { r.thumb } else { I_IMAGENONE };
                    } else if it.mask & LVIF_IMAGE != 0 {
                        return Some((r.icon, (r.icon < 0).then(|| (dir.clone(), r.name.clone(), r.dir)), i));
                    }
                    None
                });
                if let Some((cached, fetch, i)) = need_icon {
                    let sys = match fetch {
                        Some((dir, name, is_dir)) => {
                            let idx = icon_of(&dir.join(&name), is_dir);
                            store_row_icon(&dir, i, &name, is_dir, idx);
                            idx
                        }
                        None => cached,
                    };
                    it.iImage = if desk() { desktop_icon(sys) } else { sys };
                }
            }
            LVN_ODFINDITEMW if nm.hwndFrom == list => {
                // typing a name in the list selects the matching row (#130); -1 = no match, the selection stays
                let f = &*(lp as *const NMLVFINDITEMW);
                if f.lvfi.flags & LVFI_STRING == 0 || f.lvfi.psz.is_null() { return -1; }
                let mut n = 0;
                while *f.lvfi.psz.add(n) != 0 { n += 1; }
                let typed = String::from_utf16_lossy(std::slice::from_raw_parts(f.lvfi.psz, n));
                let start = usize::try_from(f.iStart).unwrap_or(0);
                let hit = ST.with(|c| c.try_borrow().ok().and_then(|st| {
                    find_row(st.rows.len(), start, &typed, |i| st.rows.get(i).filter(|r| !r.hdr).map(|r| shown_name(&r.name, desk())))
                }));
                return hit.map_or(-1, |i| i as LRESULT);
            }
            LVN_ITEMACTIVATE => {
                let a = &*(lp as *const NMITEMACTIVATE);
                // single-click mode: Ctrl / Shift clicks (2 | 4) only extend the selection
                if !desk() && a.uKeyFlags & 6 != 0 && single_click() { return 0; }
                let i = a.iItem;
                let hit = ST.with_borrow(|st| usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| !r.hdr).map(|r| (st.dir.join(&r.name), r.dir)));
                if let Some((p, is_dir)) = hit { activate(h, p, is_dir); }
            }
            NM_CLICK | NM_DBLCLK if nm.hwndFrom == list && !desk() => {
                let a = &*(lp as *const NMITEMACTIVATE);
                if a.iItem >= 0 {
                    // a click on a date heading folds or unfolds its group (details view; the icon view's groups do this themselves)
                    if nm.code == NM_CLICK {
                        let b = ST.with_borrow(|st| usize::try_from(a.iItem).ok().and_then(|i| st.rows.get(i)).filter(|r| r.hdr).map(|r| r.grp as usize));
                        if let Some(b) = b { toggle_collapse(h, b); return 1; }
                    }
                } else if (nm.code == NM_CLICK) == single_click() {
                    // a double click on empty space (a single one in single-click mode) goes up one folder, like QTTabBar (#139)
                    PostMessageW(h, WM_NAV, 4, 0);
                }
            }
            NM_RCLICK if nm.hwndFrom == list && !desk() => {
                let a = &*(lp as *const NMITEMACTIVATE);
                let mut at = a.ptAction;
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(list, &mut at);
                list_menu(h, a.iItem as isize, at);
                return 1; // else WM_CONTEXTMENU opens a second menu (#262)
            }
            LVN_COLUMNCLICK => {
                if showing_drives() { return 0; } // volumes stay in drive-letter order
                let c = (*(lp as *const NMLISTVIEW)).iSubItem as usize;
                let asc = if SORT_COL.load(Relaxed) == c { !SORT_ASC.load(Relaxed) } else { true };
                SORT_COL.store(c, Relaxed);
                SORT_ASC.store(asc, Relaxed);
                let n = ST.with_borrow_mut(|st| sort_and_regroup(st, c, asc));
                reset_thumbs();
                if ST.with_borrow(|st| st.thumbs) { ui::thumb_spacing(list); } // rows moved: fit their labels again
                put(list, LVM_REDRAWITEMS, 0, n as isize - 1);
            }
            LVN_BEGINDRAG => {
                let (_, _, paths) = selected();
                let paths = match real_paths(&paths) { Ok(p) => p, Err(e) => { warn(h, &e); return 0; } }; // out of a zip: real files first
                drag_log(&format!("BEGINDRAG desk={} selected={}", desk(), paths.len()));
                if desk() && paths.is_empty() { // only the Recycle Bin: no file for OLE (#261)
                    let p = (*(lp as *const NMLISTVIEW)).ptAction;
                    desk::drag_start((p.x, p.y));
                    desk::drag_icon(h, list);
                }
                if !paths.is_empty() {
                    if desk() { let p = (*(lp as *const NMLISTVIEW)).ptAction; desk::drag_start((p.x, p.y)); }
                    let drag_bmp = if desk() {
                        let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
                        let sys = usize::try_from(i).map_or(-1, row_icon);
                        let px = ui::sc(desk_metrics::desktop_metrics(desktop_scale()).0).max(1);
                        (sys >= 0).then(|| desk_icons::make_drag_hbitmap(sys, px, paths.len()))
                    } else { None };
                    let r = sh::drag(h, list as _, &paths, drag_bmp);
                    drag_log(&format!("drag finished: {r:?}"));
                    // dropped on the desktop itself: the icons were moved (or went into a folder icon), no reload needed
                    let handled = desk() && desk::drag_end(h, list);
                    drag_log(&format!("moved on the desktop: {handled}"));
                    if !handled { reload(h); }
                }
            }
            LVN_KEYDOWN => {
                let vk = (*(lp as *const NMLVKEYDOWN)).wVKey as u32;
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let shift = GetKeyState(0x10) < 0; // VK_SHIFT
                let alt = GetKeyState(VK_MENU as i32) < 0;
                if desk() && matches!(vk, 0x08 | 0x46 | 0x4D | 0x54 | 0x57 | 0x09 | 0x4C | 0x72 | 0x73) { return 0; } // browsing keys make no sense on the desktop
                let (list, dir, paths) = selected();
                // Enter / Space / Left / Right on a date heading folds or unfolds its group
                let focus_hdr = ST.with_borrow(|st| {
                    let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize);
                    usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| r.hdr).map(|r| r.grp as usize)
                });
                if let Some(b) = focus_hdr {
                    if matches!(vk, 0x0D | 0x20 | 0x25 | 0x27) { toggle_collapse(h, b); return 0; }
                }
                match vk {
                    0x08 => if let Some(p) = up_target(&dir) { load(h, p) },
                    0x1B if jobs::busy() => { jobs::cancel(); return 0; } // Esc stops packing / unpacking
                    0x2E if !paths.is_empty() && !in_zip() => {
                        if shift {
                            if matches!(sh::fileop(h, sh::Op::Erase, &paths, &dir), sh::Outcome::Done) { record_unsupported(); } // permanent, not undoable
                        } else { delete_to_bin(h, &paths, &dir); }
                    }
                    0x44 if ctrl && !shift && !alt && !paths.is_empty() && !in_zip() => { delete_to_bin(h, &paths, &dir); } // Ctrl+D: delete to the Recycle Bin, as in Explorer
                    // Space: a quick look. Pictures open in photoview, videos / text / anything else in its default app
                    0x20 if !desk() => if let Some(p) = paths.first().filter(|p| p.is_file()) { activate(h, p.clone(), false); },
                    0x71 if !this_pc(&dir) && !in_zip() => {
                        let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
                        if i >= 0 { put(list, LVM_EDITLABELW, i as usize, 0); }
                        return 0; // a reload would close the box
                    }
                    0x46 | 0x72 if vk == 0x72 || ctrl => { search_focus(); return 0; } // Ctrl+F / F3: address bar in search mode
                    0x73 | 0x4C if vk == 0x73 || ctrl => { address_focus(); return 0; } // F4 / Ctrl+L: address bar
                    0x5D if !desk() => keyboard_menu(h, list), // the context-menu key (#670)
                    0x43 if ctrl && shift && !alt && !paths.is_empty() => {
                        // Ctrl+Shift+C: Copy as path, matching Windows Explorer's quoted CRLF format (#610, #615)
                        let _ = sh::clip_text(h, &path_text(&paths));
                        return 0;
                    }
                    0x43 | 0x58 if ctrl && !paths.is_empty() => { // from a zip: real files in the temp folder, and only a copy (nothing can be cut out of an archive)
                        match real_paths(&paths) { Ok(p) => { let _ = sh::clip_set(h, &p, vk == 0x58 && !in_zip()); } Err(e) => warn(h, &e) }
                        return 0;
                    }
                    0x2D if ctrl && !paths.is_empty() => { // Ctrl+Insert: copy (#670)
                        match real_paths(&paths) { Ok(p) => { let _ = sh::clip_set(h, &p, false); } Err(e) => warn(h, &e) }
                        return 0;
                    }
                    0x41 if ctrl => { // Ctrl+A: select all (state mask LVIS_SELECTED, item -1 = every row)
                        let mut it: LVITEMW = std::mem::zeroed();
                        it.stateMask = LVIS_SELECTED;
                        it.state = LVIS_SELECTED;
                        put(list, LVM_SETITEMSTATE, usize::MAX, &it as *const _ as isize);
                        return 0;
                    }
                    0x56 if ctrl && !this_pc(&dir) => paste(h, &dir),
                    0x2D if shift && !ctrl && !this_pc(&dir) => paste(h, &dir), // Shift+Insert: paste (#670)
                    // Ctrl+N: another tab, like the + button; Ctrl+Shift+N (and Ctrl+N on the desktop, which has no tabs): a new
                    // folder with its name box open, as in Explorer
                    0x4E if ctrl && !shift && !desk() && !this_pc(&dir) => tab_new(),
                    0x4E if ctrl && !this_pc(&dir) => {
                        let made = new_entry(&dir, t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹", es: "Nueva carpeta", de: "Neuer Ordner", fr: "Nouveau dossier", tr: "Yeni klasör", tw: "新增資料夾"), true);
                        reload(h);
                        rename_new(made);
                        return 0;
                    }
                    0x48 if ctrl => { SHOW_HIDDEN.fetch_xor(true, Relaxed); } // Ctrl+H: hidden files
                    0x74 => if showing_drives() { ui::nav_refresh(); }, // F5: reload below
                    0x4D if ctrl => { toggle_view(h); return 0; } // Ctrl+M: details <-> thumbnails
                    // Ctrl+Shift+1..4 / 6: Explorer's extra large, large, medium, small icons / details; on the desktop 2, 3, 4 =
                    // large, medium, small icons
                    0x31..=0x34 | 0x36 if ctrl && shift && !desk() => {
                        if vk == 0x36 { set_thumbs(h, false); } else { set_thumb_size(h, [256, 96, 48, 48][vk as usize - 0x31]); }
                        return 0;
                    }
                    0x32..=0x34 if ctrl && shift => set_desktop_scale([125, 100, 75][vk as usize - 0x32]), // reload below: icons follow the grid
                    0x54 if ctrl => tab_new(),
                    0x09 if ctrl => {
                        let next = ST.with_borrow(|st| (st.active + 1) % st.tabs.len());
                        tab_select(h, next);
                        return 0;
                    }
                    _ => return 0,
                }
                reload(h);
            }
            LVN_BEGINLABELEDITW => {
                if showing_drives() { return 1; }
                let idx = usize::try_from((*(lp as *const NMLVDISPINFOW)).item.iItem).ok();
                let row = idx.and_then(|i| ST.with_borrow(|st| st.rows.get(i).map(|r| (r.hdr, r.dir, r.name.clone()))));
                if row.as_ref().is_some_and(|(hdr, _, name)| *hdr || name == BIN) { return 1; } // a heading or the Recycle Bin cannot be renamed
                let orig = row.as_ref().map(|r| r.2.clone());
                let e = SendMessageW(list, LVM_GETEDITCONTROL, 0, 0) as HWND;
                if e != 0 as HWND {
                    LABEL_OLD.store(SetWindowLongPtrW(e, GWLP_WNDPROC, label_proc as *const () as isize), std::sync::atomic::Ordering::Relaxed);
                    if let (Some(i), Some((_, is_dir, name))) = (idx, row) {
                        if desk() { ui::select_rename_stem(e, is_dir, &name); } // only the stem: no details-view alignment on the desktop (#682)
                        else { ui::begin_rename(list, e, i, is_dir, &name); }
                    }
                    if let Some((at, for_name, typed)) = RETRY.with_borrow_mut(|r| r.take()) {
                        if idx == Some(at) && orig.as_deref() == Some(for_name.as_str()) {
                            // a refused rename reopening (#683): the typed text back in, selected to fix; posted so it lands after begin_rename's own label and selection
                            let full = Box::into_raw(Box::new((w(&typed), usize::MAX))); // usize::MAX: select it all
                            PostMessageW(e, WM_LABEL_FULL, 0, full as isize);
                        }
                    }
                }
                if desk() { desk_alpha::request_render(list); }
            }
            LVN_ENDLABELEDITW => {
                if !desk() { ui::end_rename(list); }
                let it = &(*(lp as *const NMLVDISPINFOW)).item;
                if !it.pszText.is_null() {
                    let new = wstr(it.pszText);
                    if !new.is_empty() && ui::has_invalid_name_chars(&new) {
                        // refused (#683): returning FALSE ends this editor, so retry_rename reopens it on the typed text with an explanation; separators alone would also move the item
                        if let Ok(i) = usize::try_from(it.iItem) {
                            let orig = ST.with_borrow(|st| st.rows.get(i).map(|r| r.name.clone()));
                            if let Some(orig) = orig {
                                RETRY.with_borrow_mut(|r| *r = Some((i, orig, new)));
                                PostMessageW(h, WM_RETRY, 0, 0);
                            }
                        }
                    } else if !new.is_empty() {
                        let from = ST.with_borrow(|st| usize::try_from(it.iItem).ok().and_then(|i| st.rows.get(i)).map(|r| st.dir.join(&r.name)));
                        if let Some(from) = from {
                            if matches!(sh::rename(h as _, &from, &new), sh::Outcome::Done) { record_rename(&from, &new); } // shell reports failures itself; cancelled does nothing
                        }
                        PostMessageW(h, WM_APP, 0, 0); // reload after the edit control is gone
                    }
                }
                if desk() { desk_alpha::request_render(list); }
            }
            _ => {}
        }
        0
}

/// The menu for row `i` (-1: none) of a folder window, opened at `at` (screen): a drive's own menu, the item menu of the
/// selection, or the background menu. A right click and the keyboard (#670) both open it.
unsafe fn list_menu(h: HWND, i: isize, at: POINT) {
    if showing_drives() {
        if let Some(drive) = drive_at(i) {
            let menu = CreatePopupMenu();
            menu::item(menu, 1, "\u{E838}", t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기"), false);
            menu::item(menu, 2, "\u{E946}", t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性", es: "Propiedades", de: "Eigenschaften", fr: "Propriétés", tr: "Özellikler", tw: "內容"), false);
            match menu::track(h, menu) { 1 => load(h, drive), 2 => properties(&drive), _ => {} }
        } else { bg_menu(h, Some(at)); }
        return;
    }
    let (_, dir, paths) = selected();
    if !paths.is_empty() { item_menu(h, &dir, &paths, Some(at)); }
    else { bg_menu(h, Some(at)); }
}

/// The context-menu key and Shift+F10 in a folder window: the menu under the focused selected row, or the background menu
/// at the list's corner when nothing is selected. The desktop has its own desk::context_menu (#670).
pub(super) unsafe fn keyboard_menu(h: HWND, list: HWND) {
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    let i = put(list, LVM_GETNEXTITEM, usize::MAX, (LVNI_FOCUSED | LVNI_SELECTED) as isize);
    let mut r = RECT { left: LVIR_LABEL as i32, ..std::mem::zeroed() };
    let mut at = if i >= 0 && put(list, LVM_GETITEMRECT, i as usize, &mut r as *mut _ as isize) != 0 { POINT { x: r.left, y: r.bottom } } else { POINT { x: ui::sc(8), y: ui::sc(8) } };
    ClientToScreen(list, &mut at);
    list_menu(h, i, at);
}
