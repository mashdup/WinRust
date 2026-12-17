# WinRust: notes for coding agents

`plugin-launcher.exe` installs and removes plugins that replace parts of Windows. User docs: `README.md`, plans: `ROADMAP.md`.

## Check every change

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1            # clippy (warnings are errors) + tests, all three projects
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -p topbar  # one workspace package
powershell -ExecutionPolicy Bypass -File scripts\shot-window.ps1 rust-settings out.png   # look at a window
```

- Do **not** run `cargo fmt` expecting anything: the code is hand-formatted and `rustfmt.toml` disables it. Match the lines around yours.
- `cargo test` alone tests only the installer's test targets. Use `--workspace`, or `check.ps1`.
- The installer has `test = false` (its manifest demands admin). A testable installer module gets its own `[[test]]` in `Cargo.toml`.
- In unit tests texts are always Russian: use `lang!()` / `en!()` there, not `lang()`.
- One chrome-rs HTTP test (`cookies_redirects_and_methods_over_http`) fails now and then; rerun before blaming your change.

## Never without a person asking

These change the live system: `plugin-launcher install | uninstall | update | rollback`, `scripts\update-plugin.ps1`, starting `topbar`
(hides the taskbar), `rs` (replaces Windows Search) or `rust-explorer --desktop`. Do not bypass UAC.

To see what installing a plugin touches, read the source: `scripts\install-touches.ps1 topbar`, or `plugin-launcher install topbar --dry-run --json`
for the component list. Before changing system state in `src/install/`, save the old value so that uninstall restores it.

If your shell runs inside a packaged (MSIX) app, its HKCU writes and reads go to a private copy of the registry, not the real one.

## Map

| Path | What |
|---|---|
| `src/main.rs` | the `PLUGINS` table and shared state |
| `src/install/` | what each plugin changes and how it is undone, a file per plugin |
| `src/cli.rs`, `src/ui.rs`, `src/update/` | command line, window, self update |
| `common/` | `winrust-common`: `t!`/`tf!` translations, style, registry, services, processes, MFT. Look here before writing a helper |
| `plugins/topbar/`, `plugins/rust-explorer/` | the two biggest programs, each has its own `AGENTS.md` |
| `plugins/*`, `ReShell/` | the other programs |
| `payload.txt` | the only list of embedded exes |

One Cargo workspace (`target\`), except `plugins/rust-search` and `plugins/chrome-rs`: they need `panic = "unwind"`.

Full build: `scripts\build-all.ps1`. A new plugin needs: a crate in `plugins/` and in `members`, a line in `payload.txt`, a file in
`src/install/`, an entry in `PLUGINS`.

## Code shape

- A large program is `main.rs` (types, shared state, entry point) plus modules by feature that start with `use super::*;`.
  Put a new function in the module of its feature, not in `main.rs`. State used by one module lives in that module.
- A long `match` arm of a window procedure or painter becomes its own function (`handlers.rs`, `pages.rs`).
- Keep logic that needs no Windows call in small pure modules with tests (see `plugins/topbar/src/pinmatch.rs`, `fit.rs`).
- User-visible texts go through `t!` / `tf!`.
- `README*.md` and `ROADMAP*.md` exist in several languages: change them together.
