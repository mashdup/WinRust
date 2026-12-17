//! rust-explorer: going to folders, the address bar, tabs and drive names.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// Back / forward along the visited-folder trail.
pub(super) fn nav(h: HWND, back: bool) {
    let to = ST.with_borrow_mut(|st| if back { st.hist.back() } else { st.hist.forward() });
    if let Some(p) = to {
        NAV.store(true, Relaxed);
        load(h, p);
        NAV.store(false, Relaxed);
    }
}

pub(super) fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

pub(super) fn put(h: HWND, msg: u32, wp: usize, lp: isize) -> isize { unsafe { SendMessageW(h, msg, wp, lp) } }

pub(super) fn wstr(p: *const u16) -> String {
    let mut n = 0;
    while unsafe { *p.add(n) } != 0 { n += 1; }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

pub fn cur_dir() -> PathBuf { ST.with_borrow(|st| st.dir.clone()) }

/// System image-list index. Extension-based (no disk access) except for files that carry their own icon.
pub(super) fn icon_of(p: &PathBuf, dir: bool) -> i32 {
    if is_bin(p) {
        use windows_sys::Win32::UI::Shell::{SHGSI_SYSICONINDEX, SHSTOCKICONINFO, SIID_RECYCLER, SIID_RECYCLERFULL, SHGetStockIconInfo};
        let mut si: SHSTOCKICONINFO = unsafe { std::mem::zeroed() };
        si.cbSize = size_of::<SHSTOCKICONINFO>() as u32;
        // the stock empty / full bin by what follow_bin last saw; not known yet: empty
        let id = if BIN_FULL.load(Relaxed) == 2 { SIID_RECYCLERFULL } else { SIID_RECYCLER };
        unsafe { SHGetStockIconInfo(id, SHGSI_SYSICONINDEX, &mut si) };
        return si.iSysImageIndex;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // a folder customized by desktop.ini is marked read-only or system: only those need the disk (#629)
    let custom = dir && {
        let a = unsafe { windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(w(&p.to_string_lossy()).as_ptr()) };
        a != u32::MAX && a & 0x5 != 0 // READONLY | SYSTEM
    };
    let own = custom || (!dir && matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "scr"));
    let mut fi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let attr = if dir { 0x10 } else { 0x80 }; // DIRECTORY / NORMAL
    let flags = SHGFI_SYSICONINDEX | SHGFI_SMALLICON | if own { 0 } else { SHGFI_USEFILEATTRIBUTES };
    unsafe { SHGetFileInfoW(w(&p.to_string_lossy()).as_ptr(), attr, &mut fi, size_of::<SHFILEINFOW>() as u32, flags) };
    fi.iIcon
}

fn apply_row_icon(st: &mut State, dir: &std::path::Path, i: usize, name: &str, is_dir: bool, icon: i32) {
    if st.dir != dir { return; }
    if let Some(r) = st.rows.get_mut(i).filter(|r| r.name == name && r.dir == is_dir && r.icon < 0) {
        r.icon = icon;
    }
}

/// Writes a resolved icon index back to row `i` only if the folder and row identity still match (#722).
pub(super) fn store_row_icon(dir: &std::path::Path, i: usize, name: &str, is_dir: bool, icon: i32) {
    ST.with(|c| if let Ok(mut st) = c.try_borrow_mut() {
        apply_row_icon(&mut st, dir, i, name, is_dir, icon);
    });
}

fn row_icon_with(cell: &RefCell<State>, i: usize, resolve: impl FnOnce(&PathBuf, bool) -> i32) -> i32 {
    let snap = cell.try_borrow().ok().and_then(|st| {
        let r = st.rows.get(i)?;
        if r.hdr { return Some(Err(I_IMAGENONE)); }
        if r.icon >= 0 { return Some(Err(r.icon)); }
        Some(Ok((st.dir.clone(), r.name.clone(), r.dir)))
    });
    let (dir, name, is_dir) = match snap {
        Some(Ok(v)) => v,
        Some(Err(idx)) => return idx,
        None => return -1,
    };
    let idx = resolve(&dir.join(&name), is_dir);
    if let Ok(mut st) = cell.try_borrow_mut() {
        apply_row_icon(&mut st, &dir, i, &name, is_dir, idx);
    }
    idx
}

/// Returns the cached system icon index for row `i`, resolving it outside `ST`'s borrow so Shell COM re-entrancy cannot panic (#722).
pub(super) fn row_icon(i: usize) -> i32 {
    ST.with(|c| row_icon_with(c, i, icon_of))
}

/// The tabs are painted by the chrome window from State.tabs: "setting a tab's text" is just a repaint.
pub(super) fn tab_text(tab: HWND, _i: usize, _text: &str, _insert: bool) {
    if !tab.is_null() { unsafe { InvalidateRect(tab, ptr::null(), 0) }; }
}

/// The text of a desktop row. Rows from the public desktop carry absolute paths: only the file name is shown, and shortcuts
/// lose their ".lnk" / ".url" like in Explorer. Other windows show the row as it is.
pub(super) fn shown_name(name: &str, desktop: bool) -> String {
    if !desktop { return name.to_string(); }
    if name == BIN { return t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站", es: "Papelera de reciclaje", de: "Papierkorb", fr: "Corbeille", tr: "Geri Dönüşüm Kutusu", tw: "資源回收筒", ko: "휴지통").to_string(); }
    let file = std::path::Path::new(name).file_name().map_or_else(|| name.to_string(), |n| n.to_string_lossy().into_owned());
    let lower = file.to_lowercase();
    if lower.ends_with(".lnk") || lower.ends_with(".url") { file[..file.len() - 4].to_string() } else { file }
}

/// Type-ahead of the virtual list (LVN_ODFINDITEM): the first row at or after `start` whose name begins with `typed`, wrapping
/// round to the top. Case is ignored; `name_at(i)` is None for the date-group heading rows, which are never a match. A list
/// with LVS_OWNERDATA asks us because it has no items of its own to search: unanswered, it always lands on the first row.
pub(super) fn find_row(len: usize, start: usize, typed: &str, name_at: impl Fn(usize) -> Option<String>) -> Option<usize> {
    let typed = typed.to_lowercase();
    if typed.is_empty() || len == 0 { return None; }
    (0..len).map(|k| (start.min(len) + k) % len).find(|&i| name_at(i).is_some_and(|n| n.to_lowercase().starts_with(&typed)))
}

pub(super) fn this_pc(path: &Path) -> bool { path.as_os_str() == THIS_PC }

pub(super) fn pc_label() -> &'static str { t!("Этот компьютер", "This PC", ja: "PC", pt: "Este Computador", zh: "此电脑", es: "Este equipo", de: "Dieser PC", fr: "Ce PC", tr: "Bu Bilgisayar", tw: "本機", ko: "내 PC") }

pub(super) fn address_text(path: &Path) -> String {
    if this_pc(path) { pc_label().into() } else { path.to_string_lossy().into_owned() }
}

pub(super) fn window_target() -> (PathBuf, Option<String>) {
    if namespace_target().as_deref().is_some_and(is_this_pc_address) { (THIS_PC.into(), None) } else { start_target() }
}

pub(super) fn up_target(path: &Path) -> Option<PathBuf> {
    path.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf)
        .or_else(|| path.has_root().then(|| THIS_PC.into()))
}

pub(super) fn showing_drives() -> bool { !ui::searching() && this_pc(&cur_dir()) }

pub(super) fn drive_at(i: isize) -> Option<PathBuf> {
    ST.with_borrow(|st| usize::try_from(i).ok().and_then(|i| st.rows.get(i)).map(|r| PathBuf::from(&r.name)))
}

pub(super) fn label(dir: &PathBuf) -> String {
    if this_pc(dir) { return pc_label().into(); }
    dir.file_name().map_or_else(|| dir.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

pub(super) fn col(list: HWND, i: i32, text: &str, width: i32, right: bool) {
    let mut t = w(text);
    let mut c: LVCOLUMNW = unsafe { std::mem::zeroed() };
    c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT; c.pszText = t.as_mut_ptr(); c.cx = width;
    c.fmt = if right { LVCFMT_RIGHT } else { LVCFMT_LEFT };
    put(list, LVM_INSERTCOLUMNW, i as usize, &c as *const _ as isize);
}

/// Opens a new tab on the current folder.
pub(super) fn tab_new() {
    let tab = ST.with_borrow_mut(|st| { st.tabs.push(st.dir.clone()); st.active = st.tabs.len() - 1; st.tab });
    tab_text(tab, 0, "", true);
}

/// Opens `dir` in a new tab, staying on the current one (middle click on a folder row).
pub(super) fn tab_open(dir: PathBuf) {
    let tab = ST.with_borrow_mut(|st| { st.tabs.push(dir); st.tab });
    tab_text(tab, 0, "", true); // insert: the bar repaints with the new tab, the listing stays
}

pub(super) fn tab_select(h: HWND, i: usize) {
    let dir = ST.with_borrow_mut(|st| { st.active = i; st.tabs[i].clone() });
    load(h, dir);
}

pub(super) fn tab_close(h: HWND) {
    let (count, active) = ST.with_borrow(|st| (st.tabs.len(), st.active));
    if count == 1 {
        unsafe { SendMessageW(h, WM_CLOSE, 0, 0) };
    } else {
        tab_close_at(h, active);
    }
}

/// Closes tab `i` (the last one stays). The listing changes only when the active tab was the one closed.
pub(super) fn tab_close_at(h: HWND, i: usize) {
    let (tab, was_active) = ST.with_borrow_mut(|st| {
        if st.tabs.len() < 2 || i >= st.tabs.len() { return (st.tab, None); }
        st.tabs.remove(i);
        let before = st.active;
        st.active = if i < before { before - 1 } else { before.min(st.tabs.len() - 1) };
        (st.tab, Some(i == before))
    });
    match was_active {
        Some(true) => { let a = ST.with_borrow(|st| st.active); tab_select(h, a); }
        Some(false) => tab_text(tab, 0, "", false),
        None => {}
    }
}

pub(super) fn toggle_view(h: HWND) {
    if this_pc(&cur_dir()) && !ui::searching() { return; }
    let on = ST.with_borrow_mut(|st| { st.thumbs = !st.thumbs; st.thumbs });
    THUMBS.store(on, Relaxed);
    reload(h); // picks the view's list (details, plain icons or the date-grouped icon list) and lays it out
}

/// Thumbnails (true) or details, whichever is not showing yet.
pub(super) fn set_thumbs(h: HWND, on: bool) { if ST.with_borrow(|st| st.thumbs) != on { toggle_view(h); } }

/// The thumbnail view at `size` logical pixels (one of THUMB_SIZES), remembered for the next windows.
pub(super) fn set_thumb_size(h: HWND, size: i32) {
    let f = thumb_size_file();
    if let Some(d) = f.parent() { let _ = fs::create_dir_all(d); }
    let _ = fs::write(&f, size.to_string());
    let (px, on, himl, ghiml) = ST.with_borrow(|st| (ui::sc(size), st.thumbs, st.himl, st.ghiml));
    if px != thumb() {
        THUMB_PX.store(px, Relaxed);
        unsafe {
            // resizing empties both lists: the details view's and the date-grouped one's (taller, see pad_group)
            ImageList_SetIconSize(himl as _, px, px);
            if ghiml != 0 { ImageList_SetIconSize(ghiml as _, px, px + ui::sc(GROUP_HEAD_PAD)); }
        }
        if on { reload(h); } // the pictures again, at the new size, spaced anew
    }
    if !on { toggle_view(h); }
}

/// Wheel `delta` on top of the `rest` of earlier ones -> (whole notches of 120, new rest). Fine wheels and touchpads send
/// parts of a notch; turning the other way starts again from zero.
pub(super) fn wheel_steps(rest: i32, delta: i32) -> (i32, i32) {
    let sum = if rest.signum() == delta.signum() { rest + delta } else { delta };
    (sum / 120, sum % 120)
}

/// Ctrl+wheel over the icons, as in Explorer: away from you is bigger. The desktop steps through its sizes; a folder goes
/// from details to the smallest thumbnails and then through their sizes, and back.
pub(super) fn zoom(h: HWND, delta: i32) {
    static REST: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    let (steps, rest) = wheel_steps(REST.load(Relaxed), delta);
    REST.store(rest, Relaxed);
    if steps == 0 { return; }
    if !desk() {
        if this_pc(&cur_dir()) && !ui::searching() { return; } // This PC has no thumbnail view, as with Ctrl+M
        let on = ST.with_borrow(|st| st.thumbs);
        let last = THUMB_SIZES.len() as i32 - 1;
        // -1 = details; otherwise the nearest size step to what is shown now
        let level = if on { THUMB_SIZES.iter().position(|&s| ui::sc(s) >= thumb()).map_or(last, |i| i as i32) } else { -1 };
        let next = (level + steps).clamp(-1, last);
        if next == level { return; }
        if next < 0 { return set_thumbs(h, false); }
        return set_thumb_size(h, THUMB_SIZES[next as usize]);
    }
    let size = (0..steps.unsigned_abs()).fold(desktop_scale(), |s, _| desktop_size_step(s, steps > 0));
    if size != desktop_scale() { set_desktop_scale(size); reload(h); }
}

#[cfg(test)]
mod icon_reentrancy_tests {
    use super::*;

    fn sample_state(dir: &str, names: &[&str]) -> RefCell<State> {
        RefCell::new(State {
            list: ptr::null_mut(), main_list: ptr::null_mut(), glist: ptr::null_mut(), grouped_icons: false, collapsed: 0, hidden: Default::default(), ghiml: 0, tab: ptr::null_mut(), edit: ptr::null_mut(),
            dir: PathBuf::from(dir), labels: vec![],
            rows: names.iter().map(|&n| Row { name: n.into(), dir: false, size: 0, time: 0, icon: -1, thumb: -2, hdr: false, grp: -1 }).collect(),
            thumbs: false, himl: 0, tabs: vec![], active: 0, hist: Hist::default(),
        })
    }

    #[test]
    fn row_icon_drops_borrow_before_resolving() {
        let cell = sample_state(r"C:\Desktop", &["app.lnk"]);
        let idx = row_icon_with(&cell, 0, |_, _| {
            // Simulates a Shell COM message pump re-entering the window proc and borrowing ST mutably.
            assert_eq!(cell.borrow_mut().rows.len(), 1);
            42
        });
        assert_eq!(idx, 42);
        assert_eq!(cell.borrow().rows[0].icon, 42);
        // Subsequent lookup hits cache without invoking resolve again.
        assert_eq!(row_icon_with(&cell, 0, |_, _| panic!("must use cached icon")), 42);
    }

    #[test]
    fn row_icon_ignores_stale_write_after_reentrant_reload() {
        let cell = sample_state(r"C:\Desktop", &["old.lnk"]);
        let idx = row_icon_with(&cell, 0, |_, _| {
            cell.borrow_mut().rows[0].name = "new.lnk".into();
            7
        });
        assert_eq!(idx, 7);
        assert_eq!(cell.borrow().rows[0].icon, -1, "renamed/replaced row must not get stale icon");

        let moved = sample_state(r"C:\Desktop", &["app.lnk"]);
        row_icon_with(&moved, 0, |_, _| {
            moved.borrow_mut().dir = PathBuf::from(r"C:\Other");
            9
        });
        assert_eq!(moved.borrow().rows[0].icon, -1, "different folder must not get stale icon");
    }
}
