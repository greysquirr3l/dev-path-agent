# T22 — Integration wiring audit

Manual trace of every port trait, adapter, command, and dependency, checking for code
that compiles but isn't actually connected to anything real. This project's own task
template is written for a web-framework shape (routes, middleware, background workers);
adapted below to what this CLI actually has: five commands, three port traits, three
real adapters, one dependency graph.

## Findings

### 1. `ErrorCategory` and `DomainError::category()` were dead — fixed

`src/domain/error.rs` defined a four-variant `ErrorCategory` enum and a `.category()`
method on `DomainError`, with a doc comment claiming *"The CLI in `commands/run.rs` uses
this to decide"* exit-code handling. Neither was true: `grep -rn "\.category()" src/`
and `grep -rln "ErrorCategory" src/` outside `error.rs` itself both returned nothing.
`run.rs` never called `.category()`; the actual exit-code logic ended up simpler than
the original design anticipated (`run`/`print`/`status` always exit 0, `install`/
`uninstall` exit 1 on any real failure, no category-based branching anywhere).

**Fix**: removed `ErrorCategory` and `.category()` entirely, along with the two tests
that only existed to exercise them (`category_mapping_is_stable`,
`category_display_is_lowercase`). Rewrote the module doc comment to stop claiming
integration that didn't exist.

### 2. `DomainError::TierDegradation` was defined, tested, never constructed — removed

Same shape of problem: the variant's doc claimed *"the run command absorbs this and
still publishes something sane,"* but no code anywhere constructed it — only its own
test module did. It also duplicated coverage `SanityCheckFailed` (see below) already
provides at the one place a tier actually falls back to `SafeFallback` due to a failed
sanity check. Removed as redundant dead code rather than force-fitting it somewhere it
didn't precisely belong (`run.rs`'s other fallback path — `compute_path` failing
outright — doesn't know which tier it *would* have published, so `from`/`to` fields
would have been fabricated, not accurate).

### 3. `DomainError::SanityCheckFailed` was defined, tested, never constructed — fixed by wiring it in

Unlike the two findings above, this variant is a precise, exact fit for real code that
already exists: `commands/run.rs`'s defense-in-depth check (the merged PATH string
missing `/usr/bin`, forcing `SafeFallback`) was logging a raw string via
`tracing::error!` instead of constructing the typed error its own doc comment described.
Fixed: the branch now builds `DomainError::SanityCheckFailed { path_summary }` (truncated
to 40 chars, consistent with the type's own privacy contract) and logs its `Display` via
`error = %sanity_err`. No test previously asserted the exact old string, so no test
needed updating for content — `run.rs`'s existing sanity-check test coverage (via
`domain::tier::SAFE_FALLBACK_PATH` assertions in `commands::run::tests`) still applies.

`DomainError::MergeConflict` is left as-is: its doc comment already honestly states
*"Surfaced only in tests; production callers don't construct this"* — an intentional,
correctly-labeled completeness variant for `domain::tier::merge`, not a false integration
claim. Nothing to fix.

### 4. Unused dependency: `tracing-appender` — removed

`cargo machete` flagged it; `grep -rn "tracing_appender" src/` confirmed zero references.
`src/logging.rs` (T14) implemented its own `RotatingWriter`/`MakeWriter` instead of using
`tracing-appender`'s rolling-file appender, making the dependency genuinely dead weight.
Removed from `Cargo.toml`; `cargo machete` now reports clean, and the dependency count
dropped from 101 to 97 crates (removing its own transitive deps too).

### 5. `features.json` is a stale, unmaintained planning artifact — not fixed, documented

`features.json`'s own header describes it as generated from the wiggum plan (*"the plan
is the source of truth; AGENTS.md, PROGRESS.md, features.json, and tasks/ are all
derived from it"*). It still shows every task, including all 21 already completed and
verified, as `passes: false` with every criterion failing — because nothing since the
initial scaffold has ever regenerated or hand-updated it. `PROGRESS.md` is the actual,
continuously-maintained source of truth for completion status throughout this project
(every task from T01 onward updated it). Left `features.json` alone rather than
hand-editing a file explicitly documented as tool-generated — the honest fix is a
process note, not a manual edit that the next real regeneration would just overwrite.

### Minor, non-actionable observations

- `deny.toml`'s license allowlist includes `Zlib`, which no current dependency in the
  tree actually uses (`cargo deny check` reports it as an "unmatched license allowance"
  warning, not a failure). Harmless over-provisioning for a license allowlist — common
  and deliberate practice, not a wiring gap. Left as-is; not this task's scope (T03).
- `src/ports/plist.rs`'s `PlistDoc` (the parsed-plist marker type) is returned by
  `Plist::parse` but its `bytes` field is never read by `install.rs` — the call site only
  cares whether parsing succeeded (`?`), discarding the `Ok` payload. This is normal for
  a validate-only call, not a sign of missing wiring.

## Verified clean (no gaps found)

- **All five CLI subcommands are dispatched.** `src/cli.rs`'s `Cli::run` match arm covers
  `Run`, `Print`, `Install`, `Uninstall`, `Status` — traced against `src/commands/mod.rs`'s
  five `pub mod` declarations, all five are reachable from `main.rs`.
- **All three port traits have a real adapter constructed and wired.** `main.rs`
  constructs `SystemEnv::from_env()`, `SystemLaunchctl::new(...)`, `SystemPlist::new()`
  and threads all three (plus `LogBuffer`) into `cli.run(...)` — confirmed via
  `grep -n "SystemEnv\|SystemLaunchctl\|SystemPlist" src/main.rs`.
- **Every module declared in every `mod.rs` is real, non-stub code** — `adapters/`,
  `commands/`, `domain/`, `ports/` all have every `pub mod` entry backed by a file with
  real implementation and tests, confirmed by direct inspection of all four `mod.rs`
  files and `src/lib.rs`'s top-level re-exports.
- **No `#[allow(dead_code)]` or other dead-code suppressions anywhere** —
  `grep -rn "allow(dead_code)" src/` returns nothing; `cargo build` produces zero warnings.
- **`cargo machete`**: clean (after removing `tracing-appender`).
- **`cargo deny check`**: `advisories ok, bans ok, licenses ok, sources ok`.
- **End-to-end integration coverage exists at multiple levels**: `tests/cli.rs` exercises
  the compiled binary's argument parsing and dispatch for all five subcommands;
  `commands::install::tests::real_adapters_end_to_end_against_stub_launchctl` exercises
  the full install pipeline against the *real* `SystemLaunchctl`/`SystemPlist` adapters
  (stub launchctl script, not mocks); T20 additionally verified the entire chain live
  against this real machine's actual `launchd` session (`docs/e2e-verification.md`).

## Preflight after fixes

```
cargo build --workspace        → clean, 0 warnings
cargo test --workspace         → 110 passed, 1 ignored (4 suites)
cargo clippy (full nick.md profile) → No issues found
cargo audit                    → 97 crates scanned, no vulnerabilities
cargo machete                  → no unused dependencies
cargo deny check               → advisories ok, bans ok, licenses ok, sources ok
```
