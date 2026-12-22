//! The WinRust Store: manifests, the approved-project index, the deny list and submission helpers.
//!
//! WinRust keeps no project data. A project carries its own `winrust.toml`, media and downloads in its
//! repository; WinRust keeps only an index of approved projects and their file hashes.
use std::fmt::Write as _;

/// The categories a project can belong to.
pub const CATEGORIES: &[&str] = &[
    "Apps",
    "Themes",
    "Wallpapers",
    "Mods",
    "Tools",
    "Games",
    "Fun",
    "Productivity",
];

/// A project's manifest, read from `winrust.toml` in its repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub description: String,
    pub category: String,
    pub version: String,
    pub download: String,
    pub sha256: String,
    pub icon: String,
    pub screenshots: Vec<String>,
    pub video: Option<String>,
    pub permissions: Vec<String>,
}

impl Manifest {
    /// Parse a `winrust.toml` text into a `Manifest`. Unknown keys are ignored.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut m = Manifest {
            name: String::new(),
            description: String::new(),
            category: String::new(),
            version: String::new(),
            download: String::new(),
            sha256: String::new(),
            icon: String::new(),
            screenshots: Vec::new(),
            video: None,
            permissions: Vec::new(),
        };
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // array values may span one line only in this simple format
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("bad line: {line}"));
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "name" => m.name = parse_string(value)?,
                "description" => m.description = parse_string(value)?,
                "category" => m.category = parse_string(value)?,
                "version" => m.version = parse_string(value)?,
                "download" => m.download = parse_string(value)?,
                "sha256" => m.sha256 = parse_string(value)?,
                "icon" => m.icon = parse_string(value)?,
                "video" => m.video = Some(parse_string(value)?),
                "screenshots" => m.screenshots = parse_array(value)?,
                "permissions" => m.permissions = parse_array(value)?,
                _ => {}
            }
        }
        Ok(m)
    }

    /// Check that the manifest has the required fields and sane values.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("name is required".into());
        }
        if self.name.chars().count() > 64 {
            return Err("name is too long".into());
        }
        if self.description.trim().is_empty() {
            return Err("description is required".into());
        }
        if self.description.chars().count() > 280 {
            return Err("description is too long".into());
        }
        if !CATEGORIES.iter().any(|c| c.eq_ignore_ascii_case(&self.category)) {
            return Err(format!("unknown category: {}", self.category));
        }
        if self.version.trim().is_empty() {
            return Err("version is required".into());
        }
        if !self.download.starts_with("https://") {
            return Err("download must be an https URL".into());
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("sha256 must be 64 hex characters".into());
        }
        if self.icon.trim().is_empty() {
            return Err("icon is required".into());
        }
        for s in &self.screenshots {
            if s.trim().is_empty() {
                return Err("empty screenshot path".into());
            }
        }
        if let Some(v) = &self.video {
            if !v.starts_with("https://") {
                return Err("video must be an https URL".into());
            }
        }
        for p in &self.permissions {
            if p.trim().is_empty() {
                return Err("empty permission".into());
            }
        }
        Ok(())
    }
}

fn parse_string(value: &str) -> Result<String, String> {
    let v = value.trim();
    if !(v.starts_with('"') && v.ends_with('"') && v.len() >= 2) {
        return Err(format!("expected a quoted string, got: {v}"));
    }
    let inner = &v[1..v.len() - 1];
    Ok(unescape(inner))
}

fn parse_array(value: &str) -> Result<Vec<String>, String> {
    let v = value.trim();
    if !v.starts_with('[') || !v.ends_with(']') {
        return Err(format!("expected an array, got: {v}"));
    }
    let inner = v[1..v.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    // split on commas that are outside quotes
    let mut cur = String::new();
    let mut in_str = false;
    let mut esc = false;
    for ch in inner.chars() {
        if esc {
            cur.push(ch);
            esc = false;
            continue;
        }
        if ch == '\\' {
            cur.push(ch);
            esc = true;
            continue;
        }
        if ch == '"' {
            in_str = !in_str;
            cur.push(ch);
            continue;
        }
        if ch == ',' && !in_str {
            let s = cur.trim();
            if !s.is_empty() {
                out.push(parse_string(s)?);
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let s = cur.trim();
    if !s.is_empty() {
        out.push(parse_string(s)?);
    }
    Ok(out)
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// One row of the approved-project index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub file: String,
    pub commit: String,
    pub sha256: String,
    pub name: String,
    pub category: String,
    pub author: String,
    pub repo: String,
}

/// Parse the index file. Lines starting with `#` or blank are skipped.
/// Format: `file | commit | sha256 | name | category | author`
pub fn parse_index(text: &str) -> Vec<IndexEntry> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        if parts.len() < 6 {
            continue;
        }
        out.push(IndexEntry {
            file: parts[0].to_string(),
            commit: parts[1].to_string(),
            sha256: parts[2].to_string(),
            name: parts[3].to_string(),
            category: parts[4].to_string(),
            author: parts[5].to_string(),
            repo: parts.get(6).copied().unwrap_or("").to_string(),
        });
    }
    out
}

/// Write the index file.
pub fn write_index(entries: &[IndexEntry]) -> String {
    let mut s = String::from("# file | commit | sha256 | name | category | author | repo\n");
    for e in entries {
        let _ = writeln!(
            s,
            "{} | {} | {} | {} | {} | {} | {}",
            e.file, e.commit, e.sha256, e.name, e.category, e.author, e.repo
        );
    }
    s
}

/// True when a manifest's download hash matches the pinned index entry and commit.
pub fn pin_matches(manifest: &Manifest, entry: &IndexEntry, commit: &str) -> bool {
    entry.commit == commit
        && entry.sha256.eq_ignore_ascii_case(&manifest.sha256)
        && entry.file == manifest.download.rsplit('/').next().unwrap_or(&manifest.download)
}

/// A blocked entry: a (commit, sha256) pair that must never be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub commit: String,
    pub sha256: String,
}

/// Parse a deny list. Lines: `commit sha256` or `commit | sha256`.
pub fn parse_deny_list(text: &str) -> Vec<Blocked> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (c, h) = if line.contains('|') {
            let p: Vec<&str> = line.split('|').map(str::trim).collect();
            if p.len() < 2 {
                continue;
            }
            (p[0], p[1])
        } else {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 2 {
                continue;
            }
            (p[0], p[1])
        };
        out.push(Blocked {
            commit: c.to_string(),
            sha256: h.to_string(),
        });
    }
    out
}

/// Fetch a deny list from a URL and parse it. Returns an empty list on failure (network or parse).
pub fn fetch_deny_list(url: &str) -> Vec<Blocked> {
    match crate::mods::fetch(url) {
        Some(text) => parse_deny_list(&text),
        None => Vec::new(),
    }
}

/// True when the given commit/hash is on the deny list.
pub fn is_blocked(list: &[Blocked], commit: &str, sha256: &str) -> bool {
    list.iter()
        .any(|b| b.commit == commit && b.sha256.eq_ignore_ascii_case(sha256))
}

/// Build a pre-filled GitHub issue URL for submitting a project.
/// `repo` is like "owner/name". `kind` is "bug", "idea", "question" or "security".
pub fn issue_url(repo: &str, title: &str, body: &str) -> String {
    let mut s = format!("https://github.com/{repo}/issues/new?");
    let _ = write!(s, "title={}", url_encode(title));
    let _ = write!(s, "&body={}", url_encode(body));
    s
}

/// Build a pre-filled GitHub pull request URL for submitting a project.
pub fn compare_url(repo: &str, branch: &str) -> String {
    format!("https://github.com/{repo}/compare/main...{branch}?expand=1")
}

/// A small percent-encoder for query values (ASCII-safe).
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{:02X}", b);
            }
        }
    }
    out
}

/// True when `project` is safe to use as a folder name under `%LOCALAPPDATA%\WinRust\store`:
/// ASCII letters, digits, space, `.`, `_` and `-` only, not empty, not `.` or `..`.
pub fn safe_project_name(project: &str) -> bool {
    let n = project.trim();
    !n.is_empty()
        && n != "."
        && n != ".."
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
}

/// Per-user install folder for an approved project (never under Program Files).
/// Returns `None` for a name that is not safe to use as a folder name.
pub fn install_dir(project: &str) -> Option<std::path::PathBuf> {
    if !safe_project_name(project) {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    Some(base.join("WinRust").join("store").join(project.trim()))
}

/// True if a project is installed per user.
pub fn is_installed(project: &str) -> bool {
    install_dir(project).is_some_and(|d| d.join("winrust.toml").is_file())
}

/// Remove a project installed per user. Returns Ok even if the folder is already gone.
pub fn remove_project(project: &str) -> Result<(), String> {
    let Some(d) = install_dir(project) else {
        return Err("unsafe project name".into());
    };
    if d.exists() {
        std::fs::remove_dir_all(&d).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The file name a download URL writes to when it is not a zip: the last path segment,
/// with any directory part stripped, falling back to `app.bin`.
pub fn download_file_name(url: &str) -> String {
    let last = url.rsplit('/').next().unwrap_or("");
    std::path::Path::new(last)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .unwrap_or("app.bin")
        .to_string()
}

/// Fetch the raw manifest text from a repository at a pinned commit. None on failure.
pub fn fetch_manifest_text(repo: &str, commit: &str) -> Option<String> {
    if repo.trim().is_empty() || commit.trim().is_empty() {
        return None;
    }
    let url = format!("https://raw.githubusercontent.com/{repo}/{commit}/winrust.toml");
    let text = crate::mods::fetch(&url)?;
    let m = Manifest::parse(&text).ok()?;
    m.validate().ok()?;
    Some(text)
}

/// Fetch and validate a project's manifest from its repository at a pinned commit.
/// Returns None on network failure or invalid manifest.
pub fn fetch_manifest(repo: &str, commit: &str) -> Option<Manifest> {
    let m = fetch_manifest_text(repo, commit).and_then(|t| Manifest::parse(&t).ok())?;
    m.validate().ok()?;
    Some(m)
}

/// URL of an author's projects page (GitHub profile).
pub fn author_url(author: &str) -> String {
    format!("https://github.com/{author}")
}

/// Lower-case hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|x| format!("{x:02x}")).collect()
}

/// Download the bytes of an https URL (curl). None on failure.
pub fn download(url: &str) -> Option<Vec<u8>> {
    crate::mods::fetch_bytes(url)
}

/// Extract a zip archive's bytes into `dir` (creates it). Refuses path traversal.
pub fn extract_zip(data: &[u8], dir: &std::path::Path) -> Result<(), String> {
    use std::io::{Cursor, Read, Write};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = file.enclosed_name() else { continue; };
        let outpath = dir.join(rel);
        let is_dir = file.name().map(|n| n.ends_with('/')).unwrap_or(false);
        if is_dir {
            std::fs::create_dir_all(&outpath).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = outpath.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut outfile = std::fs::File::create(&outpath).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 8192];
        loop {
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 { break; }
            outfile.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Install an approved project per user: fetch manifest, check pin + deny list, download, verify sha256,
/// extract into install_dir, write winrust.toml. Returns the install dir.
pub fn install_project(entry: &IndexEntry) -> Result<std::path::PathBuf, String> {
    if entry.repo.trim().is_empty() {
        return Err("missing repo".into());
    }
    let manifest = fetch_manifest(&entry.repo, &entry.commit).ok_or_else(|| "could not fetch manifest".to_string())?;
    if !pin_matches(&manifest, entry, &entry.commit) {
        return Err("manifest does not match the pinned index entry".into());
    }
    let deny = fetch_deny_list(crate::mods::DENY_LIST);
    if is_blocked(&deny, &entry.commit, &manifest.sha256) {
        return Err("project is on the deny list".into());
    }
    let bytes = download(&manifest.download).ok_or_else(|| "download failed".to_string())?;
    if sha256_hex(&bytes).to_lowercase() != manifest.sha256.to_lowercase() {
        return Err("download hash does not match the manifest".into());
    }
    let dir = install_dir(&entry.name).ok_or_else(|| "unsafe project name".to_string())?;
    let _ = remove_project(&entry.name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if bytes.starts_with(b"PK") {
        extract_zip(&bytes, &dir)?;
    } else {
        let fname = download_file_name(&manifest.download);
        std::fs::write(dir.join(fname), &bytes).map_err(|e| e.to_string())?;
    }
    if let Some(text) = fetch_manifest_text(&entry.repo, &entry.commit) {
        let _ = std::fs::write(dir.join("winrust.toml"), text);
    } else {
        // ensure is_installed marker exists
        let _ = std::fs::write(dir.join("winrust.toml"), "");
    }
    Ok(dir)
}

/// URL of a GitHub Discussion for likes/comments on a project.
pub fn discussion_url(repo: &str, number: u32) -> String {
    format!("https://github.com/{repo}/discussions/{number}")
}

/// Open a URL in the default browser. Returns true on success.
pub fn open_in_browser(url: &str) -> bool {
    crate::launch::url(url)
}

/// Build the body for the issue tool: type, description, version info, optional logs.
pub fn issue_tool_body(kind: &str, description: &str, version: &str, win_build: u32, logs: Option<&str>) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "Type: {kind}");
    let _ = writeln!(s);
    let _ = writeln!(s, "{description}");
    let _ = writeln!(s);
    let _ = writeln!(s, "---");
    let _ = writeln!(s, "WinRust: {version}");
    let _ = writeln!(s, "Windows build: {win_build}");
    if let Some(l) = logs {
        if !l.trim().is_empty() {
            let _ = writeln!(s);
            let _ = writeln!(s, "<details><summary>Logs</summary>");
            let _ = writeln!(s, "```text");
            let _ = writeln!(s, "{l}");
            let _ = writeln!(s, "```");
            let _ = writeln!(s, "</details>");
        }
    }
    s
}

/// Security reports go to the private advisory page, not a public issue.
pub fn advisory_url(repo: &str) -> String {
    format!("https://github.com/{repo}/security/advisories/new")
}

/// Build the body text for a project submission issue.
pub fn submission_body(manifest: &Manifest, repo_link: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "## Submission");
    let _ = writeln!(s, "Repository: {repo_link}");
    let _ = writeln!(s);
    let _ = writeln!(s, "### Manifest");
    let _ = writeln!(s, "```toml");
    let _ = writeln!(s, "name = \"{}\"", manifest.name);
    let _ = writeln!(s, "description = \"{}\"", manifest.description);
    let _ = writeln!(s, "category = \"{}\"", manifest.category);
    let _ = writeln!(s, "version = \"{}\"", manifest.version);
    let _ = writeln!(s, "download = \"{}\"", manifest.download);
    let _ = writeln!(s, "sha256 = \"{}\"", manifest.sha256);
    let _ = writeln!(s, "icon = \"{}\"", manifest.icon);
    if !manifest.screenshots.is_empty() {
        let _ = writeln!(s, "screenshots = {:?}", manifest.screenshots);
    }
    if let Some(v) = &manifest.video {
        let _ = writeln!(s, "video = \"{v}\"");
    }
    if !manifest.permissions.is_empty() {
        let _ = writeln!(s, "permissions = {:?}", manifest.permissions);
    }
    let _ = writeln!(s, "```");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
name = "Deskpet"
description = "A small cat that lives on your taskbar"
category = "Fun"
version = "1.2.0"
download = "https://github.com/user/deskpet/releases/download/v1.2.0/deskpet.zip"
sha256 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
icon = "store/icon.png"
screenshots = ["store/1.png", "store/2.png"]
video = "https://youtu.be/abc"
permissions = ["network"]
"#;

    #[test]
    fn parse_manifest() {
        let m = Manifest::parse(SAMPLE).unwrap();
        assert_eq!(m.name, "Deskpet");
        assert_eq!(m.category, "Fun");
        assert_eq!(m.screenshots, vec!["store/1.png", "store/2.png"]);
        assert_eq!(m.permissions, vec!["network"]);
        assert_eq!(m.video.as_deref(), Some("https://youtu.be/abc"));
    }

    #[test]
    fn validate_manifest() {
        let m = Manifest::parse(SAMPLE).unwrap();
        assert!(m.validate().is_ok());
        let mut bad = m.clone();
        bad.sha256 = "zzz".into();
        assert!(bad.validate().is_err());
        let mut bad2 = m.clone();
        bad2.category = "Nope".into();
        assert!(bad2.validate().is_err());
    }

    #[test]
    fn parse_index_roundtrip() {
        let idx = "deskpet.zip | abc123 | aaaa | Deskpet | Fun | user | user/deskpet\n";
        let v = parse_index(idx);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Deskpet");
        assert_eq!(v[0].repo, "user/deskpet");
        let out = write_index(&v);
        assert!(out.contains("Deskpet"));
        assert!(out.contains("user/deskpet"));
    }

    #[test]
    fn parse_index_accepts_missing_repo() {
        let idx = "deskpet.zip | abc123 | aaaa | Deskpet | Fun | user\n";
        let v = parse_index(idx);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].repo, "");
    }

    #[test]
    fn deny_list() {
        let t = "abc123 aaaa\n";
        let l = parse_deny_list(t);
        assert!(is_blocked(&l, "abc123", "aaaa"));
        assert!(!is_blocked(&l, "abc123", "bbbb"));
    }

    #[test]
    fn url_encode_and_issue() {
        let u = issue_url("o/r", "hi there", "line1\nline2");
        assert!(u.starts_with("https://github.com/o/r/issues/new?"));
        assert!(u.contains("title=hi+there"));
    }

    #[test]
    fn issue_tool_body_includes_versions() {
        let b = issue_tool_body("Bug", "it broke", "0.8.8", 22000, Some("log line"));
        assert!(b.contains("Type: Bug"));
        assert!(b.contains("WinRust: 0.8.8"));
        assert!(b.contains("Windows build: 22000"));
        assert!(b.contains("log line"));
    }

    #[test]
    fn fetch_manifest_rejects_empty_inputs() {
        assert!(fetch_manifest("", "c1").is_none());
        assert!(fetch_manifest("user/repo", "").is_none());
    }

    #[test]
    fn advisory_url_is_private() {
        assert_eq!(advisory_url("o/r"), "https://github.com/o/r/security/advisories/new");
    }

    #[test]
    fn project_names_cannot_escape_the_store_folder() {
        for bad in ["", "   ", ".", "..", "../evil", "a/b", "a\\b", "C:evil", "a:b", "a\0b"] {
            assert!(!safe_project_name(bad), "accepted {bad:?}");
            assert!(install_dir(bad).is_none(), "install_dir accepted {bad:?}");
            assert!(remove_project(bad).is_err(), "remove_project accepted {bad:?}");
        }
        for good in ["Deskpet", "my app", "app_v2", "app-2.0"] {
            assert!(safe_project_name(good), "rejected {good:?}");
            assert!(install_dir(good).is_some());
        }
    }

    #[test]
    fn download_file_name_strips_directories() {
        assert_eq!(download_file_name("https://host/app.zip"), "app.zip");
        assert_eq!(download_file_name("https://host/"), "app.bin");
        assert_eq!(download_file_name("https://host/.."), "app.bin");
        assert_eq!(download_file_name("https://host/dir/"), "app.bin");
        let n = download_file_name("https://host/..\\..\\evil.exe");
        assert!(!n.contains('/') && !n.contains('\\'), "kept a path separator: {n:?}");
    }

    #[test]
    fn pin_matches_works() {
        let m = Manifest::parse(SAMPLE).unwrap();
        let e = IndexEntry {
            file: "deskpet.zip".into(),
            commit: "c1".into(),
            sha256: m.sha256.clone(),
            name: m.name.clone(),
            category: m.category.clone(),
            author: "user".into(),
            repo: "user/deskpet".into(),
        };
        assert!(pin_matches(&m, &e, "c1"));
        assert!(!pin_matches(&m, &e, "c2"));
    }
}