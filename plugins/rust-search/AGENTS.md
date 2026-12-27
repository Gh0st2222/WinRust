# rust-search (`rs`)

An own Cargo project (not in the workspace): it needs `panic = "unwind"` so that service threads cannot take the process down.
It has its own `target\` and `Cargo.lock`. Test with `cargo test` in this folder or `scripts\check.ps1`.

Installing it **disables Windows Search** and blocks SearchHost. Do not run `rs --serve`, `rs --install` or `rs-launcher` unless a person asked.

## Two programs

- `rs.exe` (`src/main.rs` + `src/{index,links,ntfs,search,install}.rs`): `rs <term>` searches file names. `rs --serve` keeps the index in memory, follows the USN journal and
  answers queries over one named pipe per NTFS drive. `rs --install` makes the server a SYSTEM scheduled task. Index slot = MFT record number.
- `rs-launcher.exe` (`src/bin/rs-launcher/`): the Alt+Space search card, Run mode, the mod runtime and the mod store window, split into focused submodules (`main`, `state`, `lifecycle`, `launch`, `mods`, `hotkeys`, `input`, `wndproc`, `menu`, `purge`, `format`, `ime`, `render_purge`, `render`).

The client side of the pipe is in `common/src/search/`; topbar uses it too. rust-explorer searches one folder with `\u{2}folder\u{2}\u{2}text`
(`search/folder.rs`, answered by `search.rs::list_named`); the reply says whether it has all names. If not (an older
service, or the journal is not read up to its end), it walks the folder after that.

| File / folder under `src/` | What |
|---|---|
| `main.rs`, `index.rs` (`index/snapshot.rs`), `ntfs.rs`, `search.rs`, `install.rs` | `rs.exe` named-pipe server, compact MFT index, USN journal tailing, query engine, and scheduled-task install |
| `bin/rs-launcher/` | `rs-launcher.exe` UI, window procedure, input/IME, launch/mods/hotkeys, context menu, purge flow, and GDI/GDI+ rendering |
| `links.rs` | further names of hard linked files: read from the file table on the first scan (`common/src/mft_read.rs`), asked for again when the journal reports a change |
| `watch.rs` | breaks off a pipe client that sends no request or does not read its answer |
| `common.rs` | NTFS drive list and helpers shared by both programs |
| `quick.rs` | instant rows above file results: calculator, Windows tools and settings by name |
| `recent.rs` | search history |
| `run.rs`, `run/suggest.rs` | Run mode (Win+R through topbar), history, and suggestion ranking |
| `regsweep.rs` | registry traces of a deleted file: scan, back up to a `.reg`, then delete |
| `mods_rt.rs`, `mods_rt/{dispatch,pace}.rs` | the runtime: `every` / `at` timers, `on` events, hooks, search rows, and text expansion |
| `script.rs`, `script/{host,syntax,engine}.rs`, `script_host.rs` | the Rhai mod language, syntax preprocessor, sandboxed engine, and Win32 host bindings |
| `signed.rs` | checks `mods/verified.txt` (owner's key) and `mods/checked.txt` (moderators' key) against their `.sig` ("checked by a moderator") |
| `store_win.rs`, `store_win/{wnd,paint}.rs` | the mod store window, drawn by hand |
| `apps_win.rs`, `apps_win/paint.rs` | the WinRust app store window |
| `issue_win.rs` | in-app issue reporting dialog |

## Mods

`.rhai` mods run in a sandbox (`script.rs` and `script/{host,engine}.rs` decide what they may do); `.txt` mods (`common/src/mods.rs`) can run any command.
`mods/index.txt` must list every mod. Files in `mods/` are signed by the owner or a moderator only after review: do not edit `verified.*` or `checked.*`, run `scripts\sign-mods.ps1` or start the "sign mod" workflow.
