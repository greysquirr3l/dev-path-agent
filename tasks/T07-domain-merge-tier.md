# T07 — src/domain/tier.rs — Tier enum + merge() function

> **Depends on**: T-domain-error.

## Goal

The `Tier` enum value object and the pure merge function that combines tier-1 (login-shell capture) entries with the curated tier-2 list while preserving user-configured order. Pure: no I/O, no env.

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

- [ ] Tier enum with three variants and Display impl matching the string contract
- [ ] Pure merge() with no I/O
- [ ] Tier selection is a pure function of inputs
- [ ] SAFE_FALLBACK_PATH is a const string with the documented entries

### Implementation

- `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub enum Tier { LoginPlusCurated, CuratedOnly, SafeFallback }`. Implement `Display` so `tracing` / `format!` calls produce the strings `"login-plus-curated"`, `"curated-only"`, `"safe-fallback"` (lowercase, hyphen-separated) — the contract other layers depend on.
- `pub fn merge(captured: Option<&[PathBuf]>, curated: &[PathBuf]) -> Vec<PathBuf>` — pure merge. If `captured` is `Some`, its entries come first (user's true configured order). Then append the `curated` entries that are missing (`HashSet<PathBuf>` seen-set, order-preserving). If `captured` is `None`, return `curated` cloned.
- Tier selection: `pub fn select_tier(captured: Option<&Path>, curated: &[PathBuf]) -> Tier` — `Some` AND passes the sanity check (`contains("/usr/bin")`) → `LoginPlusCurated`; `None` OR sanity check fails → `CuratedOnly`. The `SafeFallback` tier is produced by a separate validator in `run.rs`, not by this function.
- `pub const SAFE_FALLBACK_PATH: &str = "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"` lives in this module. Comment: "if /usr/bin is not in this list, nothing else matters — document it."
- No filesystem calls. No env reads. No `std::process`. The `Path` argument in `select_tier` is provided by the caller, who has already done the `tracing`-logged existence check.

### Tests

- merge(None, &curated) returns curated cloned, order preserved.
- merge(Some(&captured), &curated) returns captured ++ curated\captured, order preserved within each half.
- merge with overlap: captured = ['/a', '/b'], curated = ['/b', '/c'] → ['/a', '/b', '/c'] (no duplicate).
- Tier selection: captured = Some(path with /usr/bin) → LoginPlusCurated. captured = Some(path without /usr/bin) → CuratedOnly. captured = None → CuratedOnly.
- Tier::Display matches the lowercase hyphen-separated strings exactly.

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

- [ ] Display impls are unit-tested (the lowercase string is the contract)
- [ ] merge() is fully pure — no fs:: calls in tier.rs

## After Completion

Update PROGRESS.md row for T07 to `[x]`.
Commit: `feat(domain-merge-tier): implement src/domain/tier.rs — tier enum + merge() function`
