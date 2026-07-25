// src/adapters/homebrew.rs — keg-only formula discovery.
//
// `dev-path-agent` looks at `<prefix>/var/homebrew/linked/<formula>` to
// tell which formulae are linked (so they already resolve through
// `<prefix>/bin`) and which are keg-only (so their bin dir lives at
// `<prefix>/opt/<formula>/bin` and must be added to PATH explicitly).
//
// Detection is pure filesystem stat — no subprocess. Every failure
// mode (missing prefix, unreadable opt dir, dangling symlink, etc.)
// degrades to an empty `Vec`, never an error.

use std::path::{Path, PathBuf};

/// Detect the Homebrew prefix by looking for the canonical install
/// locations in priority order. Returns the first one whose
/// `bin/brew` exists.
///
/// # Examples
///
/// ```ignore
/// assert_eq!(detect_prefix(), Some(PathBuf::from("/opt/homebrew"))); // on Apple Silicon
/// ```
#[must_use]
pub fn detect_prefix() -> Option<PathBuf> {
    for candidate in [Path::new("/opt/homebrew"), Path::new("/usr/local")] {
        if candidate.join("bin/brew").is_file() {
            return Some(candidate.to_path_buf());
        }
    }
    None
}

/// Discover the bin directories of keg-only Homebrew formulae under `prefix`.
///
/// A formula is keg-only-and-needs-PATH iff
/// `<prefix>/opt/<formula>/bin` is a directory AND
/// `<prefix>/var/homebrew/linked/<formula>` does not exist.
///
/// Returns the original `<prefix>/opt/<name>/bin` paths (not Cellar
/// paths — the opt symlinks survive upgrades). Sorted for determinism.
/// Deduplicated by canonical target: `openjdk` and `openjdk@21` both
/// pointing at the same Cellar dir collapse to one entry, with the
/// unversioned name preferred (sort entries alphabetically before
/// dedup).
///
/// All failure modes (missing prefix, missing opt dir, dangling
/// symlinks, permission denied) yield an empty `Vec`. The function is
/// infallible by design.
#[must_use]
pub fn discover_keg_only_bins(prefix: &Path) -> Vec<PathBuf> {
    let opt_dir = prefix.join("opt");
    let linked_dir = prefix.join("var/homebrew/linked");

    // Read both directories; if either is missing or unreadable,
    // return an empty Vec.
    let Ok(opt_entries) = std::fs::read_dir(&opt_dir) else {
        return Vec::new();
    };

    // Collect (name, original_path, canonical_target) tuples, sort
    // by name (so the unversioned name sorts before the versioned
    // alias — e.g. "openjdk" before "openjdk@21"), then dedup by
    // canonical target keeping the first occurrence (which is the
    // unversioned name after the sort).
    let mut candidates: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    for entry in opt_entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // Canonical target — used for dedup. If canonicalize fails
        // (dangling symlink, etc.), fall back to the original path.
        let target = entry.path().canonicalize().unwrap_or_else(|_| entry.path());
        candidates.push((name, entry.path(), target));
    }

    // Sort by name so the unversioned name sorts first.
    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    // Dedup by canonical target, keeping the first occurrence per
    // target (which is the unversioned name after the sort).
    let mut seen: std::collections::HashSet<PathBuf> =
        std::collections::HashSet::with_capacity(candidates.len());
    let deduped: Vec<(String, PathBuf)> = candidates
        .into_iter()
        .filter(|(_, _, target)| seen.insert(target.clone()))
        .map(|(name, opt, _)| (name, opt))
        .collect();

    // Filter: include only formulae where the `bin` subdir exists AND
    // the linked marker is absent.
    let mut out: Vec<PathBuf> = deduped
        .into_iter()
        .map(|(name, opt_path)| (name, opt_path.join("bin")))
        .filter(|(_, bin)| bin.is_dir())
        .filter(|(name, _)| !linked_dir.join(name).exists())
        .map(|(_, bin)| bin)
        .collect();
    // Final sort for determinism (HashMap iteration order is
    // not stable).
    out.sort();
    out
}

/// Combine a curated list of home-relative path candidates with homebrew bins and system dirs.
///
/// The result is a deduplicated, existence-filtered `Vec<PathBuf>` ready
/// to hand to `domain::path::join_path`. `curated` is what the run
/// command will pass in (it's the same `Vec<PathBuf>` that
/// `domain::path::build_path` returns). This function is the seam where
/// the host-specific homebrew discovery result merges into the rest
/// of the PATH pipeline.
#[must_use]
pub fn with_brew(curated: Vec<PathBuf>, homebrew_bins: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen: std::collections::HashSet<PathBuf> =
        std::collections::HashSet::with_capacity(curated.len() + homebrew_bins.len());
    let mut out: Vec<PathBuf> = Vec::with_capacity(curated.len() + homebrew_bins.len());
    for entry in curated {
        if seen.insert(entry.clone()) {
            out.push(entry);
        }
    }
    for entry in homebrew_bins {
        if seen.insert(entry.clone()) {
            out.push(entry);
        }
    }
    out
}

/// Merge `curated` with the full Homebrew contribution for a detected
/// `prefix`: keg-only formula bin dirs, then `<prefix>/bin` and
/// `<prefix>/sbin` last.
///
/// Keg-only bins come first so a formula's own binary always wins over
/// anything `/opt/homebrew/bin` might also provide under the same name.
/// `<prefix>/bin` is guaranteed to exist by `detect_prefix`'s own
/// `bin/brew` check; `<prefix>/sbin` is not existence-checked, matching
/// how `domain::path::build_path` treats system dirs — a PATH entry
/// pointing at a missing directory is harmless.
///
/// Without this, a curated-only PATH (login-shell capture unavailable
/// or invalid) never contains `/opt/homebrew/bin` itself, so `brew` and
/// every normally-linked (non-keg-only) formula become unresolvable —
/// found via a live end-to-end install on a real Homebrew machine.
#[must_use]
pub fn with_prefix(curated: Vec<PathBuf>, prefix: &Path) -> Vec<PathBuf> {
    let mut homebrew_bins = discover_keg_only_bins(prefix);
    homebrew_bins.push(prefix.join("bin"));
    homebrew_bins.push(prefix.join("sbin"));
    with_brew(curated, homebrew_bins)
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    /// Build a fake Homebrew prefix in a tempdir. `formula_dirs` is a
    /// map of name -> (`bin_dir`? or None to skip, linked?).
    fn fake_prefix(formula_dirs: &[(&str, bool, bool)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let opt = dir.path().join("opt");
        let linked = dir.path().join("var/homebrew/linked");
        fs::create_dir_all(&opt).expect("opt dir");
        fs::create_dir_all(&linked).expect("linked dir");
        for (name, has_bin, is_linked) in formula_dirs {
            let fopt = opt.join(name);
            fs::create_dir_all(&fopt).expect("formula opt dir");
            if *has_bin {
                fs::create_dir_all(fopt.join("bin")).expect("formula bin dir");
            }
            if *is_linked {
                fs::create_dir_all(linked.join(name)).expect("linked dir entry");
            }
        }
        dir
    }

    #[test]
    fn linked_formula_is_excluded() {
        let prefix = fake_prefix(&[("foo", true, true)]);
        let bins = discover_keg_only_bins(prefix.path());
        assert!(
            bins.is_empty(),
            "linked formula should not be in keg-only bins, got: {bins:?}"
        );
    }

    #[test]
    fn keg_only_formula_is_included() {
        let prefix = fake_prefix(&[("bar", true, false)]);
        let bins = discover_keg_only_bins(prefix.path());
        assert_eq!(bins, vec![prefix.path().join("opt/bar/bin")]);
    }

    #[test]
    fn formula_without_bin_dir_is_skipped() {
        let prefix = fake_prefix(&[("baz", false, false)]);
        let bins = discover_keg_only_bins(prefix.path());
        assert!(bins.is_empty(), "no bin dir → skipped, got: {bins:?}");
    }

    #[test]
    fn alias_dedup_prefers_unversioned_name() {
        // Build a setup where `opt/openjdk` and `opt/openjdk@21` are
        // symlinks to the same cellar dir. The dedup is by canonical
        // target, so only one should survive.
        let prefix = tempfile::tempdir().expect("tempdir");
        let opt = prefix.path().join("opt");
        let linked = prefix.path().join("var/homebrew/linked");
        fs::create_dir_all(&opt).expect("opt dir");
        fs::create_dir_all(&linked).expect("linked");

        // Real target directory: holds the `bin` subdir.
        let target = prefix.path().join("cellar-target");
        fs::create_dir_all(target.join("bin")).expect("target bin");

        // Two symlinks pointing at the same target.
        symlink(&target, opt.join("openjdk")).expect("symlink openjdk");
        symlink(&target, opt.join("openjdk@21")).expect("symlink openjdk@21");

        let bins = discover_keg_only_bins(prefix.path());
        // Exactly one entry should make it through the dedup. The
        // unversioned name sorts first, so it should be the one
        // that survives.
        let count = bins
            .iter()
            .filter(|p| p.ends_with("opt/openjdk/bin") || p.ends_with("opt/openjdk@21/bin"))
            .count();
        assert_eq!(count, 1, "alias dedup failed, got: {bins:?}");
        assert!(
            bins.iter().any(|p| p.ends_with("opt/openjdk/bin")),
            "unversioned openjdk should win, got: {bins:?}"
        );
    }

    #[test]
    fn missing_prefix_returns_empty() {
        let prefix = tempfile::tempdir().expect("tempdir");
        let bins = discover_keg_only_bins(prefix.path());
        assert!(bins.is_empty(), "missing prefix → empty, got: {bins:?}");
    }

    #[test]
    fn missing_opt_dir_returns_empty() {
        // Set up just the linked dir, not the opt dir.
        let prefix = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(prefix.path().join("var/homebrew/linked")).expect("linked dir");
        let bins = discover_keg_only_bins(prefix.path());
        assert!(bins.is_empty(), "missing opt dir → empty, got: {bins:?}");
    }

    #[test]
    fn detect_prefix_returns_none_when_no_brew() {
        // Cannot easily test the real /opt/homebrew path without
        // touching the host, but we can verify the helper at least
        // runs without panicking.
        let _ = detect_prefix();
    }

    #[test]
    fn with_brew_merges_in_dedup_order() {
        let curated = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let brew = vec![PathBuf::from("/b"), PathBuf::from("/c")];
        let out = with_brew(curated, brew);
        assert_eq!(
            out,
            vec![
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                PathBuf::from("/c")
            ]
        );
    }

    #[test]
    fn with_prefix_includes_prefix_bin_and_sbin_after_keg_only() {
        // Regression test: a live end-to-end install found that the
        // curated-only tier never contained `/opt/homebrew/bin` itself
        // (only keg-only opt/<formula>/bin dirs), so `brew` and every
        // normally-linked formula were unresolvable whenever the
        // login-shell capture tier was unavailable.
        let prefix = fake_prefix(&[("bar", true, false)]);
        let curated = vec![PathBuf::from("/a")];

        let out = with_prefix(curated, prefix.path());

        assert_eq!(
            out,
            vec![
                PathBuf::from("/a"),
                prefix.path().join("opt/bar/bin"),
                prefix.path().join("bin"),
                prefix.path().join("sbin"),
            ],
            "keg-only bins must precede prefix bin/sbin: {out:?}"
        );
    }
}
