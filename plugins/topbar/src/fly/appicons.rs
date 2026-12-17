//! topbar flyouts: loading icons of the Start list in the background.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

pub(super) fn icon_worker() -> &'static (Mutex<IconQueue>, Condvar) {
    ICON_WORK.get_or_init(|| {
        let pair = (Mutex::new(IconQueue { fifo: VecDeque::new(), queued: HashSet::new() }), Condvar::new());
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let (lock, cvar) = ICON_WORK.get().unwrap();
            loop {
                let item = {
                    let mut q = lock.lock().unwrap();
                    while q.fifo.is_empty() {
                        q = cvar.wait(q).unwrap();
                    }
                    let it = q.fifo.pop_front().unwrap();
                    q.queued.remove(&it.0);
                    it
                };
                let ic = lnk_icon_at(&item.0, item.1);
                ICON_DONE.lock().unwrap().push((item.0, ic as isize));
                // Post for every finished icon: a single post that lands on a panel being closed (or is handled while
                // the panel is not the current one) must not silence the worker for the rest of the session.
                let hw = START_HW.load(Relaxed);
                if hw != 0 {
                    PostMessageW(hw as HWND, WM_APP_ICON, 0, 0);
                }
            }
        });
        pair
    })
}

pub(super) fn enqueue_icon(path: Vec<u16>, px: i32) {
    let (lock, cvar) = icon_worker();
    let mut q = lock.lock().unwrap();
    if q.queued.insert(path.clone()) {
        q.fifo.push_back((path, px));
        cvar.notify_one();
    }
}

/// Queues every app icon that is not cached yet (UI thread only: `ICONS` is thread-local). Opening Start warms the
/// whole list in the background, so scrolling down finds the icons already there instead of iconless rows.
pub(super) fn enqueue_missing_icons() {
    let px = icon_px();
    let apps = APPS.lock().unwrap();
    ICONS.with_borrow_mut(|m| {
        for a in apps.iter().filter(|a| !a.is_group) {
            if !m.contains_key(&a.path) {
                enqueue_icon(a.path.clone(), px);
            }
        }
    });
}

/// Clears cached Start icons (e.g. when the user changes icon size) so they reload at the new size.
pub unsafe fn clear_icons() {
    ICONS.with_borrow_mut(|m| {
        for (_, ic) in m.drain() {
            if !ic.is_null() {
                DestroyIcon(ic);
            }
        }
    });
    ICON_RETRY.with_borrow_mut(|r| r.clear());
    for (_, ic) in ICON_DONE.lock().unwrap().drain(..) {
        if ic != 0 {
            DestroyIcon(ic as HICON);
        }
    }
}

pub(super) unsafe fn drain_ready_icons() -> bool {
    let ready: Vec<(Vec<u16>, isize)> = {
        let mut g = ICON_DONE.lock().unwrap();
        if g.is_empty() {
            return false;
        }
        std::mem::take(&mut *g)
    };
    ICONS.with_borrow_mut(|m| {
        if m.len() + ready.len() > ICON_CACHE_CAP {
            for (_, ic) in m.drain() {
                if !ic.is_null() {
                    DestroyIcon(ic);
                }
            }
        }
        for (path, raw) in ready {
            let ic = raw as HICON;
            if !ic.is_null() {
                ICON_RETRY.with_borrow_mut(|r| { r.remove(&path); }); // a retry that worked
            }
            if let Some(old) = m.insert(path, ic) {
                if !old.is_null() && old != ic {
                    DestroyIcon(old);
                }
            }
        }
    });
    true
}
