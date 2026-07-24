# T11 — src/adapters/homebrew.rs — keg-only formula discovery via filesystem

> **Depends on**: T-adapter-port-traits.

## Goal

Dynamically discover the bin directories of keg-only Homebrew formulae from the `<prefix>/var/homebrew/linked` marker directory. Pure filesystem stat, no subprocess. Output is appended to the curated builder's input list.

## Project Context

- Project: `dev-path-agent` — A Rust command-line tool and macOS user LaunchAgent that computes the user's
full development PATH (Homebrew, Rust/cargo, Go, Python/pyenv, Node/nodenv,
Bun, pnpm, .NET, Swift/swiftly, Android SDK, gcloud, Docker/OrbStack, TeX,
GPG, etc.) and publishes it to the launchd user session via
`launchctl setenv PATH`, so GUI applications launched from Finder/Dock inherit
the same PATH as a login shell.

PATH is computed in three fail-safe tiers: login-shell capture (with a hard
timeout and strict validation) → curated existence-filtered candidate list →
hardcoded safe fallback. The curated tier also dynamically discovers keg-only
Homebrew formulae (via the var/homebrew/linked marker directory, no subprocess)
so every brew-installed tool resolves without hardcoding formula names. The
`run` subcommand that launchd invokes always publishes something sane and
always exits 0.

The binary also installs itself: `install` renders the embedded plist template,
places files atomically, loads the agent with modern launchctl subcommands
(bootstrap/bootout/kickstart), verifies via `launchctl getenv PATH`, and rolls
back on failure. All launchctl interaction goes through a port trait that lives
with the consumer (the `run`/`install`/`uninstall`/`status` commands), not in
the adapter module — the consumer-owned port pattern from nick.md.

This is a single-crate binary, not a Cargo workspace. There is no `./crates/`
directory on purpose: the surface is one binary, the domain logic is small
enough that a `src/` tree at the repo root is the minimum practical layout per
nick.md. The internal layout still follows collapsed hexagonal / DDD-lite
(distinct `domain/`, `ports/`, `adapters/`, `application/` modules inside `src/`)
even though they share one crate — the symmetry is deliberate so a future
extraction into a `dev-path-core` library crate stays mechanical.

- Language: rust
- Architecture: modular

### Architecture: Modular

- Each module is self-contained with its own models, handlers, and storage
- Modules communicate through well-defined public interfaces
- Shared code goes in a `common/` or `shared/` module
- Prefer module-level encapsulation over cross-cutting layers

## Strategy: GSD (Get Stuff Done)

### Must-Haves

- [ ] Keg-only detection via var/homebrew/linked marker — zero subprocess spawns
- [ ] Version-alias deduplication by canonical target, unversioned name preferred
- [ ] Discovered bins ordered before `<prefix>/bin`, after home-relative curated dirs
- [ ] Works for both /opt/homebrew (Apple Silicon) and /usr/local (Intel) prefixes
- [ ] Every failure mode degrades to an empty result, never an error

### Implementation

- Why: linked formulae already resolve via `/opt/homebrew/bin`, but keg-only formulae (libpq, mysql-client, openjdk, ...) live only in `<prefix>/opt/<formula>/bin`. Hardcoding them goes stale the moment another keg-only formula is installed.
- Detection without running brew (must stay fast at login): Homebrew maintains `<prefix>/var/homebrew/linked/<formula>` symlinks for every LINKED keg. A formula is keg-only-and-needs-PATH iff `<prefix>/opt/<formula>/bin` is a directory AND `<prefix>/var/homebrew/linked/<formula>` does NOT exist. Pure stat calls, no subprocess.
- Public API: `pub fn detect_prefix() -> Option<PathBuf>` (return `/opt/homebrew` if `<it>/bin/brew` exists, else `/usr/local` if `<it>/bin/brew` exists, else None) and `pub fn discover_keg_only_bins(prefix: &Path) -> Result<Vec<PathBuf>, DomainError>`. Result because the constants `DomainError::TierDegradation` is not appropriate here — domain errors are reserved for domain violation, not filesystem absence. Use a private `HomebrewError` variant instead, wrapped to `DomainError` only by the caller if needed.
- discover_keg_only_bins: iterate `<prefix>/opt` entries (each is a symlink per installed formula, including version aliases like `openjdk` AND `openjdk@21` pointing at the same Cellar dir). Apply the keg-only test, then deduplicate aliases by `fs::canonicalize` of the opt entry (keep the first, prefer the unversioned name by sorting entries alphabetically before dedup so `openjdk` wins over `openjdk@21`). Return the ORIGINAL `<prefix>/opt/<name>/bin` paths (not Cellar paths — opt symlinks survive upgrades), sorted for determinism.
- Detection failures are never fatal: no prefix, unreadable opt dir, or dangling symlinks yield an empty Vec. The caller uses `with_brew(home: &Path, curated: Vec<PathBuf>) -> Result<Vec<PathBuf>, DomainError>` which calls `detect_prefix`, then `discover_keg_only_bins` if Some, then appends `<prefix>/bin` and `<prefix>/sbin` if Some (kept as separate `add_prefix_bins` helper). Always `Ok(...)` — no Err from this module, just empty Vec on detection failure.
- Splice into the builder: `with_brew` is called from `run.rs` AFTER `build_path` and BEFORE merge. The combined list goes to `merge`. Kept out of `domain/path.rs` because homebrew is a host-specific concern, not a domain concern.

### Tests

- All tests build a fake prefix in `tempfile::tempdir()`: create `opt/<f>/bin` dirs and `var/homebrew/linked/<f>` files to script linked state.
- Linked formula (`opt/foo/bin` + `linked/foo`): excluded.
- Keg-only formula (`opt/bar/bin`, no `linked/bar`): included as `<prefix>/opt/bar/bin`.
- Formula without a bin dir (`opt/baz` only): skipped, no error.
- Alias dedup: `opt/openjdk` and `opt/openjdk@21` both symlinked to the same target dir, neither linked: exactly one result, the unversioned name.
- Missing prefix / missing opt dir: empty Vec, no Err.
- detect_prefix with `/opt/homebrew/bin/brew` present: returns Some. Without: returns None when no `/usr/local/bin/brew` either.

## Task kind: Infrastructure

This task creates or modifies CI/CD pipelines, deployment configs, container files, or build tooling.

Infrastructure rules:

- Config changes must be idempotent — safe to re-apply without side effects
- Lint workflow/config files (`actionlint`, `yamllint`, or equivalent) if tooling is available
- Verify the change in a branch or dry-run mode before finalising
- Document the deploy/run procedure in a README, RUNBOOK, or inline comment

## File Structure (Anti-Godfile)

- Keep each changed file focused on one primary responsibility.
- If this task introduces a new concern, create a focused module/file instead of extending an unrelated catch-all file.
- Do not expand `utils`, `helpers`, or `common` into multi-purpose dumping grounds.
- If a file is already overloaded, extract cohesive pieces before adding new behavior.

## Housekeeping: TODO / FIXME Sweep

Before running preflight, scan all files you created or modified in this task for
`TODO`, `FIXME`, `HACK`, `XXX`, and similar markers.

- **Resolve** any that fall within the scope of this task's goal.
- **Leave in place** any that reference work belonging to a later task or phase — but ensure they include a task reference (e.g. `// TODO(T07): wire up auth adapter`).
- **Remove** any placeholder markers that are no longer relevant after your implementation.

If none are found, move on.

## Preflight

```bash
cargo build --workspace && cargo test --workspace && cargo clippy --workspace --all-targets -- -W clippy::all -W clippy::pedantic -W clippy::nursery -W clippy::cargo -W clippy::perf -A clippy::module_name_repetitions -A clippy::must_use_candidate -A clippy::missing_errors_doc -A clippy::missing_panics_doc -A clippy::struct_excessive_bools -A clippy::multiple_crate_versions -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::indexing_slicing -D clippy::cast_ptr_alignment -D clippy::suspicious -D warnings && cargo audit
```

## Exit Criteria

- [ ] All code compiles without errors or warnings
- [ ] All tests pass
- [ ] Linter passes with no warnings
- [ ] `cargo audit` reports no vulnerabilities
- [ ] Implementation matches the goal described above
- [ ] No unresolved TODO/FIXME/HACK markers that belong to this task's scope

- [ ] grep confirms no Command/subprocess usage in src/adapters/homebrew.rs
- [ ] All seven test scenarios from test_hints exist and pass

## After Completion

Update PROGRESS.md row for T11 to `[x]`.
Commit: `feat(homebrew-discovery): implement src/adapters/homebrew.rs — keg-only formula discovery via filesystem`
