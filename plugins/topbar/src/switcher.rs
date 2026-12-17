//! topbar: the Alt+Tab grid.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static SWWND: Cell<HWND> = const { Cell::new(null_mut()) }; // the Alt+Tab switcher
    pub(super) static SW: RefCell<(Vec<HWND>, usize)> = const { RefCell::new((Vec::new(), 0)) }; // its windows (z-order) and selection
    pub(super) static SW_MON: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) }; // the monitor it is shown on
    pub(super) static SW_CARDS: RefCell<(Vec<RECT>, Vec<Option<thumbs::Thumbnail>>)> = const { RefCell::new((Vec::new(), Vec::new())) }; // card rects, DWM previews
    pub(super) static SW_HOVER: Cell<Option<usize>> = const { Cell::new(None) };
    pub(super) static SW_CLOSE_PRESS: Cell<Option<HWND>> = const { Cell::new(None) };
    // where the pointer was when the cards were laid out: a window appearing under a still pointer gets a WM_MOUSEMOVE,
    // which must not pick the card under it (#183, #116); None once the pointer really moved
    pub(super) static SW_PT: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    // a game's cursor clip when the switcher opened, and its window: put back on close when we return to it
    pub(super) static SW_CLIP: Cell<Option<(RECT, HWND)>> = const { Cell::new(None) };
}

pub(super) unsafe fn alt_tab(back: bool) {
    let sw = SWWND.get();
    if IsWindowVisible(sw) == 0 {
        let mut v: Vec<HWND> = Vec::new();
        EnumWindows(Some(collect), &mut v as *mut _ as LPARAM); // z-order: the active window first, then the one before it
        // ... but the topmost band (always-on-top overlays) comes before every normal window there: tier it back (#549)
        let with_topmost: Vec<(HWND, bool)> = v.iter().map(|&w| (w, GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0)).collect();
        v = alt_order::switcher_order(&with_topmost, Some(GetForegroundWindow()));
        // per monitor: only the windows on the active window's monitor (when there is another one to switch to), shown on that monitor
        let mut mon = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
        if i18n::style::alttab_per_monitor() && !v.is_empty() {
            let of = |w: HWND| MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
            let m0 = of(v[0]);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(m0, &mut mi) != 0 {
                let same: Vec<HWND> = v.iter().copied().filter(|&w| of(w) == m0).collect();
                if same.len() > 1 {
                    v = same;
                    mon = mi.rcMonitor;
                }
            }
        }
        let n = v.len();
        if n == 0 {
            return SWITCHING.store(false, Relaxed);
        }
        SW.set((v, if n == 1 { 0 } else if back { n - 1 } else { 1 }));
        SW_MON.set(mon);
        // a game in mouse-look clips the pointer to a pixel at its center and re-clips it while it keeps the focus, so the
        // pointer snaps back the moment it leaves the cards. Take the focus (as the system switcher does) so the game lets
        // the pointer go anywhere, and release the clip too in case it keeps it without the focus.
        let mut c: RECT = zeroed();
        let fg = GetForegroundWindow();
        SW_CLIP.set(None);
        if GetClipCursor(&mut c) != 0 && clipped(&c) {
            SW_CLIP.set(Some((c, fg)));
            ClipCursor(null());
            SetTimer(sw, SW_CLIP_TIMER, 10, None);
        }
        sw_layout(sw);
        if SW_CLIP.get().is_some() {
            let ex = GetWindowLongW(sw, GWL_EXSTYLE) as u32;
            SetWindowLongW(sw, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE) as i32);
            force_fg(sw);
        }
    } else {
        SW.with_borrow_mut(|(v, i)| *i = if back { (*i + v.len() - 1) % v.len() } else { (*i + 1) % v.len() });
    }
    InvalidateRect(sw, null(), 0);
}

/// Sizes the switcher for its windows (centered on its monitor) and puts the live previews on the cards.
pub(super) unsafe fn sw_layout(sw: HWND) {
    SW_HOVER.set(None);
    SW_PT.set(Some(cursor()));
    let mon = SW_MON.get();
    let (scr, sch) = (mon.right - mon.left, mon.bottom - mon.top);
    let pad = sc(thumbs::GAP) + sc(4);
    let wins = SW.with_borrow(|(v, _)| v.clone());
    let k = if opt(Opt::BigAltTab) != 0 { 5 } else { 3 }; // halves: bigger than the hover previews (#190)
    let (mut rects, tw, th) = thumbs::grid(wins.len(), scr * 9 / 10 - 2 * pad, sch * 8 / 10 - 2 * pad, sc(thumbs::CARD_W * k / 2), sc(thumbs::CARD_H * k / 2), sc(thumbs::GAP));
    rects.iter_mut().for_each(|r| *r = RECT { left: r.left + pad, top: r.top + pad, right: r.right + pad, bottom: r.bottom + pad });
    let (w, h) = (tw + 2 * pad, th + 2 * pad);
    SW_CARDS.with_borrow_mut(|(_, ids)| thumbs::unregister(sw, ids));
    SetWindowRgn(sw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(18), rr(18)), 1);
    SetWindowPos(sw, HWND_TOPMOST, mon.left + (scr - w) / 2, mon.top + (sch - h) / 2, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    let ids = thumbs::register(sw, &wins, &rects);
    SW_CARDS.set((rects, ids));
}

/// Request a normal close without activating the target. The app may cancel, so wait for its window to go away.
pub(super) unsafe fn alt_close(index: usize) {
    let w = SW.with_borrow(|(v, _)| v.get(index).copied());
    if let Some(w) = w {
        PostMessageW(w, WM_CLOSE, 0, 0);
    }
}

pub(super) unsafe fn sw_remove_window(w: HWND) {
    let empty = SW.with_borrow_mut(|(v, i)| {
        let index = v.iter().position(|&candidate| candidate == w)?;
        v.remove(index);
        *i = (*i - usize::from(index < *i)).min(v.len().saturating_sub(1));
        Some(v.is_empty())
    });
    if empty == Some(true) {
        alt_done(true);
        SWITCHING.store(false, Relaxed);
    } else if empty == Some(false) {
        sw_layout(SWWND.get());
        InvalidateRect(SWWND.get(), null(), 0);
    }
}

/// Alt released: switch to the selected window (restored if minimized). Esc: just close.
pub(super) unsafe fn alt_done(cancel: bool) {
    ShowWindow(SWWND.get(), SW_HIDE);
    KillTimer(SWWND.get(), SW_CLIP_TIMER);
    SW_HOVER.set(None);
    SW_CLOSE_PRESS.set(None);
    SW_CARDS.with_borrow_mut(|(r, ids)| {
        thumbs::unregister(SWWND.get(), ids);
        r.clear();
    });
    let (v, i) = SW.take();
    let target = v.get(i).copied().filter(|&w| !cancel && IsWindowVisible(w) != 0);
    if let Some(w) = target {
        if w as isize != FS_WND.get() {
            FS_LEFT.set(now_ms()); // the user left the fullscreen window: no settling wait (#269)
        }
        bring(w);
    }
    // we took the focus and made the switcher activatable because a game was clipping the pointer: put the style back,
    // return the focus to that game on Esc, and give it its mouse-look clip back when we stay on / return to it
    if let Some((c, fg)) = SW_CLIP.take() {
        let sw = SWWND.get();
        let ex = GetWindowLongW(sw, GWL_EXSTYLE) as u32;
        SetWindowLongW(sw, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as i32);
        let return_to_game = cancel && IsWindowVisible(fg) != 0;
        if return_to_game {
            force_fg(fg);
        }
        if return_to_game || target == Some(fg) {
            ClipCursor(&c);
        }
    }
}

pub(super) unsafe extern "system" fn sw_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
    let at = || SW_CARDS.with_borrow(|(r, _)| thumbs::card_at(r, x, y));
    let close_at = |k| SW_CARDS.with_borrow(|(r, _)| {
        let c = thumbs::close_rect(&r[k]);
        x >= c.left && x < c.right && y >= c.top && y < c.bottom
    });
    let close_shown = |k| SW_HOVER.get() == Some(k) || SW.with_borrow(|(_, i)| *i == k);
    match msg {
        WM_PAINT => SW.with_borrow(|(v, sel)| SW_CARDS.with_borrow(|(r, ids)| thumbs::paint(hwnd, v, r, ids, Some(*sel), SW_HOVER.get()))),
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => {
            if SW_PT.get().is_some_and(|p| nudged(p, cursor(), sc(10))) {
                return 0;
            }
            SW_PT.set(None);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let hit = at();
            let hover_changed = SW_HOVER.replace(hit) != hit;
            // Even when hovering does not pick a window, show which card can be closed.
            let selection_changed = opt(Opt::NoAltHover) == 0 && hit.is_some_and(|k|
                SW.with_borrow_mut(|(_, i)| std::mem::replace(i, k)) != k);
            if hover_changed || selection_changed {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            if SW_HOVER.take().is_some() { InvalidateRect(hwnd, null(), 0); }
        }
        WM_LBUTTONDOWN => {
            let hit = at().filter(|&k| close_at(k) && close_shown(k));
            SW_CLOSE_PRESS.set(hit.and_then(|k| SW.with_borrow(|(v, _)| v.get(k).copied())));
        }
        WM_LBUTTONUP => {
            let pressed = SW_CLOSE_PRESS.take();
            let Some(k) = at() else { return 0 };
            if let Some(w) = pressed {
                if close_at(k) && SW.with_borrow(|(v, _)| v.get(k) == Some(&w)) {
                    alt_close(k);
                }
            } else {
                SW.with_borrow_mut(|(_, i)| *i = k);
                SWITCHING.store(false, Relaxed);
                if GetAsyncKeyState(VK_MENU as i32) < 0 {
                    keys(&[0xE8]); // Alt is still down: its release must not open the menu bar of the app we switch to
                }
                alt_done(false);
            }
        }
        WM_MBUTTONUP => { if let Some(k) = at() { alt_close(k); } }
        WM_MOUSEWHEEL => alt_tab((wp >> 16) as i16 > 0),
        WM_TIMER if wp == SW_CLIP_TIMER => { ClipCursor(null()); }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
