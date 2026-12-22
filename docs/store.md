# WinRust Store - task list

A store where people submit projects they host on GitHub. WinRust keeps no project data: each project carries its own manifest, media and downloads in its repository. WinRust keeps only an index of approved projects and their file hashes.

Mark a task with `[x]` only after its code is written, checked and merged.

## Phase 0 - Spec

- [x] Write the store concept and winrust.toml spec (`docs/store.md`).
- [x] Define the manifest fields and their meaning.
- [x] Define the submission, review and index flow.
- [x] Define the security model.
- [x] Define the issue tool.
- [x] Define the phased rollout and UI rules.

## Phase 1 - Manifest (common crate)

- [x] Add a `store` module to `winrust-common`.
- [x] Define `Manifest` struct with all fields.
- [x] Parse `winrust.toml` into `Manifest`.
- [x] Validate required fields and formats (name, category, version, download URL, sha256 hex, icon path, screenshots).
- [x] Add unit tests for parsing and validation.
- [x] Export the module from `lib.rs`.

## Phase 2 - Index format (common crate)

- [x] Define `IndexEntry` struct (file, commit, sha256, name, category, author).
- [x] Parse the index file.
- [x] Write the index file.
- [x] Hash-pinning helper: check that a manifest matches an index entry (commit + sha256).
- [x] Deny list: load a list of blocked commits/hashes and check against it.
- [x] Unit tests.

## Phase 3 - Submission helper (common crate)

- [x] Build a pre-filled GitHub issue URL from a repo link and manifest.
- [x] Build a pre-filled GitHub pull request URL.
- [x] Open the URL in the default browser.
- [x] Unit tests for URL building.

## Phase 4 - Issue tool on the taskbar

- [ ] Add an "Issue" entry point in the topbar fly menu / search card.
- [ ] Dialog: pick type (Bug, Idea, Question, Security).
- [ ] Collect title and description.
- [x] Add WinRust version and Windows version (common helpers).
- [ ] Preview logs before adding them.
- [x] Security opens the private advisory page (common helper + URL).
- [x] Open the pre-filled GitHub issue in the browser (common helper + mod-store Report link).
- [x] Tests for the URL builder used by the tool.

## Phase 5 - Store UI for programs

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
- [x] Report button wired to a pre-filled issue.

## Phase 6 - Themes and wallpapers first

- [x] Wallpaper apply helper (winrust_common::wallpaper::set).
- [ ] Theme category in the store.
- [ ] Wallpaper category in the store.
- [ ] Apply a theme pack.
- [ ] Apply a wallpaper pack.

## Phase 7 - Review bot and CI

- [x] CI workflow that checks a submitted manifest (`store-manifest.yml` + `scripts/check-store-manifest.py`).
- [ ] Bot posts pass/fail on the issue or PR.
- [ ] Moderator approval step.

## Phase 8 - Polish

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