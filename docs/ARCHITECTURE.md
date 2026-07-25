# Architecture

Reference document, not a tutorial. For behavior and usage, see
[../README.md](../README.md).

## Single-crate binary

This is one Cargo crate, not a workspace — there is no `./crates/`
directory. The binary surface is small (five subcommands) and the domain
logic is small (a PATH builder and a tier-selection function), so a `src/`
tree at the repo root is the minimum practical layout.

The internal module layout still follows collapsed hexagonal / DDD-lite
(`domain/`, `ports/`, `adapters/`, `commands/` as distinct modules inside
`src/`) even though everything shares one crate. The symmetry is deliberate:
if the domain and ports ever need to be reused by something other than this
binary, extracting them into a `dev-path-core` library crate is a mechanical
move, not a redesign.

## `src/` tree

```
src/
  adapters/
    homebrew.rs           — keg-only Homebrew formula discovery (pure fs, no subprocess)
    login_capture.rs      — login-shell PATH capture with hard timeout
    mod.rs
    system_env.rs         — real Env impl; the only module that reads std::env
    system_launchctl.rs   — real Launchctl impl; the only module that shells out to launchctl
    system_plist.rs       — real Plist impl; the only module that shells out to plutil
  commands/
    install.rs
    mod.rs
    print.rs
    run.rs
    status.rs
    uninstall.rs
  domain/
    error.rs               — DomainError (thiserror)
    mod.rs
    path.rs                 — pure PATH builder (build_path, read_extra_paths, join_path)
    tier.rs                 — Tier enum, merge(), select_tier(), SAFE_FALLBACK_PATH
  ports/
    env.rs                   — Env trait + MockEnv (consumer-owned: declared here, not in adapters/)
    launchctl.rs             — Launchctl trait + MockLaunchctl
    mod.rs
    plist.rs                 — Plist trait + MockPlist
  cli.rs                     — clap derive skeleton, dispatch
  lib.rs
  logging.rs                 — tracing subscriber + atomic log rotation
  main.rs                    — binary entry, adapter construction, wiring only
```

`domain/` is pure: no `std::env`, no `std::process`, no file writes (only
read-only `fs::metadata` existence checks in `path.rs`). `adapters/` is where
every side effect lives, one adapter per external system. `commands/`
orchestrates domain + ports into the five subcommands. `cli.rs`/`main.rs` do
wiring only — argument parsing, adapter construction, dispatch — no
business logic.

## Consumer-owned ports

`Env`, `Launchctl`, and `Plist` are traits declared in `src/ports/`, which is
the module the command handlers (`src/commands/`) import from — the
*consumer* of each trait owns its declaration, not the adapter that
implements it. `adapters/system_env.rs`, `adapters/system_launchctl.rs`, and
`adapters/system_plist.rs` implement these traits; they do not re-export
them, and nothing outside those three files is permitted to shell out to
`launchctl` or `plutil` or read process environment variables directly.

Recording mock adapters (`MockEnv`, `MockLaunchctl`, `MockPlist`) live
alongside each trait in the same `ports/*.rs` file, behind
`#[cfg(any(test, feature = "test"))]`, not in `adapters/`. This keeps the
trait and its test double next to each other and keeps `adapters/` as
production-only code.

## The three-tier PATH cascade

`commands/run.rs::compute_path` is the single orchestration point. Each tier
is a fallback for the one above it; the chosen tier is logged (`tracing`,
JSON, target `dev_path::logs::run`) with the entry count and a blake3 hash of
the resulting PATH — never the PATH itself.

```
 1. login-plus-curated
    adapters::login_capture::capture_login_path(shell, timeout)
      -> `$SHELL -l -c 'printf %s "$PATH"'`, hard-killed on timeout,
         strictly validated (single line, non-empty, <8000 bytes,
         contains /usr/bin, restricted charset)
      -> on success: domain::tier::merge(captured, curated)
                    |
                    | capture fails / times out / fails validation
                    v
 2. curated-only
    domain::path::build_path(home, HOME_RELATIVE_CANDIDATES, extra-paths,
                              system_dirs)
      + adapters::homebrew::with_prefix(curated, homebrew_prefix)
        (keg-only opt/<formula>/bin dirs, then <prefix>/bin, <prefix>/sbin)
                    |
                    | compute_path errors outright, or a final sanity
                    | check finds /usr/bin missing from the result
                    v
 3. safe-fallback
    domain::tier::SAFE_FALLBACK_PATH (hardcoded constant)
```

`domain::tier::select_tier` decides between tier 1 and tier 2 based on the
*raw* login-shell capture result, not the merged output (the merged/curated
PATH always contains `/usr/bin` via the unconditional system directories, so
feeding it the merged result would break the tier-1-vs-tier-2 distinction).
Tier 3 is reached only from `commands/run.rs`'s own error handling and
defense-in-depth check, not from `select_tier`.

Full prose description of each tier, the curated candidate list, and the
Homebrew discovery mechanism: see [../README.md](../README.md#how-path-is-computed).

## Install / uninstall sequencing

`install` (`commands/install.rs`): validate rendered plist (parse always;
`plutil -lint` unless `DEV_PATH_SKIP_PLUTIL`) → copy binary (atomic,
`NamedTempFile` + `.persist()`) → back up any existing plist to `.bak` →
write new plist (atomic) → `bootout` (not-loaded tolerated) → `bootstrap` →
`kickstart` → poll `getenv PATH` (bounded retry, since `kickstart` returns
before the job finishes) to verify. Any failure from `bootstrap` onward
triggers rollback: restore `.bak` (or remove the plist on a fresh install)
and best-effort `bootout`.

`uninstall` (`commands/uninstall.rs`) reuses `install`'s own `LABEL`,
`default_prefix`, and `default_agent_dir` so the two commands can never
disagree about what belongs to an install: `bootout` → remove plist + `.bak`
+ prefix directory → always `unsetenv PATH`, even if nothing was installed.
`~/Library/Logs` is never touched by either command.
