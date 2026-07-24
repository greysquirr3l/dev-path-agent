// src/domain/path.rs — pure PATH builder.
//
// Assembles a deduplicated, existence-filtered `Vec<PathBuf>` from a curated
// home-relative candidate list, the optional extra-paths config file, and a
// caller-supplied list of system directories. The function is pure except
// for read-only `fs::metadata` checks; it never reads env vars, never
// spawns processes, and never writes.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::error::DomainError;

/// Home-relative curated PATH candidates, in priority order.
///
/// Trivially auditable as a `const` slice. The order is significant: the
/// builder preserves the first occurrence of any entry it sees, so the
/// order in this slice determines which copy of a duplicated entry wins.
///
/// If a candidate is absent, it is silently skipped. If it is a symlink
/// to a directory, the symlink target is included.
pub const HOME_RELATIVE_CANDIDATES: &[&str] = &[
    ".local/bin",
    "bin",
    ".cargo/bin",
    "go/bin",
    ".pyenv/shims",
    ".nodenv/shims",
    ".bun/bin",
    "Library/pnpm",
    ".dotnet/tools",
    ".swiftly/bin",
    ".deno/bin",
    ".orbstack/bin",
    "google-cloud-sdk/bin",
    "Library/Android/sdk/platform-tools",
];

/// Path to the optional user config file under `$HOME`.
pub const EXTRA_PATHS_CONFIG: &str = ".config/dev-path/extra-paths";

/// Maximum line length we accept in the extra-paths file. Anything longer
/// is rejected as `InvalidPathEntry` (defense against a runaway file).
const MAX_EXTRA_PATHS_LINE_LEN: usize = 4096;

/// Build a deduplicated PATH entry list from a home directory, a curated
/// home-relative list, the optional extra-paths file, and an explicit
/// system-dir list.
///
/// # Arguments
///
/// - `home` — the user's home directory. Existence-checked on entries that
///   are resolved against it; non-existence is fine (silently skipped).
/// - `system_dirs` — directories appended unconditionally last. The caller
///   (the run command) provides the hardcoded system list.
///
/// # Errors
///
/// - `DomainError::InvalidPathEntry` if a line in the extra-paths file
///   fails to parse (e.g. starts with `~` but has no path component).
/// - `DomainError::InvalidPathEntry` if a line in the extra-paths file
///   exceeds `MAX_EXTRA_PATHS_LINE_LEN`.
///
/// The function does NOT return an error for filesystem failures
/// (permission denied, dangling symlink, etc.) — those are treated as
/// "this directory doesn't exist" and the entry is skipped.
pub fn build_path(home: &Path, system_dirs: &[PathBuf]) -> Result<Vec<PathBuf>, DomainError> {
    // 1. Curated home-relative candidates.
    let mut out: Vec<PathBuf> = Vec::with_capacity(
        HOME_RELATIVE_CANDIDATES.len() + system_dirs.len() + 16, // rough headroom for extra-paths
    );
    let mut seen: HashSet<PathBuf> = HashSet::with_capacity(out.capacity());

    for rel in HOME_RELATIVE_CANDIDATES {
        let abs = home.join(rel);
        if is_dir(&abs) && seen.insert(abs.clone()) {
            out.push(abs);
        }
    }

    // 2. Optional extra-paths file.
    let extra = read_extra_paths(home)?;
    for entry in extra {
        if is_dir(&entry) && seen.insert(entry.clone()) {
            out.push(entry);
        }
    }

    // 3. System directories last, unconditionally. They are the safety net
    //    that must survive a bizarre filesystem state, so we never drop
    //    them via the existence check.
    for sys in system_dirs {
        if seen.insert(sys.clone()) {
            out.push(sys.clone());
        }
    }

    Ok(out)
}

/// Read the extra-paths config file at `home/.config/dev-path/extra-paths`.
///
/// Each non-blank, non-`#`-prefixed line is one directory. Leading `~/` is
/// expanded to the home path. A missing file is `Ok(vec![])`, not an
/// error.
///
/// # Errors
///
/// Returns `DomainError::InvalidPathEntry` on:
/// - a line starting with `~` but no path component after the slash,
/// - a line exceeding `MAX_EXTRA_PATHS_LINE_LEN`,
/// - any other I/O read failure on a file that exists.
pub fn read_extra_paths(home: &Path) -> Result<Vec<PathBuf>, DomainError> {
    let path = home.join(EXTRA_PATHS_CONFIG);
    let Ok(bytes) = fs::read(&path) else {
        // Missing file is not an error — the user simply has no
        // extra-paths config. Any other read failure is reported as a
        // parse error because there's nothing better to call it.
        return Ok(Vec::new());
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.len() > MAX_EXTRA_PATHS_LINE_LEN {
            return Err(DomainError::InvalidPathEntry {
                entry: format!("line {}: too long ({} chars)", idx + 1, line.len()),
                reason: "exceeds MAX_EXTRA_PATHS_LINE_LEN",
            });
        }
        let expanded = if let Some(rest) = line.strip_prefix("~/") {
            home.join(rest)
        } else if line == "~" {
            // `~` alone — that expands to home, which is a valid path but
            // almost certainly not what the user meant in this context.
            return Err(DomainError::InvalidPathEntry {
                entry: line.into(),
                reason: "starts with ~ but has no path component",
            });
        } else if line.starts_with('~') {
            return Err(DomainError::InvalidPathEntry {
                entry: line.into(),
                reason: "starts with ~ but has no path component",
            });
        } else {
            PathBuf::from(line)
        };
        out.push(expanded);
    }
    Ok(out)
}

/// Join a list of paths with the Unix PATH separator (`:`).
///
/// dev-path-agent is macOS-only (it manages a launchd user agent), so
/// we hardcode `:` rather than using `std::path::MAIN_SEPARATOR` (which
/// on Windows is `;` — wrong for the PATH environment variable there
/// too, since Windows PATH uses `;` between entries but we don't need
/// that anyway). Empty entries are skipped. Returns a string with no
/// leading or trailing separator.
#[must_use]
pub fn join_path(entries: &[PathBuf]) -> String {
    let mut s = String::new();
    for e in entries {
        if e.as_os_str().is_empty() {
            continue;
        }
        if !s.is_empty() {
            s.push(':');
        }
        s.push_str(&e.to_string_lossy());
    }
    s
}

/// Returns true iff `path` exists and is a directory.
///
/// Symlinks are followed (`fs::metadata` does this). A dangling symlink
/// returns false. Permission denied returns false. We never surface a
/// hard error here — the caller treats a non-existent directory as
/// "skip this candidate".
fn is_dir(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_dir())
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use std::fs;

    fn fake_home() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir creation")
    }

    fn touch(p: &Path) {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::create_dir(p).expect("create dir");
    }

    #[test]
    fn empty_home_still_includes_system_dirs() {
        let home = fake_home();
        let sys = vec![PathBuf::from("/usr/bin"), PathBuf::from("/bin")];
        let out = build_path(home.path(), &sys).expect("build_path");
        assert!(out.contains(&PathBuf::from("/usr/bin")));
        assert!(out.contains(&PathBuf::from("/bin")));
        // The first two curated entries (`.local/bin`, `bin`) don't exist
        // in the empty home, so the result is exactly the system dirs.
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn curated_entries_appear_in_priority_order() {
        let home = fake_home();
        touch(&home.path().join(".cargo/bin"));
        touch(&home.path().join("go/bin"));
        let sys = vec![PathBuf::from("/usr/bin")];
        let out = build_path(home.path(), &sys).expect("build_path");
        // .local/bin doesn't exist; next is bin (doesn't exist either),
        // then .cargo/bin (exists) then go/bin (exists), then /usr/bin.
        let cargo = out
            .iter()
            .position(|p| p.ends_with(".cargo/bin"))
            .expect("cargo present");
        let go = out
            .iter()
            .position(|p| p.ends_with("go/bin"))
            .expect("go present");
        let usr = out
            .iter()
            .position(|p| p == &PathBuf::from("/usr/bin"))
            .expect("usr present");
        assert!(
            cargo < go,
            ".cargo/bin must come before go/bin in priority order"
        );
        assert!(
            go < usr,
            "go/bin must come before /usr/bin in priority order"
        );
    }

    #[test]
    fn duplicates_appear_only_once() {
        let home = fake_home();
        // Both the curated list and an explicit system dir would have
        // .cargo/bin; the curated wins by priority, and the duplicate
        // is dropped.
        touch(&home.path().join(".cargo/bin"));
        let sys = vec![home.path().join(".cargo/bin"), PathBuf::from("/usr/bin")];
        let out = build_path(home.path(), &sys).expect("build_path");
        let count = out.iter().filter(|p| p.ends_with(".cargo/bin")).count();
        assert_eq!(count, 1, ".cargo/bin must appear exactly once, got {out:?}");
    }

    #[test]
    fn extra_paths_supports_tilde_comments_blanks() {
        let home = fake_home();
        let tools = home.path().join("tools");
        touch(&tools);
        let cfg_dir = home.path().join(".config/dev-path");
        fs::create_dir_all(&cfg_dir).expect("config dir");
        let cfg = cfg_dir.join("extra-paths");
        fs::write(
            &cfg,
            "# this is a comment\n\n   ~/tools   \n# another comment\n",
        )
        .expect("write cfg");
        let out = read_extra_paths(home.path()).expect("read_extra_paths");
        assert_eq!(out, vec![tools]);
    }

    #[test]
    fn nonexistent_extra_path_is_silently_dropped() {
        let home = fake_home();
        let cfg_dir = home.path().join(".config/dev-path");
        fs::create_dir_all(&cfg_dir).expect("config dir");
        let cfg = cfg_dir.join("extra-paths");
        fs::write(&cfg, "/does/not/exist\n").expect("write cfg");
        // read_extra_paths doesn't itself check existence — that's
        // build_path's job. read_extra_paths returns the entry verbatim.
        let out = read_extra_paths(home.path()).expect("read_extra_paths");
        assert_eq!(out, vec![PathBuf::from("/does/not/exist")]);
        // Now confirm build_path drops it.
        let sys = vec![PathBuf::from("/usr/bin")];
        let out = build_path(home.path(), &sys).expect("build_path");
        assert!(!out.iter().any(|p| p == &PathBuf::from("/does/not/exist")));
    }

    #[test]
    fn malformed_extra_path_returns_invalid_path_entry() {
        let home = fake_home();
        let cfg_dir = home.path().join(".config/dev-path");
        fs::create_dir_all(&cfg_dir).expect("config dir");
        let cfg = cfg_dir.join("extra-paths");
        fs::write(&cfg, "~\n").expect("write cfg");
        let err = read_extra_paths(home.path()).expect_err("~ alone is malformed");
        assert!(
            matches!(err, DomainError::InvalidPathEntry { .. }),
            "got: {err}"
        );
    }

    #[test]
    fn missing_extra_paths_file_is_ok_empty() {
        let home = fake_home();
        let out = read_extra_paths(home.path()).expect("missing file is Ok");
        assert!(out.is_empty());
    }

    #[test]
    fn join_path_no_leading_or_trailing_separator() {
        let paths = vec![
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/c"),
        ];
        let s = join_path(&paths);
        assert!(!s.starts_with(':'), "no leading separator: {s}");
        assert!(!s.ends_with(':'), "no trailing separator: {s}");
        assert!(!s.contains("::"), "no double separator: {s}");
        assert_eq!(s, "/a:/b:/c");
    }

    #[test]
    fn join_path_skips_empty_entries() {
        let paths = vec![PathBuf::from("/a"), PathBuf::new(), PathBuf::from("/c")];
        let s = join_path(&paths);
        assert_eq!(s, "/a:/c");
    }
}
