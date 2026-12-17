# Contributing to WinRust

Thank you for your interest in improving WinRust. Bug reports, focused fixes, thoughtful feature proposals, and translations are welcome.

## Before you start

- For a bug or feature request, [open an issue](https://github.com/Lemxy/WinRust/issues/new) first. For larger changes, discuss the approach before starting implementation.
- Keep each pull request focused on one fix or one feature. Pull requests that combine unrelated changes are difficult to review and may be closed.
- Please do not include unrelated formatting changes or generated build output.

## Reporting a bug

Include enough detail for someone else to reproduce the problem:

- Your Windows version and which WinRust plugins are installed.
- The steps that lead to the issue and what you expected to happen.
- Any relevant error messages or screenshots.
- If the installer is involved, the end of `%ProgramData%\plugin-launcher\install.log`.

Issues and discussion in English or Russian are welcome.

## Development setup

WinRust is developed for Windows x64 and requires stable Rust 1.85 or later with the MSVC toolchain. The root `Cargo.toml` defines the main workspace. `plugins/rust-search` and `plugins/chrome-rs` are separate Cargo projects because they use a different panic strategy.

From the repository root, build the plugins and installer with:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```

This produces `target\release\plugin-launcher.exe`. Close any running `plugin-launcher.exe` before rebuilding.

## Tests

Run the workspace tests from the repository root:

```powershell
cargo test --workspace
```

`plugins/rust-search` is outside the root workspace, so test it separately:

```powershell
cargo test --manifest-path plugins\rust-search\Cargo.toml
```

These are the test commands used by CI. If your change affects behavior that is not covered by automated tests, describe the manual checks you performed in your pull request.

## Windows and system changes

Some WinRust components can change Windows services, registry settings, the taskbar, or the Explorer shell. Test changes to installation, updates, rollback, or system integration in a disposable Windows VM or a spare test machine—not on a system you rely on every day.

When changing Windows settings, preserve the original values and restore them during uninstall or rollback. Keep the installation and restoration paths consistent, and explain any user-visible or system-level effects in the pull request.

## Adding a plugin

The documented integration steps are:

1. Add a crate under `plugins/<name>` and register it in the root `Cargo.toml` workspace members.
2. Add the executable to `payload.txt`.
3. Add `src/install/<name>.rs` with the installation and uninstallation logic, and register the module in `src/install/mod.rs`.
4. Add the plugin to the `PLUGINS` table in `src/main.rs`.

Save any existing Windows values before changing them so they can be restored when the plugin is removed.

## Translations

User-facing translations use the `t!` and `tf!` macros in `common/`. A new language needs to be added to the language definitions and supplied for every text; languages without a translation fall back to English.

## Pull requests

Before opening a pull request:

- Make sure the change addresses the issue or proposal and stays within its scope.
- Build the project and run the applicable tests listed above.
- Summarize the change, link the related issue, and list the tests or manual checks you performed.
- Call out compatibility concerns, user-visible changes, and any changes to Windows settings or installation behavior.
- For UI or visual changes, include a screenshot, GIF, or short demo video in the pull request description.

Pull requests are built and tested by GitHub Actions on Windows. The project is licensed under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option.