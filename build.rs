//! Build script: embeds the git SHA (and dirty state) the binary was built from.
//!
//! Sets `DEV_PATH_AGENT_GIT_SHA` at compile time (`cargo:rustc-env=...`)
//! so `cli::VERSION` can report `<crate-version> (<sha>)` in
//! `dev-path-agent --version` — this binary gets installed as a
//! long-running `LaunchAgent`, so being able to trace a report or a stale
//! install back to the exact commit it was built from matters more than
//! for a typical short-lived CLI invocation. When the working tree had
//! uncommitted changes at build time, the sha carries a `-dirty` suffix
//! (e.g. `f3630c5f2aeb-dirty`) — otherwise a binary built from a
//! locally-edited tree (e.g. via `cargo install --path` during
//! development) reports a sha that looks authoritative but doesn't
//! actually describe what was compiled.
//!
//! Falls back to `"unknown"` (never fails the build) when `git` isn't
//! on `PATH`, the working tree isn't a git checkout (e.g. a source
//! tarball), or the checkout is shallow/detached in a way that leaves
//! no resolvable `HEAD` — a build script that hard-fails on a missing
//! dev tool would turn a packaging nicety into a build outage, which
//! is a worse trade than an honest `"unknown"` marker in `--version`.

use std::process::Command;

fn main() {
    // Re-run this script whenever HEAD moves (new commit, checkout,
    // rebase) or the ref it points at changes (branch switch), or the
    // index changes (`git add`/`git commit`), so a rebuild picks up
    // the new SHA/dirty state instead of caching a stale one.
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/index");
    // The dirty check also depends on unstaged edits anywhere in the
    // working tree, which touch no single well-known path. Watching a
    // path that never exists makes cargo treat it as always-changed,
    // forcing this script to rerun on every build so the dirty flag
    // never goes stale between real commits.
    println!("cargo:rerun-if-changed=.git/DEV_PATH_AGENT_FORCE_RERUN");
    println!("cargo:rerun-if-env-changed=DEV_PATH_AGENT_GIT_SHA_OVERRIDE");

    let sha = std::env::var("DEV_PATH_AGENT_GIT_SHA_OVERRIDE")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            git_short_sha().map(|sha| {
                if git_is_dirty() {
                    format!("{sha}-dirty")
                } else {
                    sha
                }
            })
        })
        .unwrap_or_else(|| "unknown".to_owned());

    println!("cargo:rustc-env=DEV_PATH_AGENT_GIT_SHA={sha}");
}

/// Run `git rev-parse --short=12 HEAD` and return the trimmed SHA.
///
/// Returns `None` (never panics) on any failure: `git` missing from
/// `PATH`, non-zero exit status, or non-UTF-8 output.
fn git_short_sha() -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let sha = String::from_utf8(output.stdout).ok()?;
    let trimmed = sha.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// Whether the working tree has uncommitted changes (tracked or
/// untracked) anywhere in the repo.
///
/// Returns `false` (never panics) on any failure: with no resolvable
/// `git`, there's nothing to compare against anyway.
fn git_is_dirty() -> bool {
    Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .is_some_and(|output| !output.stdout.is_empty())
}
