# rust-explorer

The file manager, Recycle Bin and desktop. `main.rs` holds types, shared state, the window procedure and `main`. Test with `scripts\check.ps1 -p rust-explorer`; look at it with `scripts\shot-window.ps1 rust-explorer out.png C:\Windows`.

| File under `src/` | What |
|---|---|
| `actions.rs` | open, new, rename, paste, properties and ZIP handling. |
| `appchooser.rs` | the "Choose an app" window of "Open with…" (#667): search field, every app that can open the file (Windows' handlers + Start menu programs), "Browse…" last. |
| `clipcue.rs` | the cue on files waiting on the clipboard (#681): cut = dimmed icon, copy = outline. |
| `desk_alpha.rs` | Unified Windows 11-style desktop compositor for rust-explorer --desktop. Replaces LWA_COLORKEY with 32-bit pre |
| `desk_icons.rs` | High-DPI desktop shell icon extraction (SHIL_LARGE / EXTRALARGE / JUMBO with GDI+ bicubic scaling) and translu |
| `desk_metrics.rs` | Desktop icon metrics: the icon size, the grid cell and the label font, in DIP. |
| `desktop.rs` | the desktop: icon options and its background menu. |
| `edits.rs` | the subclassed edit boxes. |
| `finding.rs` | search, folder sizes and network drives. |
| `handlers.rs` | the big arms of the window procedure |
| `jobs.rs` | Background file jobs, faster than the shell's: copying (several files at once on SSDs, unbuffered I/O for big |
| `listing.rs` | reading a folder into rows, sorting and grouping them. |
| `menu.rs` | WinRust menu drawing on top of native, keyboard-accessible popup menus. Desktop item menus reuse it without re |
| `menus.rs` | the context menus and "open terminal here". |
| `navigate.rs` | going to folders, the address bar, tabs and drive names. |
| `openwith.rs` | "Open with…" (#667): Windows' picker when Explorer is the shell, else our own list of the file type's programs (IAssocHandler) and "Choose another app…". |
| `pins.rs` | Rust Explorer's ordered Quick access list, independent of the Windows Shell's pins. / Compare paths that have |
| `places.rs` | wallpaper, the saved window place and where the desktop icons may go. |
| `power.rs` | The shut-down box behind Alt+F4 on the desktop (#189). Explorer shows one there, so our desktop shows its own: |
| `preview.rs` | A bigger picture next to the pointer while it rests on a picture or a video (#139), like QTTabBar. shortcut: a |
| `recycle.rs` | rust-explorer --bin: the Recycle Bin window. It reads the bin itself ($Recycle.Bin\<user SID>\$I* on every loc |
| `shellwin.rs` | Makes the file manager findable as a shell window, so `SHOpenFolderAndSelectItems` ("Show in folder" in browse |
| `startup.rs` | the command line and handing a folder to an open window. |
| `ui.rs` | the look of the window: tabs, toolbar, address pill, status line, the themed file list |
| `undo.rs` | Ctrl+Z: the undo stack for file operations made through this window (rename, new folder / file, recycle, paste). |
| `zipx.rs` | Our own ZIP: CRC-32, inflate, deflate (LZ77 + dynamic Huffman) and the container with ZIP64. No crates. shortc |
