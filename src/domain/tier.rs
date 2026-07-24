// src/domain/tier.rs — Tier enum + pure merge() function.
//
// `Tier` is a value object tracking which PATH-computation tier produced
// the final PATH string. The Display impl's lowercase hyphenated strings
// are an external contract — the `tracing` layer logs them as the `tier`
// field, and downstream tooling (audit logs, dashboards) parses them.
//
// `merge()` is the pure function that combines the tier-1 (login-shell
// capture) entries with the curated tier-2 list while preserving the
// user's configured order. Tier-1 entries come first; tier-2 entries
// that are not already present are appended in order. No I/O.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// The three-tier degradation ladder.
///
/// `LoginPlusCurated` is the happy path: a valid login-shell capture was
/// merged with the curated list. `CuratedOnly` means the login capture
/// failed validation or returned `None`, and we fell back to the curated
/// list alone. `SafeFallback` is the hard floor: the sanity check failed
/// (the merged PATH did not contain `/usr/bin`), and we publish the
/// hardcoded safe PATH regardless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tier {
    /// Login-shell capture merged with the curated list.
    LoginPlusCurated,
    /// Curated list alone (login capture failed validation).
    CuratedOnly,
    /// Hardcoded safe fallback (sanity check failed; PATH did not
    /// contain `/usr/bin`).
    SafeFallback,
}

impl Tier {
    /// The lowercase, hyphen-separated string used in tracing fields and
    /// audit logs. External contract — do not change without updating
    /// downstream consumers.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::LoginPlusCurated => "login-plus-curated",
            Self::CuratedOnly => "curated-only",
            Self::SafeFallback => "safe-fallback",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Hardcoded safe PATH, used when the merged tier's sanity check fails.
///
/// Order is significant: `/usr/bin` and `/bin` come first so the shell
/// can find cat, ls, and friends before anything else. The
/// `/opt/homebrew/bin` entry is here because on Apple Silicon most
/// user-installed tools land there.
///
/// If `/usr/bin` is removed from this list, the run command has already
/// degraded to the safe fallback and `tier = "safe-fallback"` is logged.
/// Removing this entry would break the tier-3 invariant.
pub const SAFE_FALLBACK_PATH: &str =
    "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// Pure merge of tier-1 (login-shell capture) entries with tier-2
/// (curated) entries. Order-preserving, deduplicated.
///
/// If `captured` is `Some`, its entries come first in the order given
/// (the user's true configured order). Tier-2 entries that are not
/// already present are appended in the order they appear in `curated`.
///
/// If `captured` is `None`, the curated list is returned verbatim (no
/// allocation).
#[must_use]
pub fn merge(captured: Option<&[PathBuf]>, curated: &[PathBuf]) -> Vec<PathBuf> {
    let Some(captured) = captured else {
        return curated.to_vec();
    };
    let mut seen: HashSet<PathBuf> = HashSet::with_capacity(captured.len() + curated.len());
    let mut out: Vec<PathBuf> = Vec::with_capacity(captured.len() + curated.len());
    for entry in captured {
        if seen.insert(entry.clone()) {
            out.push(entry.clone());
        }
    }
    for entry in curated {
        if seen.insert(entry.clone()) {
            out.push(entry.clone());
        }
    }
    out
}

/// Pick the tier for a given PATH string. The `Path` argument is the
/// constructed PATH (the joined string from `super::path::join_path`).
///
/// - `Path` contains `/usr/bin` → `LoginPlusCurated` (the sanity check
///   passes, so even if the login capture was empty the curated list
///   alone is acceptable as "LoginPlusCurated-without-capture").
/// - `Path` does not contain `/usr/bin` → `CuratedOnly`. The caller
///   (the run command) is responsible for further degrading to
///   `SafeFallback` if the *full* PATH fails the sanity check after
///   merging.
///
/// The function is deliberately pure: it inspects a `Path` argument,
/// not a filesystem location. The caller has already done the
/// existence-check on the contributing entries.
#[must_use]
pub fn select_tier(captured: Option<&Path>) -> Tier {
    captured.map_or(Tier::CuratedOnly, |path| {
        if path.to_string_lossy().contains("/usr/bin") {
            Tier::LoginPlusCurated
        } else {
            Tier::CuratedOnly
        }
    })
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;

    #[test]
    fn merge_with_none_returns_curated_cloned() {
        let curated = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let merged = merge(None, &curated);
        assert_eq!(merged, curated);
        // Ensure it's a new Vec (clone semantics).
        assert_ne!(merged.as_ptr(), curated.as_ptr());
    }

    #[test]
    fn merge_preserves_captured_order_then_appends_curated() {
        let captured = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let curated = vec![PathBuf::from("/c"), PathBuf::from("/d")];
        let merged = merge(Some(&captured), &curated);
        assert_eq!(
            merged,
            vec![
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                PathBuf::from("/c"),
                PathBuf::from("/d"),
            ]
        );
    }

    #[test]
    fn merge_dedupes_overlap() {
        let captured = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let curated = vec![PathBuf::from("/b"), PathBuf::from("/c")];
        let merged = merge(Some(&captured), &curated);
        assert_eq!(
            merged,
            vec![
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                PathBuf::from("/c")
            ]
        );
    }

    #[test]
    fn select_tier_with_usr_bin_in_path_is_login_plus_curated() {
        let path = PathBuf::from("/a:/usr/bin:/b");
        assert_eq!(select_tier(Some(&path)), Tier::LoginPlusCurated);
    }

    #[test]
    fn select_tier_without_usr_bin_is_curated_only() {
        let path = PathBuf::from("/a:/b");
        assert_eq!(select_tier(Some(&path)), Tier::CuratedOnly);
    }

    #[test]
    fn select_tier_with_none_is_curated_only() {
        assert_eq!(select_tier(None), Tier::CuratedOnly);
    }

    #[test]
    fn tier_display_matches_lowercase_contract() {
        // The lowercase strings are the external contract — the tracing
        // layer logs them as the `tier` field, and downstream tooling
        // (audit logs, dashboards) parses them.
        assert_eq!(Tier::LoginPlusCurated.to_string(), "login-plus-curated");
        assert_eq!(Tier::CuratedOnly.to_string(), "curated-only");
        assert_eq!(Tier::SafeFallback.to_string(), "safe-fallback");
        assert_eq!(Tier::LoginPlusCurated.as_str(), "login-plus-curated");
        assert_eq!(Tier::CuratedOnly.as_str(), "curated-only");
        assert_eq!(Tier::SafeFallback.as_str(), "safe-fallback");
    }

    #[test]
    fn safe_fallback_path_contains_usr_bin() {
        // Sanity-check the safe fallback itself — if `/usr/bin` is
        // missing, the tier-3 invariant is broken.
        assert!(SAFE_FALLBACK_PATH.contains("/usr/bin"));
        assert!(SAFE_FALLBACK_PATH.contains("/bin"));
    }
}
