# Architecture

WinRust is one installer (`plugin-launcher.exe`, shipped as `WinRust.exe`) and a set of independent programs ("plugins") that replace
parts of Windows. Each program is its own exe; none of them links to another. They talk through files, named pipes and the registry.

## Pieces

| Piece | Where | Role |
|---|---|---|
| Installer | `src/` | Window (`ui.rs`, `ui/`), command line (`cli.rs`), self update (`update/`), the `PLUGINS` table (`main.rs`). Needs admin. |
| Install code | `src/install/` | Per plugin: what it changes in Windows and how that is undone. See `src/install/AGENTS.md`. |
| Shared crate | `common/` | `winrust-common`: translations, style, registry, services, MFT, change journal format. See `common/AGENTS.md`. |
| Programs | `plugins/*`, `ReShell/` | The exes that run on the user's machine. |
| Glass UI | `vendor/rust-glass` | Renderer for the macOS-style look (used by topbar and oxid-settings). Own project, not in the workspace. |
| Signing tool | `tools/winrust-sign` | Signs the update manifest and the lists of checked mods, and checks a signature. |
| Mods | `mods/` | Scripts for rust-search (`.rhai`, `.txt`) plus the two signed lists of reviewed ones (the owner's `verified.txt`, the moderators' `checked.txt`). |

## The plugins

| Plugin (`PLUGINS` name) | Exe | What it is |
|---|---|---|
| `rust-search` | `rs.exe`, `rs-launcher.exe` | NTFS file search service (reads the MFT, follows the USN journal, answers over a named pipe) and the Alt+Space launcher. Own project: `plugins/rust-search/AGENTS.md`. |
| `rtaskmgr-win32` | `Task manager.exe` | Task manager; installed as an IFEO Debugger for `taskmgr.exe`. Ships `rs-du.exe` and `debloat.exe` (for optional Speed page actions, not run automatically) next to it. |
| `topbar` | `topbar.exe`, `reshell.exe` | The taskbar replacement and its hotkey helper. `plugins/topbar/AGENTS.md`. |
| `rust-explorer` | `rust-explorer.exe`, `rs-shell.exe` | File manager, desktop and shell replacement. `plugins/rust-explorer/AGENTS.md`. |
| `rust-explorer-app` | `rust-explorer.exe` | The same file manager without replacing Explorer. |
| `wiztree` | `wiztree.exe` | Disk usage treemap from the NTFS MFT, or a directory walk on ReFS and other file systems (`common::mft`). |
| `photoview` | `photoview.exe` | Image viewer (WIC). |
| `rust-settings` | `rust-settings.exe`, `rs-wallpaper.exe` | Settings app. `plugins/rust-settings/AGENTS.md`. `rs-wallpaper.exe` plays video wallpapers behind the desktop icons; the two talk through `%APPDATA%\WinRust\wallpaper.txt` (`common/src/live_wallpaper.rs`). |
| `rust-shortcuts` | `rust-shortcuts.exe` | Keyboard shortcut settings UI backed by `%APPDATA%\WinRust\shortcuts.txt` (`common/src/shortcuts.rs`). See `docs/agents/shortcuts.md`. |
| `wintools` | `wintools.exe` | Notepad, calculator, registry editor, event viewer and other small tools. `plugins/wintools/AGENTS.md`. |
| `debloat`, `purge` | `debloat.exe`, `purge.exe` | Turn off / remove Windows junk. `purge` has no undo. |
| (no entry) | `oxid-settings.exe` | Settings dock for the glass style, installed with topbar. |
| (no entry) | `rusty-lyrics.exe` | Synced Spotify lyrics over the bar, installed with topbar, off until the user switches it on. `plugins/rusty-lyrics/README.md`. |

## How the pieces connect

1. `payload.txt` lists the exes. `build.rs` embeds them into the installer; `scripts\build-plugins.ps1` copies them to `payload\`.
2. `install_plugin(i)` (in `src/install/mod.rs`) unpacks the needed exes into a temporary admin-only folder, runs the plugin's
   install function, then deletes the folder. Only a cargo `target\release` build reads a `payload\` folder in the repository (two levels up); a `payload\` folder next to the installer is ignored.
3. Every system change goes through the journal (`src/install/journal.rs`, format in `common/src/journal.rs`): the old value is
   written to `%ProgramFiles%\WinRust\journal\<plugin>.txt` first, and uninstall replays it. Failed first installs roll back at once.
4. Updates: a SYSTEM scheduled task runs `WinRust.exe autoupdate watch` every hour (one check, then it exits). It reads the signed manifest of the latest GitHub release,
   downloads only changed exes, and swaps each in by renaming the running one to `.old` (`src/update/`). The signing public key
   is `update-key.pub`.
5. Programs find each other by path (`targets()` in `src/update/mod.rs` lists where each exe lives), by `winrust-common` helpers
   (`launch`, `settings`, `style`) and by the settings under `%ProgramData%\WinRust` and `%APPDATA%\WinRust`.
6. Language and style are global: the language file is read by every program and a "style changed" window message makes them repaint.

## Disk scan limitations

`common::mft` has two read-only paths. NTFS reads the MFT through a raw volume handle and needs administrator rights; the directory walk
used for ReFS, FAT and exFAT uses documented Win32 directory APIs and works with the caller's normal permissions. Both paths share the
same `Rec` map and `totals` aggregation.

- NTFS MFT path: attribute lists are not followed. Extension records found in the MFT are merged into their base record, but data or
  names outside the read MFT range can be missed. Folder index sizes and a directory's own size are not counted; hard links share one
  MFT record and are counted once; reparse points are not followed; `$BadClus` (record 8) is excluded.
- Directory-walk path: hard links are counted per directory entry. ReFS block clones share blocks, so the sum of per-file
  `AllocationSize` can exceed physical usage. Sparse files report their logical size separately from allocation. Inaccessible folders
  are skipped with a warning (stderr in `rs-du`, the status line in `WinRust Disk`), reparse points (including normal files with
  cloud/WOF reparse attributes) are listed with zero size and not followed, paths past 32767 UTF-16 code units are not traversed, and
  a directory's own size is zero.
- `rs-du` keeps warnings on stderr so `--json` on stdout stays valid. `WinRust Disk` shows the first scan issue and the number of
  additional issues in its status line. The same limitations are listed in `plugins/rs-du/README.md`.

## Where to start for common tasks

- Change what a plugin does in Windows: its file in `src/install/`.
- Change how a program looks or behaves: its crate under `plugins/`.
- Add text the user sees: `t!`/`tf!` (see `common/AGENTS.md`).
- Add a configurable shortcut: `docs/agents/shortcuts.md`.
- Add a plugin: the checklist in the root `AGENTS.md`.
- Module size and layout rules: `docs/adr/0001-module-size-and-structure.md`.
