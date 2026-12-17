# topbar

The taskbar replacement. `main.rs` holds types, shared state, the window procedure and `main`; `fly.rs` is the flyouts (Start, Wi-Fi, volume, calendar). Do not start the bar to try a change unless asked: it hides the Windows taskbar. Test with `scripts\check.ps1 -p topbar`.

| File under `src/` | What |
|---|---|
| `activate.rs` | bringing a window to the front, opening and closing apps. |
| `alt_order.rs` | Alt+Tab order for the switcher |
| `anim.rs` | easing, hover and press animation, the bar sliding in and out. |
| `app_icon.rs` | The app-icon size rule, kept free of Windows calls so it can be tested on any host. |
| `appmenu.rs` | the right click menu of a button and moving the bar between monitors. |
| `apps.rs` | programs, shortcuts, package ids and their icons. |
| `buttons.rs` | the window list, the buttons, their order, layout and hit testing. |
| `clip.rs` | Win+Shift+S: the region clipper. The desktop is copied once, shown dimmed on a full-screen window, and the rec |
| `clock.rs` | clock texts, their settings, and the Discord badge. |
| `discord.rs` | Discord's unread count, read from its window title ("(3) Discord \| Friends"). Under Explorer the app's own ove |
| `emoji.rs` | Win+. / Win+; without Explorer (#581): borderless Windows 11 Fluent emoji & symbol picker. Captures the foregr |
| `emoji_data.rs` | Generated from Unicode emoji-test.txt (fully-qualified, base emojis). |
| `events.rs` | window events and the keyboard hook helpers. |
| `file_manager.rs` | The old File Explorer shortcut and the default Rust shortcut are aliases only while Rust Explorer handles fold |
| `fit.rs` | how long the bar must be to fit its buttons (pure, tested) |
| `fly.rs` | Own flyouts instead of the stock Windows ones: Start (search + all apps + power), Wi-Fi, volume, battery (+ br |
| `fly/appicons.rs` | loading icons of the Start list in the background. |
| `fly/calendar.rs` | the month grid and reminders. |
| `fly/draw.rs` | drawing the flyouts. |
| `fly/menus.rs` | context menus and the output device list. |
| `fly/radio.rs` | Wi-Fi networks, the radio and brightness. |
| `fly/start.rs` | Start: the app list, groups, search scoring and pins. |
| `fly/tiles.rs` | the quick settings tiles, sliders and the media card. |
| `fullscreen.rs` | getting out of the way of full screen windows. |
| `geometry.rs` | where the bar and its parts go: sides, floating mode, DPI scaling and widths. |
| `grouping.rs` | Which taskbar buttons windows share. One button per app, but a generic host process (Store apps in Application |
| `hist.rs` | Win+V without Explorer (#171): the bar listens to the clipboard and keeps the last texts copied; Win+V lists t |
| `icon_contrast.rs` | readable variants of tray and app icons |
| `island.rs` | the Dynamic Island, a pill (or a notch hanging from the top edge) in the middle of the top of the primary scre |
| `lang.rs` | the keyboard layout button |
| `launch.rs` | starting our other programs and media keys. |
| `link.rs` | Which network icon the bar shows: the connection in use, not just any adapter that happens to be connected. Pu |
| `notif.rs` | The notifications under the calendar (#126): Windows keeps them, UserNotificationListener reads and dismisses |
| `options.rs` | the settings files and use counters. |
| `paint.rs` | drawing the bar. |
| `pinmatch.rs` | Which pin a window belongs to: the rule that puts a window on a pinned button, kept apart from the Win32 code |
| `pins.rs` | pinned apps: load, pin, unpin, drop a file on the bar. |
| `placement.rs` | the work area and how windows fit around the bar. |
| `popups.rs` | the small flyout popup and the hover tooltips. |
| `power.rs` | the power button, its menus and the keys in front of the pins. |
| `preview_material.rs` | Per-pixel background for the two window preview popups. A normal DWM window, rather than a layered window, kee |
| `quick.rs` | the quick settings states and switches |
| `rem.rs` | Reminders of the calendar flyout: added for a day with "HH:MM text", kept in `%APPDATA%\topbar-reminders.txt` |
| `run.rs` | the keyboard hook and the Win-key shortcuts |
| `second.rs` | a bar on every other monitor (#124), like Windows 11's: Start, the same pins and windows, the clock, and the t |
| `settings.rs` | the bar's settings window (the gear, "Bar settings" in the bar's right-click menu): sections on the left, the |
| `shot.rs` | PrtSc screenshots without Explorer |
| `slider.rs` | The quick-panel sliders' arithmetic, on its own so the rules can be tested without Windows. / The brightness a |
| `snap.rs` | snapping, sticking and tiling windows. |
| `snip.rs` | which capture hotkey the bar takes for itself |
| `status.rs` | volume, battery, network and other status readings |
| `switcher.rs` | the Alt+Tab grid. |
| `taskbar.rs` | hiding the stock Windows taskbar and bringing it back. |
| `thumbs.rs` | window cards with live DWM previews: the Alt+Tab grid and the previews above an app button (#92). |
| `tray.rs` | the tray host and its icons |
| `tray_icon.rs` | The rule for a tray icon update (NIF_ICON), kept free of Windows types so it can be tested on any host. |
| `widgets.rs` | widgets: the built-in processor and memory ones (#205) and the mods'. The `widget` blocks of the mods run in r |
| `wmi.rs` | WMI over COM: what used to be a PowerShell `Get-CimInstance` (~0.5 s and a new process per call). / Connects t |
| `workarea.rs` | The strip the bar reserves on a monitor: pure geometry, kept apart from the Win32 code so it also compiles and |
