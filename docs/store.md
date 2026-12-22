# WinRust Store

A store where people submit projects they host on GitHub. WinRust keeps no project data: each project carries its own manifest, media and downloads in its repository. WinRust keeps only an index of approved projects and their file hashes.

Status: the foundation (this document, `winrust-common::store`, the CI validator and the first store/issue windows) is in review on PR #1402. Tasks below are ticked when the code is written and checked; the "merged" rule applies once the PR lands.

## Concept

- A project is a GitHub repository with a `winrust.toml` at its root, plus whatever media and downloads it wants to ship. WinRust never hosts or mirrors any of it.
- The WinRust repository holds two small files: `store/index.txt` (approved projects) and `store/deny.txt` (blocked commit/hash pairs). Nothing else.
- Approval is pinned to a commit and a SHA-256 hash. A project that changes after review is not the approved project any more: the pin fails and the install is refused.
- Installs go to `%LOCALAPPDATA%\WinRust\store\<name>`, per user, never elevated.

## Manifest (`winrust.toml`)

Parsed by `winrust_common::store::Manifest::parse`, checked by `validate` and by `scripts/check-store-manifest.py` in CI. Unknown keys are ignored.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `name` | string | yes | Display name and install folder name. At most 64 characters. |
| `description` | string | yes | One line shown on the card. At most 280 characters. |
| `category` | string | yes | One of `Apps`, `Themes`, `Wallpapers`, `Mods`, `Tools`, `Games`, `Fun`, `Productivity`. |
| `version` | string | yes | The project's own version string. |
| `download` | string | yes | `https://` URL of the release archive. |
| `sha256` | string | yes | 64 hex characters: the hash of the file at `download`. |
| `icon` | string | yes | Path to the icon inside the repository. |
| `screenshots` | array | no | Paths to screenshots inside the repository. |
| `video` | string | no | `https://` URL of a demo video. |
| `permissions` | array | no | Claimed permissions. For `.exe` apps these are claims only, not enforcement. |

A sample lives at `docs/examples/winrust.toml`.

## Index (`store/index.txt`)

One approved project per line, `|`-separated, `#` comments and blank lines skipped:

```
file | commit | sha256 | name | category | author | repo
```

`file` is the download's file name, `commit` the reviewed commit, `sha256` the pinned hash, `repo` the `owner/name` GitHub repository. `parse_index` and `write_index` round-trip it; `pin_matches` checks a manifest against an entry (commit, hash, and file name).

## Deny list (`store/deny.txt`)

One blocked pair per line: `commit sha256` or `commit | sha256`. `parse_deny_list` reads it, `is_blocked` checks a commit and hash, `fetch_deny_list` pulls the remote copy (`mods::DENY_LIST`) on install.

## Submission, review and index flow

1. The author puts `winrust.toml` at the root of their repository and opens a submission issue (pre-filled by `issue_url` + `submission_body`) or a pull request (pre-filled by `compare_url`).
2. CI runs `scripts/check-store-manifest.py` on every `winrust.toml` in the pull request (`.github/workflows/store-manifest.yml`). A manifest that fails validation fails the workflow.
3. A moderator reads the repository at a specific commit, checks the manifest and the media, and adds a line to `store/index.txt` pinning that commit and hash.
4. The store window reads `store/index.txt` (`mods::store_apps_catalog`) and lists what is approved.
5. Installing (`store::install_project`):
   - fetch `winrust.toml` from the repository at the pinned commit and validate it;
   - `pin_matches`: the commit, the hash and the file name must match the index entry;
   - `is_blocked`: the commit and hash must not be on the deny list;
   - download the archive, check its SHA-256 against the manifest;
   - extract a zip (`extract_zip`, which refuses path traversal) or write a single file under a name stripped of directories (`download_file_name`);
   - write `winrust.toml` into the folder as the installed marker.
6. Removing (`remove_project`) deletes the per-user folder.

## Security model

- **Pin everything.** Approval is a commit plus a hash. A later commit, a re-uploaded asset or a swapped image is a different, unapproved thing.
- **No elevation.** Installs are per user under `%LOCALAPPDATA%`; the store never asks for admin and never writes under Program Files.
- **Folder names are checked.** `safe_project_name` allows only ASCII letters, digits, space, `.`, `_` and `-`, and rejects empty, `.` and `..`. `install_dir` returns `None` for anything else, so a hostile index entry cannot escape the store folder, and `remove_project` refuses it too.
- **Download file names are stripped.** `download_file_name` keeps only the last path segment's file name, falling back to `app.bin`.
- **Archives are checked twice.** The SHA-256 is verified before anything is extracted, and `extract_zip` uses `enclosed_name` so an entry cannot write outside the install folder.
- **Browsers open URLs, not a shell.** `open_in_browser` goes through `launch::url`, which only accepts `http`, `https` and `mailto` and hands the target to the shell without `cmd /c` parsing.
- **"Reviewed" is not a safety guarantee.** It means a moderator looked at that commit. Permissions are claims only for `.exe` apps.
- **The deny list is remote and refreshable.** A bad commit can be blocked without shipping a new WinRust build.

## Issue tool

- Entry points: the search card rows (`issue`, `report`, `баг`, `ошибка`, `проблема`) and a "Report an issue" link in the mod store footer and the app store footer.
- `issue_win.rs` collects a type (Bug, Idea, Question, Security), a title and a description.
- Security opens the private advisory page (`advisory_url`), never a public issue.
- Everything else opens a pre-filled GitHub issue (`issue_url` + `issue_tool_body`, which adds the WinRust version and Windows build, and an optional logs block).
- WinRust never posts for the user: the browser opens the form and the user submits it.

## Phased rollout and UI rules

- Phases 0-3 (spec, manifest, index, submission helpers) are library work in `winrust-common`.
- Phase 4 adds the issue tool; Phase 5 the store window for programs; Phase 6 themes and wallpapers; Phase 7 the review bot; Phase 8 polish.
- UI must match WinRust themes and styles: reuse the `store_win.rs` look (accent, borders, fonts, icon font, square/light settings, touch and wheel scroll).
- Every user-visible text goes through `t!` / `tf!` with all 12 languages.
- Never install store apps as administrator.

## Task list

Mark a task with `[x]` only after its code is written, checked and merged.

### Phase 0 - Spec

- [x] Write the store concept and winrust.toml spec (`docs/store.md`).
- [x] Define the manifest fields and their meaning.
- [x] Define the submission, review and index flow.
- [x] Define the security model.
- [x] Define the issue tool.
- [x] Define the phased rollout and UI rules.

### Phase 1 - Manifest (common crate)

- [x] Add a `store` module to `winrust-common`.
- [x] Define `Manifest` struct with all fields.
- [x] Parse `winrust.toml` into `Manifest`.
- [x] Validate required fields and formats (name, category, version, download URL, sha256 hex, icon path, screenshots).
- [x] Add unit tests for parsing and validation.
- [x] Export the module from `lib.rs`.

### Phase 2 - Index format (common crate)

- [x] Define `IndexEntry` struct (file, commit, sha256, name, category, author).
- [x] Parse the index file.
- [x] Write the index file.
- [x] Hash-pinning helper: check that a manifest matches an index entry (commit + sha256).
- [x] Deny list: load a list of blocked commits/hashes and check against it.
- [x] Unit tests.

### Phase 3 - Submission helper (common crate)

- [x] Build a pre-filled GitHub issue URL from a repo link and manifest.
- [x] Build a pre-filled GitHub pull request URL.
- [x] Open the URL in the default browser.
- [x] Unit tests for URL building.

### Phase 4 - Issue tool

- [ ] Add an "Issue" entry point in the topbar fly menu. (Search card rows and both store footers are wired; the topbar menu is not.)
- [x] Dialog: pick type (Bug, Idea, Question, Security).
- [x] Collect title and description.
- [x] Add WinRust version and Windows version (common helpers).
- [ ] Preview logs before adding them. (`issue_tool_body` accepts a logs block; no UI collects or previews logs yet.)
- [x] Security opens the private advisory page (common helper + URL).
- [x] Open the pre-filled GitHub issue in the browser (common helper + mod-store Report link).
- [x] Tests for the URL builder used by the tool.

### Phase 5 - Store UI for programs

- [x] New store window (reuse mod store style: chrome, cards, search, tabs) — apps_win, empty state + index count.
- [x] Report button wired to a pre-filled issue (issue tool + mod store footer).
- [x] Project card: name, author, category, Reviewed badge, Install/Remove (install flow: fetch manifest, pin check, deny list, download + sha256 verify, extract per user).
- [ ] Detail view: screenshots, video, full description, permissions, Report button.
- [x] Install per user, outside the elevated installer (install_dir/is_installed helpers).
- [x] Remove.
- [ ] Updates tab with what changed and rollback.
- [ ] Collections: install a set in one go.
- [x] Author pages (author_url helper).
- [ ] Monthly spotlight.

### Phase 6 - Themes and wallpapers first

- [x] Wallpaper apply helper (winrust_common::wallpaper::set).
- [ ] Theme category in the store.
- [ ] Wallpaper category in the store.
- [ ] Apply a theme pack.
- [ ] Apply a wallpaper pack.

### Phase 7 - Review bot and CI

- [x] CI workflow that checks a submitted manifest (`store-manifest.yml` + `scripts/check-store-manifest.py`).
- [ ] Bot posts pass/fail on the issue or PR.
- [ ] Moderator approval step.

### Phase 8 - Polish

- [x] Likes and comments via GitHub Discussions links (discussion_url helper).
- [x] "Try it" 10-minute run then remove (already in installer).
- [x] Remote deny list refresh (fetch_deny_list + DENY_LIST URL).
- [x] Documentation update in README.

## Notes

- UI must match WinRust themes and styles: reuse `store_win.rs` look (accent, borders, fonts, icon font, square/light settings, touch and wheel scroll).
- Never install store apps as administrator.
- Permissions are claims only for `.exe` apps.
- "Reviewed" is not a safety guarantee.
- Pin every approval to a commit and hash, including images.
