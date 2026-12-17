//! rust-explorer: reading a folder into rows, sorting and grouping them.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

#[derive(Clone, Copy)]
pub(super) struct BucketCtx { pub(super) today: i64, pub(super) off: i64, pub(super) week_start: i64, pub(super) last_week_start: i64, pub(super) month_start: i64, pub(super) prev_month_start: i64, pub(super) year_start: i64 }

thread_local! {
    // (today's local day number, local - UTC in ticks, and the local day numbers the headings start at)
    pub(super) static BCTX: std::cell::Cell<BucketCtx> = const { std::cell::Cell::new(BucketCtx { today: 0, off: 0, week_start: 0, last_week_start: 0, month_start: 0, prev_month_start: 0, year_start: 0 }) };
}

/// Explorer's own name order, `StrCmpLogicalW`: numbers count by value, so "2" comes before "10" and "1-9" before "1-10".
pub(super) fn name_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (x, y) = (wide(a), wide(b));
    (unsafe { windows_sys::Win32::UI::Shell::StrCmpLogicalW(x.as_ptr(), y.as_ptr()) }).cmp(&0)
}

/// Folders first (unless "Folders first" is off in the folder's menu, #162); inside each group by the column (0 name, 1 size, 2 modified), ties by name.
/// With `grouped` the rows are then ordered by date bucket, so each date heading is followed by its files.
pub(super) fn sort_rows(rows: &mut [Row], col: usize, asc: bool, grouped: bool) {
    fn key(r: &Row) -> &str { r.name.rsplit('\\').next().unwrap_or("") }
    let mixed = !desk() && mixed_marker().exists();
    rows.sort_by(|a, b| {
        let o = match col { 1 => a.time.cmp(&b.time), 2 => type_text(&a.name, a.dir).cmp(&type_text(&b.name, b.dir)), 3 => a.size.cmp(&b.size), _ => name_cmp(key(a), key(b)) };
        let dirs = if mixed { std::cmp::Ordering::Equal } else { (!a.dir).cmp(&!b.dir) };
        dirs.then(if asc { o } else { o.reverse() }).then_with(|| name_cmp(key(a), key(b)))
    });
    // grouped by date: the groups are contiguous (the stable sort keeps the order above inside each one)
    if grouped {
        bucket_refresh();
        rows.sort_by(|a, b| bucket(a.time).cmp(&bucket(b.time)));
    }
    for r in rows { r.grp = if grouped { bucket(r.time) as i8 } else { -1 }; }
}

/// The date headings of "Group by date", in bucket order: shown above the rows of each group.
pub(super) fn bucket_name(i: usize) -> &'static str {
    [
        t!("Сегодня", "Today", ja: "今日", pt: "Hoje", zh: "今天", es: "Hoy", de: "Heute", fr: "Aujourd’hui", tr: "Bugün", tw: "今天"),
        t!("Вчера", "Yesterday", ja: "昨日", pt: "Ontem", zh: "昨天", es: "Ayer", de: "Gestern", fr: "Hier", tr: "Dün", tw: "昨天"),
        t!("Ранее на этой неделе", "Earlier this week", ja: "今週", pt: "No início desta semana", zh: "本周早些时候", es: "Anteriormente esta semana", de: "Früher in dieser Woche", fr: "Plus tôt cette semaine", tr: "Bu hafta", tw: "本週較早"),
        t!("На прошлой неделе", "Last week", ja: "先週", pt: "Semana passada", zh: "上周", es: "La semana pasada", de: "Letzte Woche", fr: "La semaine dernière", tr: "Geçen hafta", tw: "上週"),
        t!("Ранее в этом месяце", "Earlier this month", ja: "今月", pt: "No início deste mês", zh: "本月早些时候", es: "Anteriormente este mes", de: "Früher in diesem Monat", fr: "Plus tôt ce mois-ci", tr: "Bu ay", tw: "本月較早"),
        t!("В прошлом месяце", "Last month", ja: "先月", pt: "Mês passado", zh: "上个月", es: "El mes pasado", de: "Letzter Monat", fr: "Le mois dernier", tr: "Geçen ay", tw: "上個月"),
        t!("Ранее в этом году", "Earlier this year", ja: "今年", pt: "No início deste ano", zh: "今年早些时候", es: "Anteriormente este año", de: "Früher in diesem Jahr", fr: "Plus tôt cette année", tr: "Bu yıl", tw: "今年較早"),
        t!("Давно", "A long time ago", ja: "ずっと前", pt: "Há muito tempo", zh: "很久以前", es: "Hace mucho tiempo", de: "Vor langer Zeit", fr: "Il y a longtemps", tr: "Uzun zaman önce", tw: "很久以前"),
    ][i]
}

/// The file is there = the option is on.
pub(super) fn flip_marker(k: &Path) {
    if k.exists() { let _ = fs::remove_file(k); } else { if let Some(d) = k.parent() { let _ = fs::create_dir_all(d); } let _ = fs::write(k, "1"); }
}

/// One window, every folder a tab of it (#313).
pub(super) fn single_marker() -> PathBuf { mixed_marker().with_file_name("single-window") }

pub(super) fn mixed_marker() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("rust-explorer").join("folders-mixed") }

pub(super) fn group_marker() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\group-by-date") }

/// The user turned date grouping off in Downloads (the menu switch there): without this Downloads is grouped like Explorer's.
pub(super) fn group_off_marker() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\group-by-date-off") }

pub(super) fn downloads_dir() -> Option<PathBuf> {
    thread_local!(static DIR: std::cell::OnceCell<Option<PathBuf>> = const { std::cell::OnceCell::new() });
    DIR.with(|d| d.get_or_init(|| sh::known_dir(&windows::Win32::UI::Shell::FOLDERID_Downloads)).clone())
}

fn same_path(a: &str, b: &str) -> bool { a.trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.trim_end_matches(['\\', '/'])) }

/// Whether the rows of `dir` are shown under date headings: Windows groups the Downloads folder by date out of the box,
/// and the folder menu can switch grouping on everywhere (or off in Downloads).
pub(super) fn group_on(dir: &Path) -> bool {
    if cfg!(test) || desk() || this_pc(dir) || ui::searching() { return false; }
    if sh::is_portable(&dir.to_path_buf()) { return false; }
    if is_downloads(dir) { !group_off_marker().exists() } else { group_marker().exists() }
}

fn is_downloads(dir: &Path) -> bool {
    downloads_dir().is_some_and(|d| same_path(&dir.to_string_lossy(), &d.to_string_lossy()))
}

/// The "Group by date" switch of the folder menu. Downloads (on by default) and all other folders are switched apart.
pub(super) fn set_group(dir: &Path, on: bool) {
    // the marker that has to exist: Downloads records "off", the rest records "on"
    let (marker, want) = if is_downloads(dir) { (group_off_marker(), !on) } else { (group_marker(), on) };
    if want {
        if let Some(d) = marker.parent() { let _ = fs::create_dir_all(d); }
        let _ = fs::write(marker, "1");
    } else {
        let _ = fs::remove_file(marker);
    }
}

/// Takes "now" and the time zone offset once, so bucket() is plain arithmetic while a folder is sorted and painted.
pub(super) fn bucket_refresh() {
    use windows_sys::Win32::{Foundation::{FILETIME, SYSTEMTIME}, Storage::FileSystem::FileTimeToLocalFileTime, System::Time::FileTimeToSystemTime};
    let now = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() / 100) as i64) + 116_444_736_000_000_000;
    let (utc, mut local) = (FILETIME { dwLowDateTime: now as u32, dwHighDateTime: (now >> 32) as u32 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 });
    let local_ticks = if unsafe { FileTimeToLocalFileTime(&utc, &mut local) } != 0 { (local.dwHighDateTime as i64) << 32 | local.dwLowDateTime as i64 } else { now };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { FileTimeToSystemTime(&local, &mut st) };
    if st.wYear == 0 { unsafe { FileTimeToSystemTime(&utc, &mut st) }; }
    let (y, m, d) = (st.wYear as i64, st.wMonth as i64, st.wDay as i64);
    let today = local_ticks / DAY;
    // day 0 (1601-01-01) was a Monday; the locale decides which day starts the week
    let weekday = today.rem_euclid(7);
    let week_start = today - (weekday - first_day_of_week()).rem_euclid(7);
    let month_start = today - (d - 1).max(0);
    let (py, pm) = if m <= 1 { (y - 1, 12) } else { (y, m - 1) };
    BCTX.set(BucketCtx {
        today,
        off: local_ticks - now,
        week_start,
        last_week_start: week_start - 7,
        month_start,
        prev_month_start: ymd_day(py, pm, 1),
        year_start: ymd_day(y, 1, 1),
    });
}

/// Days from 1970-01-01 to y-m-d (Howard Hinnant's days_from_civil).
fn civil_days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The same in FILETIME day numbers (since 1601-01-01).
fn ymd_day(y: i64, m: i64, d: i64) -> i64 { civil_days(y, m, d) + 134_774 }

/// First day of the week in the user's locale: 0 = Monday ... 6 = Sunday.
fn first_day_of_week() -> i64 {
    let mut buf = [0u16; 16];
    let n = unsafe { windows_sys::Win32::Globalization::GetLocaleInfoW(0x0400, 0x0000_100C, buf.as_mut_ptr(), buf.len() as i32) };
    if n > 0 { (buf[0] as i64 - '0' as i64).clamp(0, 6) } else { 0 }
}

/// Which heading a local day number falls under: Today, Yesterday, Earlier this week, Last week, Earlier this month,
/// Last month, Earlier this year, A long time ago.
pub(super) fn bucket_of_day(day: i64, c: &BucketCtx) -> i32 {
    if day >= c.today { 0 }
    else if day >= c.today - 1 { 1 }
    else if day >= c.week_start { 2 }
    else if day >= c.last_week_start { 3 }
    else if day >= c.month_start { 4 }
    else if day >= c.prev_month_start { 5 }
    else if day >= c.year_start { 6 }
    else { 7 }
}

/// Index into BUCKETS of a FILETIME (UTC ticks).
pub(super) fn bucket(time: u64) -> i32 {
    let c = BCTX.get();
    bucket_of_day((time as i64 + c.off) / DAY, &c)
}

/// Puts the date heading rows before the first row of each group and moves the rows of folded groups into `hidden`.
/// The rows must already be sorted by bucket (`sort_rows(.., grouped = true)`).
pub(super) fn insert_headers(rows: &mut Vec<Row>, collapsed: u8) -> [Vec<Row>; 8] {
    bucket_refresh();
    let mut hidden: [Vec<Row>; 8] = std::array::from_fn(|_| Vec::new());
    let mut out = Vec::with_capacity(rows.len() + 8);
    let mut last = -1;
    for mut r in rows.drain(..) {
        let b = if (0..8).contains(&r.grp) { r.grp as usize } else { bucket(r.time).clamp(0, 7) as usize };
        r.grp = b as i8;
        if b as i32 != last {
            last = b as i32;
            out.push(Row { name: format!("?{}", bucket_name(b)), dir: false, size: 0, time: 0, icon: -1, thumb: -1, hdr: true, grp: b as i8 });
        }
        if collapsed & (1 << b) != 0 { hidden[b].push(r); } else { out.push(r); }
    }
    *rows = out;
    hidden
}

/// Folds or unfolds the group of heading row `b` (details view): the rows move between the list and `hidden`.
pub(super) fn toggle_collapse(h: HWND, b: usize) {
    if b >= 8 { return; }
    let (list, n) = ST.with_borrow_mut(|st| {
        let bit = 1u8 << b;
        if st.collapsed & bit == 0 {
            st.collapsed |= bit;
            let mut moved = Vec::new();
            let mut i = 0;
            while i < st.rows.len() {
                if !st.rows[i].hdr && st.rows[i].grp as usize == b { moved.push(st.rows.remove(i)); } else { i += 1; }
            }
            st.hidden[b] = moved;
        } else {
            st.collapsed &= !bit;
            if let Some(pos) = st.rows.iter().position(|r| r.hdr && r.grp as usize == b) {
                let hidden = std::mem::take(&mut st.hidden[b]);
                st.rows.splice(pos + 1..pos + 1, hidden);
            }
        }
        (st.list, st.rows.len())
    });
    unsafe {
        let mut none: LVITEMW = std::mem::zeroed();
        none.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
        put(list, LVM_SETITEMSTATE, usize::MAX, &none as *const _ as isize);
        put(list, LVM_SETITEMCOUNT, n, 2); // LVSICF_NOSCROLL
        InvalidateRect(list, ptr::null(), 0);
        ui::status_dirty(h);
    }
}

/// Folds or unfolds a date group in the grouped icon list: the list view's own group is collapsed or expanded, and
/// `State.collapsed` follows so the other view and a reload agree with it.
pub(super) fn toggle_icon_group(list: HWND, b: usize) {
    if b >= 8 { return; }
    let folded = ST.with_borrow_mut(|st| {
        let bit = 1u8 << b;
        let fold = st.collapsed & bit == 0;
        if fold { st.collapsed |= bit; } else { st.collapsed &= !bit; }
        fold
    });
    unsafe {
        let mut g: LVGROUP = std::mem::zeroed();
        g.cbSize = size_of::<LVGROUP>() as u32;
        g.mask = LVGF_STATE;
        g.iGroupId = b as i32 + 1;
        g.stateMask = LVGS_COLLAPSED;
        g.state = LVGS_COLLAPSIBLE | if folded { LVGS_COLLAPSED } else { 0 };
        put(list, LVM_SETGROUPINFO, b + 1, &g as *const _ as isize);
        let mut none: LVITEMW = std::mem::zeroed();
        none.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
        put(list, LVM_SETITEMSTATE, usize::MAX, &none as *const _ as isize); // a heading click is not a file selection
        InvalidateRect(list, ptr::null(), 0);
    }
}

/// Sorts the rows for a column click, keeping folded groups folded and the rows of folded groups in the sort.
pub(super) fn sort_and_regroup(st: &mut State, col: usize, asc: bool) -> usize {
    for v in st.hidden.iter_mut() { st.rows.append(v); }
    st.rows.retain(|r| !r.hdr);
    let grouped = group_on(&st.dir);
    sort_rows(&mut st.rows, col, asc, grouped);
    st.hidden = std::array::from_fn(|_| Vec::new());
    if grouped { let collapsed = st.collapsed; st.hidden = insert_headers(&mut st.rows, collapsed); }
    st.rows.iter_mut().for_each(|r| r.thumb = -2);
    st.rows.len()
}

/// Explorer's "Type" column in short form: "File folder", "TXT file", "File".
pub(super) fn type_text(name: &str, dir: bool) -> String {
    if dir { return t!("Папка с файлами", "File folder", ja: "ファイル フォルダー", pt: "Pasta de arquivos", zh: "文件夹", es: "Carpeta de archivos", de: "Dateiordner", fr: "Dossier", tr: "Dosya klasörü", tw: "檔案資料夾").into(); }
    let file = name.rsplit('\\').next().unwrap_or(name);
    match file.rsplit_once('.') { Some((stem, e)) if !stem.is_empty() && !e.is_empty() => tf!("Файл {}", "{} file", ja: "{} ファイル", pt: "Arquivo {}", zh: "{} 文件", es: "Archivo {}", de: "{}-Datei", fr: "{} fichier", tr: "{} dosyası", tw: "{} 檔案", e.to_uppercase()), _ => t!("Файл", "File", ja: "ファイル", pt: "Arquivo", zh: "文件", es: "Archivo", de: "Datei", fr: "Fichier", tr: "Dosya", tw: "檔案").into() }
}

/// Explorer shows file sizes in KB; the bigger ones read better in MB / GB.
pub(super) fn size_text(b: u64) -> String {
    const MB: u64 = 1 << 20;
    if b < MB { format!("{} KB", b.div_ceil(1024)) } else if b < 1 << 30 { format!("{:.1} MB", b as f64 / MB as f64) } else { format!("{:.2} GB", b as f64 / (1u64 << 30) as f64) }
}

pub(super) fn date_text(ft: u64) -> String {
    use windows_sys::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    if ft == 0 { return String::new(); }
    unsafe {
        let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
        let (mut u, mut l): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        if FileTimeToSystemTime(&f, &mut u) == 0 || SystemTimeToTzSpecificLocalTime(ptr::null(), &u, &mut l) == 0 { return String::new(); }
        format!("{:04}-{:02}-{:02} {:02}:{:02}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute)
    }
}

/// Rows of `dir`, folders first. Desktop mode merges the public desktop (absolute names) and hides hidden files.
/// None = `dir` itself is unreadable. The rows carry their date group; headings are added by the caller.
pub(super) fn rows_of(dir: &PathBuf) -> Option<Vec<Row>> {
    if this_pc(dir) { return Some(ui::drive_rows()); }
    let grouped = group_on(dir);
    if sh::is_portable(dir) {
        let mut rows: Vec<Row> = sh::portable_rows(dir)?.into_iter().map(|(name, folder)| Row { name, dir: folder, size: 0, time: 0, icon: -1, thumb: -2, hdr: false, grp: -1 }).collect();
        sort_rows(&mut rows, SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed), false);
        return Some(rows);
    }
    if !desk() {
        if let Some((arc, inner)) = zipx::split_zip(dir) { // inside a .zip: its entries are the rows
            let mut rows: Vec<Row> = zipx::list_dir(&arc, &inner).ok()?.into_iter().map(|i| Row { name: i.name, dir: i.dir, size: i.size, time: zipx::dos_to_filetime(i.time), icon: -1, thumb: -2, hdr: false, grp: -1 }).collect();
            sort_rows(&mut rows, SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed), grouped);
            return Some(rows);
        }
    }
    let mut dirs = vec![dir.clone()];
    if desk() { dirs.extend(sh::desktop_dirs().into_iter().skip(1)); }
    // the desktop shows the Recycle Bin like Explorer's (#219): a row named by its shell address, opened by Explorer
    let mut rows = if desk() { vec![Row { name: BIN.into(), dir: false, size: 0, time: 0, icon: -1, thumb: -2, hdr: false, grp: -1 }] } else { vec![] };
    for (n, d) in dirs.iter().enumerate() {
        let Ok(rd) = fs::read_dir(d) else { if n == 0 { return None } else { continue } };
        for e in rd.flatten() {
            let m = e.metadata().ok();
            if (desk() || !SHOW_HIDDEN.load(Relaxed)) && m.as_ref().is_some_and(|m| m.file_attributes() & 2 != 0) { continue; } // FILE_ATTRIBUTE_HIDDEN
            let name = if n == 0 { e.file_name().to_string_lossy().into_owned() } else { e.path().to_string_lossy().into_owned() };
            rows.push(row(name, m.as_ref()));
        }
    }
    sort_rows(&mut rows, SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed), grouped);
    Some(rows)
}

/// Loads `dir` into the file list and the active tab. Unreadable dir (access denied, gone) leaves the view unchanged.
/// Never call with ST borrowed: the list sends GETDISPINFO back into the window proc.
pub(super) fn changed_at(dir: &Path) -> Option<std::time::SystemTime> { fs::metadata(dir).and_then(|m| m.modified()).ok() }

/// A local folder's write time moves when something in it appears, vanishes or is renamed; polled, so no handle is held
/// that would block renaming a parent or ejecting a drive.
// shortcut: network folders (a dead share would stall the window) and FAT drives (no folder times) still need F5
pub(super) unsafe fn refresh_if_changed(h: HWND) { unsafe {
    let (list, dir, paths) = selected();
    if ui::searching() || this_pc(&dir) || in_zip() || sh::is_portable(&dir) || dir.to_string_lossy().starts_with(r"\\") { return; }
    let root: PathBuf = dir.components().take(2).collect();
    if windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(w(&root.to_string_lossy()).as_ptr()) == 4 { return; } // DRIVE_REMOTE
    if changed_at(&dir) == SEEN_CHANGE.get() { return; }
    // not under a drag, an open menu or a name box: the next tick
    let busy = !windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture().is_null()
        || IsWindowVisible(FindWindowW(w("#32768").as_ptr(), ptr::null())) != 0
        || put(list, LVM_GETEDITCONTROL, 0, 0) != 0;
    if busy { return; }
    reload(h);
    let list = ST.with_borrow(|st| st.list);
    let again: Vec<usize> = ST.with_borrow(|st| st.rows.iter().enumerate().filter(|(_, r)| !r.hdr && paths.contains(&st.dir.join(&r.name))).map(|(i, _)| i).collect());
    for i in again {
        let mut item: LVITEMW = std::mem::zeroed();
        (item.stateMask, item.state) = (LVIS_SELECTED, LVIS_SELECTED);
        put(list, LVM_SETITEMSTATE, i, &item as *const _ as isize);
    }
}}

/// The group list folds its groups itself: read the folded ones back into `State.collapsed` before it is cleared or left.
pub(super) fn sync_group_state() {
    let (list, on) = ST.with_borrow(|st| (st.glist, st.grouped_icons));
    if !on || list.is_null() { return; }
    unsafe {
        for b in 0..8usize {
            let mut g: LVGROUP = std::mem::zeroed();
            g.cbSize = size_of::<LVGROUP>() as u32;
            g.mask = LVGF_STATE;
            g.stateMask = LVGS_COLLAPSED;
            g.iGroupId = b as i32 + 1;
            if SendMessageW(list, LVM_GETGROUPINFO, b + 1, &mut g as *mut _ as isize) >= 0 {
                let folded = g.state & LVGS_COLLAPSED != 0;
                ST.with_borrow_mut(|st| if folded { st.collapsed |= 1 << b; } else { st.collapsed &= !(1 << b); });
            }
        }
    }
}

/// Fills the grouped icon list (a real, non-virtual list view, so the system draws the date groups and folds them on a
/// click): one group per date heading present, items in the details order inside each group.
/// Pictures are asked for as items are painted (LVN_GETDISPINFO), so a big folder does not load them all.
/// `keep` = the same folder is being reloaded: stay where the user scrolled to.
pub(super) unsafe fn fill_icon_groups(list: HWND, keep: bool) {
    let (specs, present, collapsed) = ST.with_borrow(|st| {
        let mut present = [false; 8];
        let specs: Vec<(String, i32)> = st.rows.iter().filter(|r| !r.hdr).map(|r| {
            let b = r.grp.clamp(0, 7) as usize;
            present[b] = true;
            (shown_name(&r.name, false), b as i32 + 1)
        }).collect();
        (specs, present, st.collapsed)
    });
    let mut was = POINT { x: 0, y: 0 };
    unsafe {
        if keep { put(list, LVM_GETORIGIN, 0, &mut was as *mut _ as isize); }
        put(list, LVM_DELETEALLITEMS, 0, 0);
        put(list, LVM_ENABLEGROUPVIEW, 0, 0);
        for b in 0..8usize { put(list, LVM_REMOVEGROUP, b + 1, 0); }
        for b in 0..8usize {
            if !present[b] { continue; }
            let title = bucket_name(b);
            let mut hdr = w(title);
            let mut g: LVGROUP = std::mem::zeroed();
            g.cbSize = size_of::<LVGROUP>() as u32;
            g.mask = LVGF_HEADER | LVGF_GROUPID | LVGF_STATE;
            g.pszHeader = hdr.as_mut_ptr();
            g.cchHeader = title.encode_utf16().count() as i32;
            g.iGroupId = b as i32 + 1;
            g.stateMask = LVGS_COLLAPSIBLE | LVGS_COLLAPSED;
            g.state = LVGS_COLLAPSIBLE; // laid out unfolded first, so fit_group_metrics can measure the heading band
            put(list, LVM_INSERTGROUP, usize::MAX, &g as *const _ as isize);
        }
        for (i, (label, gid)) in specs.iter().enumerate() {
            let mut text = w(label);
            let mut it: LVITEMW = std::mem::zeroed();
            it.mask = LVIF_TEXT | LVIF_GROUPID | LVIF_IMAGE;
            it.iItem = i as i32;
            it.pszText = text.as_mut_ptr();
            it.iGroupId = *gid;
            it.iImage = -1; // I_IMAGECALLBACK
            put(list, LVM_INSERTITEMW, 0, &it as *const _ as isize);
        }
        put(list, LVM_ENABLEGROUPVIEW, 1, 0);
        ui::fit_group_metrics(list); // every heading row (folded or not) is one ROW_H tall
        for b in 0..8usize {
            if collapsed & (1 << b) == 0 { continue; }
            let mut g: LVGROUP = std::mem::zeroed();
            g.cbSize = size_of::<LVGROUP>() as u32;
            g.mask = LVGF_STATE;
            g.iGroupId = b as i32 + 1;
            g.stateMask = LVGS_COLLAPSED;
            g.state = LVGS_COLLAPSIBLE | LVGS_COLLAPSED;
            put(list, LVM_SETGROUPINFO, b + 1, &g as *const _ as isize);
        }
    }
    if keep {
        let mut now = POINT { x: 0, y: 0 };
        put(list, LVM_GETORIGIN, 0, &mut now as *mut _ as isize);
        put(list, LVM_SCROLL, 0, (was.y - now.y) as isize);
    }
}

pub(super) fn load(h: HWND, dir: PathBuf) {
    let seen = changed_at(&dir); // taken before reading, so a change in between is not missed
    if !desk() { ui::set_search(None); } // a folder again: the pill shows its path, and rows group again
    let Some(mut rows) = rows_of(&dir) else { return };
    sync_group_state(); // the icon list's own folds are about to be rebuilt or hidden
    let (same, thumbs, prev_collapsed, old_active) = ST.with_borrow(|st| (st.dir == dir, st.thumbs, st.collapsed, st.list));
    let collapsed = if same { prev_collapsed } else { 0 };
    let grouped = group_on(&dir);
    let grouped_icons = thumbs && grouped;
    let mut hidden: [Vec<Row>; 8] = std::array::from_fn(|_| Vec::new());
    if grouped && !grouped_icons { hidden = insert_headers(&mut rows, collapsed); }
    SEEN_CHANGE.set(seen);
    if !desk() { unsafe { SetWindowTextW(h, w(&address_text(&dir)).as_ptr()) }; }
    let (list, main_list, glist, tab, edit, active, n) = ST.with_borrow_mut(|st| {
        if let Some(t) = st.tabs.get_mut(st.active) { *t = dir.clone(); }
        st.dir = dir.clone(); st.rows = rows; st.hidden = hidden; st.collapsed = collapsed;
        st.grouped_icons = grouped_icons;
        st.list = if grouped_icons { st.glist } else { st.main_list };
        if !NAV.load(Relaxed) { st.hist.visit(dir.clone()); }
        (st.list, st.main_list, st.glist, st.tab, st.edit, st.active, st.rows.len())
    });
    if !desk() {
        unsafe {
            if grouped_icons { ShowWindow(main_list, SW_HIDE); ShowWindow(glist, SW_SHOW); }
            else { ShowWindow(glist, SW_HIDE); ShowWindow(main_list, SW_SHOW); }
            if old_active != list && GetFocus() == old_active { SetFocus(list); }
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(h, &mut cr);
            ui::layout_children(cr.right, cr.bottom);
        }
    }
    unsafe { SetWindowTextW(edit, w(&address_text(&dir)).as_ptr()) };
    shellwin::navigated(&dir);
    if !desk() { list_view(list, this_pc(&dir)); ui::place_edit(tab); }
    tab_text(tab, active, &label(&dir), false);
    ui::nav_dirty(); // the pane highlights where we are
    reset_thumbs();
    if desk() {
        put(list, LVM_DELETEALLITEMS, 0, 0);
        desk::fill(list, n);
    } else if grouped_icons {
        unsafe { fill_icon_groups(list, same && old_active == list); }
    } else if same {
        let mut none: LVITEMW = unsafe { std::mem::zeroed() };
        none.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
        put(list, LVM_SETITEMSTATE, usize::MAX, &none as *const _ as isize); // rows moved: selection would hit others
        put(list, LVM_SETITEMCOUNT, n, 2); // LVSICF_NOSCROLL
    } else {
        put(list, LVM_DELETEALLITEMS, 0, 0);
        put(list, LVM_SETITEMCOUNT, n, 0);
    }
    if !this_pc(&dir) {
        let names = ST.with_borrow(|st| st.rows.iter().chain(st.hidden.iter().flatten()).filter(|r| r.dir && !r.hdr).map(|r| r.name.clone()).collect());
        folder_sizes(h, dir, names);
    }
}

pub(super) fn list_view(list: HWND, drives: bool) {
    if ST.with_borrow(|st| st.grouped_icons) {
        unsafe { ui::thumb_spacing(list); }
        return;
    }
    ui::drive_columns(list, drives);
    let thumbs = ST.with_borrow(|st| st.thumbs) && !drives;
    let mode = if thumbs { LV_VIEW_ICON } else { LV_VIEW_DETAILS };
    if put(list, LVM_GETVIEW, 0, 0) != mode as isize {
        ui::row_height(list, !thumbs);
        put(list, LVM_SETVIEW, mode as usize, 0);
    }
    if thumbs { unsafe { ui::thumb_spacing(list) }; } // labels and cell height follow this folder's names
}

pub(super) fn reload(h: HWND) { load(h, cur_dir()); }

/// (list, current dir, full paths of the selected rows)
pub(super) fn selected() -> (HWND, PathBuf, Vec<PathBuf>) {
    ST.with_borrow(|st| {
        // Drive roots are destinations, not ordinary rows you can cut, rename or delete.
        if this_pc(&st.dir) && !ui::searching() { return (st.list, st.dir.clone(), Vec::new()); }
        let (mut sel, mut i) = (vec![], -1isize);
        loop {
            i = put(st.list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
            let Some(r) = usize::try_from(i).ok().and_then(|i| st.rows.get(i)) else { break };
            if !r.hdr && r.name != BIN { sel.push(st.dir.join(&r.name)); } // the bin is no file: not deleted, copied or dragged
        }
        (st.list, st.dir.clone(), sel)
    })
}
