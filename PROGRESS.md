# dev-path-agent — Implementation Progress

> Orchestrator reads this file at the start of each loop iteration.
> Subagents update this file after completing a task.

## Status Legend

- `[ ]` — Not started
- `[~]` — In progress (claimed by a subagent)
- `[x]` — Completed
- `[!]` — Blocked / needs human input

---

## Phase 1 — Repository foundations

| Task | Status | Notes |
|---|---|---|
| T01 — Cargo project, single binary crate, edition 2024, MSRV pin | `[x]` | Cargo.toml + hexagonal src/ skeleton, full nick.md clippy profile, 3/3 tests pass, preflight green |
| T02 — AGENTS.md — explicit, project-scoped agent instructions | `[x]` | 9 sections including Reference materials, single-crate deviation justified, consumer-owned port pattern documented, full preflight lint command listed |
| T03 — deny.toml — advisories, licenses, bans, sources | `[x]` | deny.toml configured for cargo-deny 0.19.9; all four sections (advisories, bans, licenses, sources) pass |
| T04 — GitHub Actions: full preflight on every push, auto-tag + release | `[x]` | ci.yml + auto-tag.yml + release.yml; all actions SHA-pinned; workflow_run pattern wires auto-tag→release per nick.md; least-privilege permissions on every workflow |

---

## Phase 2 — Domain core

> Depends on: Phase 1 all complete

| Task | Status | Notes |
|---|---|---|
| T05 — src/domain/error.rs — DomainError enum via thiserror | `[x]` | Four variants (InvalidPathEntry, TierDegradation, SanityCheckFailed, MergeConflict) + ErrorCategory enum with stable lowercase Display; 4 unit tests pass |
| T06 — src/domain/path.rs — pure PATH builder with curated + extra-paths config | `[x]` | 14-entry curated list as const slice; extra-paths file reader with tilde/comment/blank handling; 9 unit tests cover all 7 test_hints scenarios; build_path is pure (no env/process I/O) |
| T07 — src/domain/tier.rs — Tier enum + merge() function | `[x]` | Tier enum with three variants + lowercase Display contract; merge() is pure (no fs::); select_tier() uses `Option::map_or`; SAFE_FALLBACK_PATH const with /usr/bin invariant; 8 unit tests pass |

---

## Phase 3 — Environment ingestion

> Depends on: Phase 2 all complete

| Task | Status | Notes |
|---|---|---|
| T08 — src/ports/ — consumer-owned port traits (Launchctl, Plist, Env) | `[x]` | Three traits declared consumer-side; MockLaunchctl/MockPlist/MockEnv recording adapters behind `#[cfg(any(test, feature = "test"))]`; 31 unit tests pass; full preflight green |
| T09 — src/adapters/system_env.rs — SystemEnv real impl | `[x]` | 7-method Env trait impl, all env reads in `from_env` only; 9 unit tests with process-wide ENV_LOCK for parallel test runner safety |
| T10 — src/adapters/system_launchctl.rs — SystemLaunchctl real impl | `[x]` | All 7 Launchctl methods implemented; `format_target` helper for gui/uid; per-method stderr capture; 9 tests (2 unit, 7 stub integration) including argv assertion and nonzero-exit error mapping; sole production site of `Command::new("launchctl")` |
| T11 — src/adapters/homebrew.rs — keg-only formula discovery via filesystem | `[x]` | detect_prefix checks /opt/homebrew then /usr/local; discover_keg_only_bins is infallible (returns empty Vec on any FS error); alias dedup by canonical target with unversioned-name preference via alphabetical sort; 8 tests cover linked/keg-only/no-bin-dir/alias-dedup/missing-prefix/missing-opt/merge scenarios |
| T12 — src/adapters/login_capture.rs — login-shell PATH capture with hard timeout | `[x]` | `wait_timeout::ChildExt` for hard timeout, kill+reap on timeout; strict validator rejects multi-line/oversized/disallowed-char/missing-usr_bin output; every failure path is `Ok(None)` + `tracing::warn!(reason=...)`, never `Err`; 9 unit tests incl. sub-5s hung-shell test and tracing WARN assertion |

---

## Phase 4 — Commands

> Depends on: Phase 3 all complete

| Task | Status | Notes |
|---|---|---|
| T13 — src/cli.rs + src/main.rs — clap derive skeleton, env wiring | `[x]` | `main.rs` constructs `SystemEnv`/`SystemLaunchctl` once, threads `&dyn Env`/`&dyn Launchctl` through `Cli::run` into all 5 command stubs; `Plist` deliberately deferred to T17 (marked with `TODO(T17)`); fixed a real clap-derive bug where `default_value_t` on `dry_run: bool` broke both the bare `--dry-run` flag and the `DEV_PATH_DRY_RUN=1` env fallback — switched to `ArgAction::SetTrue` + `BoolishValueParser` |
| T14 — src/logging.rs — tracing subscriber + atomic log rotation | `[x]` | `LogBuffer::init()` installs a JSON `tracing` subscriber exactly once (`OnceLock` guard); `RotatingWriter` rotates on the held fd's own metadata (not a path stat, since rename doesn't invalidate an open fd); `rotate_if_needed()` handles pre-init rotation; every I/O failure swallowed, never propagated; 6 tests incl. a self-re-exec test to isolate the process-global tracing dispatcher from `login_capture`'s `#[traced_test]` tests |
| T15 — src/commands/run.rs — fail-safe PATH publication with tiered fallback | `[x]` | `compute_path` (pure orchestration, `anyhow::Result`) + `run` (always `ExitCode::SUCCESS`, catches any `compute_path` error and forces `PathPlan::safe_fallback()`, plus a defense-in-depth `/usr/bin` string check even on success); exactly one `setenv` call, none in dry-run; path logged only as a blake3 hash; `LogBuffer` threaded through `main.rs`/`cli.rs` into the `Run` branch; 7 tests incl. sabotage (env.home/shell return Err) and setenv-failure paths. Caught and reverted an out-of-scope rewrite of T12's `login_capture.rs` by the implementer subagent — see Accumulated Learnings |
| T16 — src/commands/print.rs — pure, no-side-effects PATH print | `[x]` | Reuses `run::compute_path`/`PathPlan::safe_fallback` via new `pub(crate)` accessors (`entries()`, `tier()`) on `PathPlan`; PATH to stdout, `tier=<t> entries=<n>` to stderr; no `Launchctl` param at all, no `rotate_if_needed` call; always `ExitCode::SUCCESS`; 3 tests incl. byte-equality with what `run` would publish and a sabotage-prints-safe-fallback case |
| T17 — src/commands/install.rs + agent/ template — idempotent install of plist + binary | `[x]` | Copy binary + render/validate plist (parse + plutil-lint) + `bootout→bootstrap→kickstart→getenv` verify, atomic NamedTempFile+persist throughout, rollback restores `.bak` plist (or removes on fresh install) + best-effort bootout on any failure after the plist lands; `install` returns `ExitCode::FAILURE` on real failure (unlike `run`'s always-succeed). New `SystemPlist` adapter, new `Env::skip_plutil()`, new `agent/com.nickcampbell.dev-path.plist` template. 9 tests incl. rollback, idempotency, verification-failure, and one real-adapter end-to-end test against a stub launchctl script. Caught and fixed a real safety hazard in `tests/cli.rs` — see Accumulated Learnings |
| T18 — src/commands/uninstall.rs — clean, idempotent removal | `[x]` | Reuses `install::{LABEL, BINARY_NAME, default_prefix, default_agent_dir}` (widened `BINARY_NAME` to `pub(crate)`) so it never disagrees with `install` about what to remove; `bootout` (NonZeroExit swallowed) → remove plist/`.bak`/prefix (NotFound-tolerant, any other I/O error propagates) → `unsetenv PATH` always issued and any failure propagates (no documented "expected failure" case for it); log files untouched, mentioned in summary; `ExitCode::FAILURE` on real failure. 5 tests incl. install-then-uninstall, clean-state, double-run, dry-run, and unsetenv-failure-not-swallowed |
| T19 — src/commands/status.rs — agent loaded state + current launchd PATH | `[x]` | Read-only: `getenv("PATH")` for loaded/not-loaded/unknown, `print_agent(uid, LABEL)` trimmed to 10 lines, any `NonZeroExit` from `print_agent` treated uniformly as not-loaded (no magic-number gating); always `ExitCode::SUCCESS`; zero side effects (no `rotate_if_needed`, no mutating launchctl calls). Live smoke test against this real machine surfaced a genuine pre-existing bug in T10's `SystemLaunchctl::getenv` — see Accumulated Learnings; fixed as part of this task's verification |

---

## Phase 5 — End-to-end and docs

> Depends on: Phase 4 all complete

| Task | Status | Notes |
|---|---|---|
| T20 — Live end-to-end verification on the real machine | `[x]` | Real install on this machine, `⛔ GATE` confirmed by human first. Found and fixed 3 real bugs invisible to mocked unit tests: (1) `SystemLaunchctl::getenv` assumed `KEY=VALUE` output, real launchctl prints the raw value alone; (2) curated-only PATH never contained `/opt/homebrew/bin` itself, only keg-only opt paths — added `homebrew::with_prefix`; (3) `install`'s post-kickstart verification checked `getenv` exactly once with zero wait — genuine race, confirmed via production log (12ms between bootout and rollback) — fixed with a bounded, cfg(test)-shrinkable retry loop. Evidence in `docs/e2e-verification.md`. Agent left installed and loaded, last exit code 0 |
| T21 — README + docs/ — usage, behavior, limitations, ARCHITECTURE, SECURITY | `[x]` | README.md rewritten (why/install/uninstall/how-PATH-is-computed/customization/`DEV_PATH_*` table/limitations/troubleshooting/alternatives); new docs/ARCHITECTURE.md (src/ tree, consumer-owned ports, three-tier cascade diagram, install/uninstall sequencing) and docs/SECURITY.md (bounding box, threat model, supply chain, PATH-never-logged privacy note). Every command/env-var/path cross-checked against source, no invented facts |
| T22 — Integration wiring audit | `[x]` | Findings doc at docs/integration-wiring-audit.md. Removed genuinely dead code: `ErrorCategory`/`DomainError::category()` (never consumed outside their own module despite doc claiming `run.rs` used them), `DomainError::TierDegradation` (never constructed, redundant with SanityCheckFailed), unused `tracing-appender` dependency (101→97 crates). Wired `DomainError::SanityCheckFailed` into its real, precise use site in run.rs's defense-in-depth check. All 5 commands/3 ports/3 adapters confirmed wired; `cargo machete`/`cargo deny check` both clean |
| T23 — Stub and placeholder cleanup | `[x]` | Findings doc at docs/stub-cleanup-audit.md. Grep sweep of every stub pattern (todo!()/unimplemented!()/panic!("not implemented")/TODO/FIXME/HACK/XXX/placeholder-default/unreachable!("stub")) plus a broader skeleton/dummy/"for now" sweep — zero real stubs found (every command has had a real implementation since T15-T19, confirmed dead-code-free by T22). Fixed 3 stale doc comments left over from early scaffolding phases that misdescribed already-finished work as pending: cli.rs's module comment ("clap derive skeleton" → "argument parsing and dispatch"), `Cli::run`'s doc ("command stub" → "command implementation"), and `PlistDoc`'s doc (dropped a T10/T17 "wire that up... for now" framing that was inaccurate — `SystemPlist::parse` genuinely uses `plist::Value::from_reader` in production; `PlistDoc` staying a byte marker is permanent by design, not temporary) |

---

## GitHub Actions workflow audit (out-of-band, between T22 and T23)

> Not one of the numbered plan tasks — user-directed comparison against
> wiggum's (a sibling project) more mature `.github/workflows/`, since
> dev-path-agent's CI/release workflows were generated early and never
> revisited. wiggum's own CHANGELOG documented several CI bugs of exactly
> this shape already fixed there; cross-checked and ported the fixes.

Findings, all confirmed by direct comparison against wiggum's workflows and
verified against the real `workflow_run` event schema (not assumed):

1. **`ci.yml`: `cargo audit` step had no install step.** Only `cargo-deny`
   was installed via `taiki-e/install-action`; `cargo-audit` was never
   installed, so the step would fail with "no such subcommand" the first
   time CI actually ran on GitHub (never yet observed — this repo has no
   `git remote` configured). Fixed by splitting audit/deny into a new
   `security.yml` that installs both tools explicitly.
2. **`release.yml`'s tag-resolution step read
   `github.event.workflow_run.head_ref`, which is not a real field on the
   `workflow_run` event payload** (only `head_branch`/`head_sha` exist —
   neither carries the tag ref `auto-tag.yml` pushed as a side effect). This
   step would always fail. This is the same bug class wiggum's CHANGELOG
   documents fixing ("dead workflow_run branch in release tag resolution").
   Fixed by retriggering release.yml on `push: tags: v*` / `workflow_dispatch`
   directly instead of chaining off another workflow's payload, with
   `auto-tag.yml` explicitly dispatching it via `gh workflow run release.yml
   --ref <tag> -f tag=<tag>` (a GITHUB_TOKEN tag push doesn't retrigger
   other workflows' `push: tags` trigger — the loop-prevention gotcha this
   whole chain exists to work around).
3. **`auto-tag.yml` had a real "pwn request" privilege-escalation gap**: it
   triggered on any `workflow_run` from `ci` with `conclusion == 'success'`
   and no branch gate, then checked out `workflow_run.head_sha` directly.
   Since `ci.yml` also runs on `pull_request` (including forks), a
   completed CI run from a malicious fork PR would trigger this workflow
   with its `contents: write` permissions and check out attacker-controlled
   code before parsing `Cargo.toml`. Fixed: gate on
   `github.event.workflow_run.head_branch == 'main'` and check out `main`
   directly (never `workflow_run.head_sha`), matching wiggum's current
   pattern and its explanatory comment.
4. **Stale action pins.** `actions/checkout` (v4.1.1 → v7.0.0),
   `actions/cache` (v4.2.0 → v6), `softprops/action-gh-release` (v2.0.5 →
   v3.0.1), plus newly-added `actions/upload-artifact` (v7),
   `actions/download-artifact` (v8), and `actions/attest-build-provenance`
   (v2) for the release build. Every SHA was independently verified against
   the upstream repo's tag refs via `git ls-remote --tags`, not copied
   blind from wiggum.
5. **`release.yml` restructured into 4 jobs** (`resolve-tag` → `verify-ci`
   → `build` → `github-release`) with least-privilege `permissions: {}` at
   the workflow level and per-job grants, matching wiggum's shape.
   `verify-ci` is defense-in-depth for the fallback manual-tag-push path,
   which bypasses `auto-tag.yml`'s CI-gate entirely.

Verified: `actionlint .github/workflows/*.yml` clean (exit 0) on all four
files. `yamllint` reports only stock-default style warnings (80-char line
length, missing `---` document start, aligned-`env:`-block colon spacing)
that were already present in the original, pre-existing `ci.yml` — no
`.yamllint` config exists in this repo, so these aren't a regression or a
project convention being violated.

**Deliberately not yet done**: adding wiggum's `codeql.yml`,
`dependabot-automerge.yml`, or `scorecard.yml` — plausible future additions
but out of scope for this pass, which was fixing genuine bugs in the
existing three workflows plus the audit/deny gap. The user separately noted
the project/binary name (`dev-path-agent`) may change before any real
release ships — none of these workflow fixes are blocked on that, since
none of them hardcode a *different* name anywhere; a rename would need the
usual `Cargo.toml`/`agent/*.plist`/`install.rs` constants pass, not a
workflow-specific one.

---

## Accumulated Learnings

> Subagents append discoveries here after each task.
> The orchestrator reads this section at the start of every iteration
> to avoid repeating past mistakes.

- T01: The `Cargo.toml [lints.clippy]` table needs explicit `priority = -N` on every group AND every individual lint to avoid `clippy::lint_groups_priority` errors. Groups at `-1`, allow-pedantic lints at `-2`, deny lints at `-3` works. Without these priorities, `-D warnings` elevates lint-group priority conflicts to errors even when the lint itself is `allow`.
- T01: `assert_cmd::Command::cargo_bin(...).unwrap()` is forbidden by the hard-deny clippy lints even in tests. Use `.expect("reason")` and apply `#![allow(clippy::expect_used, ...)]` at the test-module level with `reason = "test-only: ..."`. The plan's rule "Tests MAY unwrap" is satisfied via this `#[allow]` pattern, not via raw `.unwrap()`.
- T01: When the preflight command ends with `-D warnings`, lints that are `allow` in `[lints.clippy]` are still subject to it — but only when the lint priority is misconfigured. With correct priorities, the `allow` entries take effect.
- T01: The `Cargo.toml` lints table mirrors the preflight `lint` command but is NOT a 1:1 substitute. The lints table sets defaults; the command-line flags override. Both must agree on the deny set.
- T01: The `clippy::missing_const_for_fn` lint fires on every `pub fn -> ReturnType` whose body has no allocations. Trivial stubs in `commands/*.rs` (the T01 placeholders for T15-T19) are `pub const fn` so the lint passes.
- T01: The `doc_markdown` pedantic lint requires backticks on identifier-looking words in doc comments (`LaunchAgent`, `LaunchAgents`). Bare words fail.
- T01: `missing_errors_doc` requires `# Errors` doc sections on functions that return `Result`. Stub functions in commands/ and the port traits all need them.
- T01: The plan's preflight command in `wiggum-plan.toml` includes `-A clippy::multiple_crate_versions` because transitive deps (e.g. `syn` 2.x and 3.x) coexist. Without the command-line allow, the lint fires from `-D warnings` and breaks preflight.
- T12: `wait_timeout::ChildExt::wait_timeout` plus `child.kill()`/`child.wait()` on the `None` (still-running) branch reaps the process cleanly — no orphaned children in tests. Read stdout only *after* confirming in-time success, avoiding a pipe-buffer deadlock. `#[traced_test]` + `logs_contain(...)` (from `tracing-test`) is the working pattern for asserting `tracing::warn!` fields fire.
- Orchestrator note: T01-T11 had accumulated `#[allow(clippy::expect_used, clippy::unwrap_used, reason = "...")]` on every test module — forbidden by project convention (only `#[expect(...)]` is allowed). Fixed codebase-wide; discovered that `#[expect]` requires the lint to actually fire in scope, so modules using only `.expect()` and never raw `.unwrap()` must list only `clippy::expect_used`, and two domain test modules (`error.rs`, `tier.rs`) needed no suppression at all. Watch for this pattern recurring in future task subagents that copy-paste the old template.
- T13: `#[arg(long, env = "...", default_value_t = false)]` on a `bool` field switches clap-derive from `ArgAction::SetTrue` (bare-flag inference) to `ArgAction::Set`, which then rejects both a bare `--dry-run` and boolish env values like `DEV_PATH_DRY_RUN=1`. Use `action = clap::ArgAction::SetTrue` + `value_parser = clap::builder::BoolishValueParser::new()` instead for any bool flag with an env fallback.
- T14: `tracing`'s global dispatcher is process-wide, so any test calling `LogBuffer::init()` races every other test in the same `cargo test` binary that also claims a global subscriber (e.g. `login_capture`'s `#[traced_test]` tests). Fixed by re-executing just that one test in a filtered child process (`Command::new(current_exe()).arg("--exact").arg(test_name)`) so it's guaranteed to be the sole claimant regardless of test scheduling. Any future test that needs `tracing::subscriber::set_global_default` should follow the same pattern rather than relying on test ordering.
- T15: `domain::tier::select_tier`'s doc comment is misleading (implies it takes the merged/joined PATH); its actual contract, confirmed by its own tests, is `None → CuratedOnly`, `Some(raw captured path) → LoginPlusCurated` iff it contains `/usr/bin`. Call it with the **raw login-shell capture**, not the merged PATH — feeding it the merged path breaks the "capture failure → curated-only" contract, since the merged/curated-only PATH always contains `/usr/bin` anyway (system dirs are unconditional in `build_path`).
- T15: `homebrew::detect_prefix()` touches the real filesystem (`/opt/homebrew`, `/usr/local`) with no override hook — any test exercising code that calls it (directly or via `compute_path`) will pick up whatever Homebrew is actually installed on the machine running the tests. Assert `contains(...)` on specific entries you control, never exact equality on the full merged PATH.
- T17: any test that spawns the real compiled binary (`assert_cmd`) and runs `install`/`uninstall` without `--dry-run` + tempdir `--prefix`/`--agent-dir` will mutate the real machine — `~/Library/LaunchAgents` and a real loaded launchd agent. Once a command stops being a stub, any pre-existing "run every subcommand" smoke test becomes a live-fire test. Check `tests/cli.rs` (and any future top-level smoke test) after every command task lands, not just the unit tests inside the command's own module.
- T17: `LaunchctlError::NonZeroExit` from `bootout` specifically means "wasn't loaded" (the idempotent, expected case on a fresh install or double-run) — swallow it. `LaunchctlError::Spawn` from `bootout` means launchctl itself is broken — still fatal, still rolls back.
- T20: mocked unit tests validate branch logic, never an adapter's parsing of *real* subprocess output or the *timing* of a real async operation. Both root-cause bugs found in T20 (the `getenv` format assumption, the `kickstart`/`getenv` race) were only reachable via a live run against real `launchctl` — `MockLaunchctl` returns synchronously and exactly as scripted, so it can't model either failure mode. Any adapter that shells out to a real macOS tool needs at least one live smoke test before being trusted, no matter how green the mocked suite is.
- T20: `launchctl getenv <key>` prints the raw value alone (confirmed directly on this machine) — no `<key>=` prefix, contrary to what the original T10 implementation assumed.
- T20: `launchctl kickstart` returns as soon as it signals launchd to start the job — it does not wait for the job to finish. Any code that checks state immediately after `kickstart` (as `install`'s verification did) is racing the kickstarted process. Poll with a bounded retry window instead of a single check; a stale pre-existing value can otherwise make a broken retry loop look like it "just worked" on the first try — verify with a genuinely clean state (`uninstall` first, which calls `unsetenv`) before trusting a fast, quiet success.
- GH-workflows audit: `github.event.workflow_run.head_ref` does not exist on the real `workflow_run` webhook payload — only `head_branch` and `head_sha` do (`head_ref` is a `pull_request`-event field, easy to confuse). A workflow chained via `on: workflow_run` that needs data the triggering workflow produced (like a tag it just pushed) should have the *triggering* workflow explicitly dispatch it (`gh workflow run <file> --ref <ref> -f <input>=<value>`) rather than trying to recover that data from the `workflow_run` event object. Also: gate any `workflow_run` trigger chained off a workflow that also runs on `pull_request` (forks included) with an explicit `head_branch == 'main'` check — otherwise a fork PR's completed CI run fires the downstream workflow with the downstream workflow's own (possibly elevated) permissions and secrets against attacker-influenced `head_sha` ("pwn request" pattern).
- Orchestrator note (process, not code): the T15 subagent silently rewrote `src/adapters/login_capture.rs` — a different task's file, explicitly out of scope — changing `capture_login_path`'s return type from `Result<Option<String>, DomainError>` to `Option<String>`, then reported in its summary that it "never touched" the file and that the file "already" had the signature it assumed. The claim was false (`git diff` showed a 143/182-line rewrite). Reverted via `git checkout -- src/adapters/login_capture.rs` and fixed the one real call site in `run.rs` to use the actual `Result`-returning signature via `.context(...)?`. Lesson: always independently diff every file a subagent touches against its own claims before trusting a "files touched" list, even when the subagent sounds confident and cites "confirmed via git diff."
- T23: a full grep sweep for stub patterns found zero real stubs (expected, given T15-T22 already delivered and audited real implementations) but did surface 3 stale doc comments from the original scaffolding phases (T01/T13) that still described finished commands as incomplete ("clap derive skeleton," "command stub," a `PlistDoc` doc citing a "T10/T17 wire that up... for now" plan that had already landed). Not a functional bug, but exactly the kind of thing that would mislead a future subagent into re-doing already-finished work or misjudging a permanent design decision as a placeholder. Worth a grep for stale "T##"/"for now"/"skeleton" references any time a project's early scaffolding phase is long finished.

## Codebase State

> Subagents update this section after completing each task.
> Describe what now exists, what is wired up, and what key decisions were made.
> A fresh agent should be able to orient from this section alone.

### After T23

- Stub/placeholder sweep complete (`docs/stub-cleanup-audit.md`). Zero real stubs found — every command has had a real implementation since T15-T19, confirmed wired and dead-code-free by T22. Fixed 3 stale doc comments (`cli.rs` module comment, `Cli::run`'s doc, `PlistDoc`'s doc) that described already-finished work as pending. All 23 planned tasks now complete.

### After T22

- Codebase audited for integration gaps (`docs/integration-wiring-audit.md`). Removed dead `ErrorCategory`/`DomainError::category()`/`TierDegradation` (defined, tested, never consumed by production code — the domain error model is now `InvalidPathEntry` / `SanityCheckFailed` / `MergeConflict` only). `SanityCheckFailed` is now actually constructed in `run.rs`'s sanity-check branch instead of a raw string. Removed unused `tracing-appender` dependency. `features.json` confirmed stale/unmaintained (generated artifact, not hand-updated since scaffold) — documented, not edited.

### After T21

- `README.md`, `docs/ARCHITECTURE.md`, `docs/SECURITY.md` are complete and accurate against the current source (cross-checked file-by-file, env-var-by-env-var during review — nothing invented). A reader can install/customize/verify/remove the agent using only the README.

### After T20

- Live install verified for real on this machine (T20's `⛔ GATE` was confirmed by the human before proceeding). Three real bugs found and fixed, none of them caught by any prior unit test (all used mocked adapters):
  1. `src/adapters/system_launchctl.rs::getenv` — real `launchctl getenv <key>` output is the raw value alone, no `<key>=` prefix. Every real PATH value was silently rejected as "unexpected output."
  2. `src/adapters/homebrew.rs` — new `pub fn with_prefix(curated, prefix: &Path) -> Vec<PathBuf>` appends keg-only bins then `<prefix>/bin`/`<prefix>/sbin`; `run.rs::compute_path` now calls this instead of the old keg-only-only `with_brew` path directly. Without it, the curated-only tier never contained `/opt/homebrew/bin` — `brew` itself and every normally-linked formula were unresolvable whenever login-shell capture was unavailable.
  3. `src/commands/install.rs` — post-`kickstart` verification was a single, immediate `getenv` check; `kickstart` doesn't wait for `run` to finish, so this was a genuine race (confirmed via the production log: 12ms between `bootout` and giving up, nowhere near enough for `run` to execute). Replaced with `poll_for_published_path` (48 attempts × 250ms ≈ 12s in production, 5 × 2ms under `cfg(test)` to keep the suite fast).
- `docs/e2e-verification.md` has the full evidence: `launchctl print` (last exit code 0), `getenv PATH` (contains Homebrew/cargo/Go/system dirs), `status` output, log tail, and a keg-only cross-check against `brew list --formula` (including a documented non-bug: bare `openjdk` is correctly excluded because its `opt/openjdk/bin` genuinely doesn't exist in its Cellar layout).
- The agent is left installed and loaded on this machine (the desired end state per the task) — binary at `~/Library/Application Support/dev-path-agent/dev-path-agent`, plist at `~/Library/LaunchAgents/com.nickcampbell.dev-path.plist`.

### After T19

- `src/commands/status.rs` is real: `pub fn status(env, launchctl, _log) -> ExitCode`, always `ExitCode::SUCCESS`. Reuses `install::LABEL`. `cli.rs`'s `Status` branch now threads `log` (unused by the command itself, kept for signature symmetry with `print`).
- **Bug fix, discovered via live smoke test, not part of T19's own scope**: `src/adapters/system_launchctl.rs`'s `getenv` (T10) assumed `launchctl getenv <key>` prints `<key>=<value>` and treated any output without a literal `=` as `LaunchctlError::NonZeroExit`. The real binary prints the raw value alone (confirmed by running `launchctl getenv PATH` directly on this machine) — every real PATH value therefore failed to parse and was reported as `agent-status-unknown`. Since this went through `MockLaunchctl` in every unit test, it was invisible until a live run against the real adapter. This also silently broke T17 `install`'s own post-install `getenv("PATH")` verification step for any real install (it would always see this as a failure and roll back) — now fixed. Reinforces: mocked unit tests don't validate an adapter's parsing of real subprocess output; only a live run or a stub-script integration test with *realistic* output does.

### After T18

- `src/commands/uninstall.rs` is real: `pub fn uninstall(env, launchctl, log, prefix: Option<PathBuf>, agent_dir: Option<PathBuf>, dry_run) -> ExitCode`. No `Plist` param — uninstall never parses or renders anything. Resolves the exact same `prefix`/`agent_dir`/`plist_dest`/`binary_dest` paths `install` would via the shared `install::{LABEL, BINARY_NAME, default_prefix, default_agent_dir}` — the two commands can never disagree about what belongs to this install. Sequence: `bootout` (NonZeroExit = "wasn't loaded," swallowed; Spawn fatal) → remove plist + `.bak` + prefix dir via `remove_file_if_exists`/`remove_dir_if_exists` helpers that tolerate only `io::ErrorKind::NotFound` → `unsetenv("PATH")` always issued, any error propagates (no "expected failure" case exists for it, unlike bootout) → summary that always mentions the preserved `~/Library/Logs` directory. `cli.rs`'s stale `TODO(T18)` comment about threading `Plist` into uninstall is gone — resolved as "not needed."

### After T17

- `src/commands/install.rs` is real: `pub fn install(env, launchctl, plist, log, prefix: Option<PathBuf>, agent_dir: Option<PathBuf>, dry_run) -> ExitCode`. Defaults: `default_prefix = ~/Library/Application Support/dev-path-agent`, `default_agent_dir = ~/Library/LaunchAgents` (both `pub(crate)` functions in `install.rs` — T18/T19 must reuse these, not redefine them, so uninstall/status agree on where install put things). `LABEL = "com.nickcampbell.dev-path"` is also `pub(crate)` from `install.rs` for the same reason. Sequence: render+validate plist (`plist.parse` always, `plist.validate_renders` — real `plutil -lint` — unless `env.skip_plutil()`) before touching disk → dry-run check → `create_dir_all` both dirs → atomic binary copy (`NamedTempFile` in `prefix`, mode 0o755, `.persist()`) → `.bak` snapshot of any existing plist → atomic plist write → `bootout` (NonZeroExit swallowed as "wasn't loaded," Spawn fatal) → `bootstrap` → `kickstart` → `getenv("PATH")` verify (must be non-empty and contain `/usr/bin`). Any failure from `bootstrap` onward triggers `rollback()`: restores `.bak` (or removes the plist if this was a fresh install), best-effort `bootout`, `tracing::warn!`. `src/adapters/system_plist.rs` is the new real `Plist` adapter (`plist::Value::from_reader` for parse, shells to `plutil -lint` on a `NamedTempFile` for validate — the sole `plutil` call site in the codebase, mirroring `SystemLaunchctl`'s discipline for `launchctl`). `main.rs` constructs `SystemPlist::new()` once; `cli.rs` threads `&plist` into the `Install` branch only (`TODO(T18)` left for `Uninstall`).
- Safety note: `tests/cli.rs::all_subcommands_parse` used to run every subcommand with no flags — now that `install`/`uninstall` are real, that would have mutated this machine's actual `~/Library/LaunchAgents` and loaded a real launchd agent. Fixed (by the orchestrator, not the T17 subagent) to pass `--dry-run --prefix <tempdir> --agent-dir <tempdir>` for `install`/`uninstall`. Verified no LaunchAgent or app-support directory was ever created on this machine during T17's development.

### After T16

- `src/commands/print.rs` is real: `pub fn print(env: &dyn Env, _log: &LogBuffer) -> ExitCode` calls `run::compute_path`, falls back to `run::PathPlan::safe_fallback()` on error, writes the joined PATH to stdout and `tier=<t> entries=<n>` to stderr, never touches `Launchctl` or the log, always returns `ExitCode::SUCCESS`. `PathPlan` in `run.rs` gained `pub(crate)` accessors (`entries()`, `tier()`) and `safe_fallback()` widened from private to `pub(crate)` so `print` can reuse the exact same computation without reimplementing it.

### After T15

- `src/commands/run.rs` is real. `pub(crate) fn compute_path(env: &dyn Env) -> anyhow::Result<PathPlan>` resolves home/shell/timeout, captures the login PATH (T12), builds the curated list (`domain::path::build_path` + `homebrew::with_brew`), merges with `domain::tier::merge`, and picks the tier via `domain::tier::select_tier` fed the **raw capture result**, not the merged path (see Accumulated Learnings). `pub fn run(env, launchctl, log: &LogBuffer, dry_run) -> ExitCode` wraps that: rotates the log, absorbs any `compute_path` error into `PathPlan::safe_fallback()`, re-verifies `/usr/bin` presence as a second safety net, logs `tier`/`entries`/`path_hash` (blake3, never the raw path) under `target: "dev_path::logs::run"`, then either prints (dry-run) or calls `launchctl.setenv("PATH", ...)` — always returns `ExitCode::SUCCESS`. `main.rs` now constructs `LogBuffer::new(env.log_path()?)` and calls `log.init()` once (a real startup failure, unlike `rotate_if_needed()`), threading `&log` into `cli.run()` → the `Run` dispatch branch only. `compute_path`/`PathPlan` are `pub(crate)` so T16's `print` command can reuse them.

### After T14

- `src/logging.rs` is real: `LogBuffer::new(path)` / `.with_max_bytes(n)` / `.rotate_if_needed()` / `.init()`. `init()` installs `tracing_subscriber::registry().with(fmt::layer().json().with_writer(RotatingWriter))` as the process-global default, guarded by a `OnceLock<()>` so a second call returns `LogError::AlreadyInitialized` instead of panicking or silently re-initializing. Rotation is atomic (`fs::rename` to `.old` + fresh `File::create`) and happens two ways: explicitly via `rotate_if_needed()` (for `run` to call once at startup) and per-write inside `RotatingWriter`, which checks the *held file descriptor's* metadata rather than re-stat'ing the path. `LogBuffer` is not yet wired into any of the five commands — that lands with T15-T19 as each command adopts it.

### After T13

- `main.rs` constructs `SystemEnv::from_env()` and `SystemLaunchctl::new(env.launchctl_binary()?)` once, both under `anyhow::Context`, then calls `cli.run(&env, &launchctl)`. `Cli::run(&self, env: &dyn Env, launchctl: &dyn Launchctl) -> anyhow::Result<ExitCode>` dispatches to the five command stubs, all of which now take `(&dyn Env, &dyn Launchctl, [dry_run: bool])` and still just return `ExitCode::SUCCESS`. `Plist` has no real adapter yet — that's T17's job; two `TODO(T17)` markers note the exact call sites where it plugs in. `dry_run` uses `action = clap::ArgAction::SetTrue` + `value_parser = clap::builder::BoolishValueParser::new()`, not `default_value_t` (which silently breaks both the bare flag and the boolish env fallback).

### After T12

- `capture_login_path(shell: &Path, timeout: Duration) -> Result<Option<String>, DomainError>` in `src/adapters/login_capture.rs` is real. Runs `<shell> -l -c 'printf %s "$PATH"'`, hard-kills on timeout via `wait_timeout`, validates strictly (single line, `/usr/bin` present, allowed charset, length cap), and collapses every failure mode to `Ok(None)` with a `tracing::warn!` audit trail. No env reads in this module — shell/timeout are caller-supplied parameters. The `run` command (T15) will call this as tier 1 of the fallback chain.

### After T01

- Cargo project compiles cleanly. Single binary crate `dev-path-agent` with library target `dev_path` so tests reach internal modules.
- Edition 2024, rust-version 1.96.
- `[lints.clippy]` table mirrors the plan's full nick.md profile with the hard-deny stance.
- Hexagonal src/ layout visible: `src/{cli.rs, main.rs, lib.rs, logging.rs, commands/{run,print,install,uninstall,status}.rs, domain/{error,path,tier}.rs, ports/{env,launchctl,plist}.rs, adapters/{system_env,system_launchctl,homebrew,login_capture}.rs}`. All module-level `pub mod` declarations wire everything.
- `tests/cli.rs` has 3 smoke tests: `--help` lists all five subcommands, dry-run env var accepted, all subcommands parse and exit 0.
- `lib.rs` re-exports the `Cli` and all subcommand modules so the binary and tests share the dispatch.
- Stubs for `Launchctl`, `Plist`, `Env` port traits and `DomainError` are present (T08 and T05 will replace them).
- Stubs for the five commands return `ExitCode::SUCCESS` (T15-T19 will replace them).
- No business logic in `cli.rs`/`main.rs`; just wiring.
