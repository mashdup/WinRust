//! rust-settings: the window's message handlers
//! (one function per arm of `proc`; shares the parent's items through `super::*`).
#![allow(unsafe_op_in_unsafe_fn)] // the arms sat inside an unsafe block

use super::*;

pub(super) unsafe fn on_mousemove(hwnd: HWND, lp: LPARAM) -> LRESULT {
        if let Some(src) = APP.with_borrow(|a| a.drag) {
            let (mut rc, dpi) = (std::mem::zeroed::<RECT>(), APP.with_borrow(|a| a.dpi));
            GetClientRect(hwnd, &mut rc);
            let (l, r) = track(rc.right, dpi);
            audio::set_volume(src, slider_value((lp & 0xFFFF) as i16 as i32, l, r));
            InvalidateRect(hwnd, null(), 0);
        }
        if APP.with_borrow(|a| a.arr.is_some()) {
            let mut rc = std::mem::zeroed::<RECT>();
            GetClientRect(hwnd, &mut rc);
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
            APP.with_borrow_mut(|a| {
                let Some(bx) = arr_box(a, rc.right) else { return };
                let (px, py) = arr_map(&a.layout, bx).desk(x, y);
                if let Some(d) = a.arr.as_mut() {
                    d.cur = (px - d.grab.0, py - d.grab.1);
                    let m = a.layout[d.idx];
                    d.moved |= (d.cur.0 - m.x).abs() + (d.cur.1 - m.y).abs() > 60;
                }
            });
            InvalidateRect(hwnd, null(), 0);
        }
        let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
        TrackMouseEvent(&mut te);
        let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let over = APP.with_borrow_mut(|a| {
            let it = pick_item(a, rc.right, rc.bottom, x, y);
            let pk = a.pick.as_mut()?;
            let old = pk.hover;
            pk.hover = it.or(old);
            Some(old != pk.hover)
        });
        if over.is_some() {
            if over == Some(true) {
                InvalidateRect(hwnd, null(), 0);
            }
            return 0; // rows under an open list do not light up
        }
        let changed = APP.with_borrow_mut(|a| {
            let side = a.dpi * SIDE / 96;
            let now = a.pages.get(a.page).and_then(|pg| (x >= side).then(|| row_at_scrolled(a, y)).flatten().filter(|&i| !matches!(pg.rows[i], Row::Info(..) | Row::Header(_) | Row::Arrange(_))));
            std::mem::replace(&mut a.hover, now) != now
        });
        if changed {
            InvalidateRect(hwnd, null(), 0);
        }
        0
}

pub(super) unsafe fn on_lbuttondown(hwnd: HWND, lp: LPARAM) -> LRESULT {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        // an open list takes the click: an item is chosen, anywhere else only closes it
        let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
            let search = GetDlgItem(hwnd, APP_SEARCH);
            if !search.is_null() {
                let r = search_rect(rc.right, APP.with_borrow(|a| a.dpi)).0;
                if PtInRect(&r, POINT { x, y }) != 0 {
                    SetFocus(search);
                    return 0;
                }
            }
        if let Some(picked) = APP.with_borrow_mut(|a| {
            let it = pick_item(a, rc.right, rc.bottom, x, y);
            a.pick.take().map(|pk| it.map(|i| (pk.op, i)))
        }) {
            if let Some((op, i)) = picked {
                choose(hwnd, op, i);
            }
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        // a finished Wi-Fi message goes with the next click; a prompt or a running connection keeps its own
        APP.with_borrow_mut(|a| {
            if a.prompt.is_none() && a.connecting.is_none() {
                a.msg = None;
            }
        });
        match click(x, y, rc.right) {
            Some(Act::Do(Op::Radio)) => {
                wifi::set_radio(!RADIO.get().is_some_and(|r| r.0));
                SetTimer(hwnd, 2, 1500, None);
            }
            Some(Act::Do(Op::Hidden)) => open_prompt(hwnd, Prompt::Ssid),
            Some(Act::Do(op)) => display_or_mute(hwnd, op),
            Some(Act::Pick(op, row)) => open_pick(hwnd, op, row),
            Some(Act::Volume(v, src)) => {
                audio::set_volume(src, v);
                SetCapture(hwnd);
                APP.with_borrow_mut(|a| a.drag = Some(src));
            }
            Some(Act::Cmd(cmd)) => {
                let label = APP.with_borrow(|a| row_at_scrolled(a, (lp >> 16) as i16 as i32).and_then(|i| match a.pages.get(a.page)?.rows.get(i)? {
                    Row::Item(l, ..) => Some(l.clone()),
                    _ => None,
                }));
                run_cmd(hwnd, &label.unwrap_or_default(), cmd);
            }
            Some(Act::Arr(x, y)) => {
                let started = APP.with_borrow_mut(|a| {
                    let bx = arr_box(a, rc.right)?;
                    let (px, py) = arr_map(&a.layout, bx).desk(x, y);
                    let i = a.layout.iter().position(|m| px >= m.x && px < m.x + m.w && py >= m.y && py < m.y + m.h)?;
                    let m = a.layout[i];
                    a.arr = Some(ArrDrag { idx: i, grab: (px - m.x, py - m.y), cur: (m.x, m.y), moved: false });
                    Some(())
                });
                if started.is_some() {
                    SetCapture(hwnd);
                }
            }
            Some(Act::Page(i)) => goto(hwnd, i),
            Some(Act::Flip(k, n, v)) => {
                if sys::set_hkcu_dword(k, n, v) {
                    if k == PERSONALIZE {
                        sys::announce_theme();
                    } else if k == ext::INET {
                        ext::proxy_changed();
                    }
                }
            }
            Some(Act::Menu(clsid, on)) => {
                menu::set(&clsid, on);
                refresh_page(hwnd);
            }
            Some(Act::Wifi(n)) => wifi_click(hwnd, n),
            Some(Act::Adapter(name)) => {
                EXPANDED.with_borrow_mut(|e| *e = if e.as_deref() == Some(name.as_str()) { None } else { Some(name) });
                refresh_page(hwnd);
            }
            None => {}
        }
        InvalidateRect(hwnd, null(), 0);
        0
}

pub(super) unsafe fn on_keydown(hwnd: HWND, wp: WPARAM) -> LRESULT {
        match wp as u16 {
            VK_ESCAPE | VK_UP | VK_DOWN | VK_RETURN if APP.with_borrow(|a| a.pick.is_some()) => {
                // keys in an open list: arrows move, Enter chooses, Esc closes
                let key = wp as u16;
                let go = APP.with_borrow_mut(|a| {
                    let pk = a.pick.as_mut()?;
                    let n = pk.items.len();
                    match key {
                        VK_UP | VK_DOWN => {
                            let h = pk.hover.map_or(0, |h| if key == VK_UP { h.saturating_sub(1) } else { (h + 1).min(n - 1) });
                            pk.hover = Some(h);
                            pk.top = pk.top.min(h).max((h + 1).saturating_sub(PICK_MAX));
                            None
                        }
                        VK_RETURN => a.pick.take().and_then(|pk| pk.hover.map(|h| (pk.op, h))),
                        _ => {
                            a.pick = None;
                            None
                        }
                    }
                });
                if let Some((op, i)) = go {
                    choose(hwnd, op, i);
                }
                InvalidateRect(hwnd, null(), 0);
            }
            VK_F if GetKeyState(VK_CONTROL as i32) < 0 && APP.with_borrow(|a| a.page == APPS_PAGE) => {
                let search = GetDlgItem(hwnd, APP_SEARCH);
                SetFocus(search);
                SendMessageW(search, EM_SETSEL, 0, -1);
            }
            VK_ESCAPE if APP.with_borrow(|a| a.page == APPS_PAGE && !a.app_query.is_empty()) => {
                let search = GetDlgItem(hwnd, APP_SEARCH);
                SetWindowTextW(search, wide("").as_ptr());
                SetFocus(search);
            }
            VK_ESCAPE => {
                if APP.with_borrow(|a| a.pending > 0) {
                    finish_confirm(hwnd, false);
                } else if APP.with_borrow(|a| a.prompt.is_some()) {
                    close_prompt(hwnd);
                    InvalidateRect(hwnd, null(), 0);
                } else {
                    DestroyWindow(hwnd);
                }
            }
            VK_RETURN if APP.with_borrow(|a| a.pending > 0) => finish_confirm(hwnd, true),
            k @ (VK_UP | VK_DOWN) => {
                let to = APP.with_borrow(|a| if k == VK_UP { a.page.saturating_sub(1) } else { (a.page + 1).min(a.pages.len() - 1) });
                goto(hwnd, to);
                InvalidateRect(hwnd, null(), 0);
            }
            _ => {}
        }
        0
}
