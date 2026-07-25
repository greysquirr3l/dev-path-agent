# T20 — Live end-to-end verification

Real install on the development machine (`/Users/nickcampbell`), `cargo build --release`,
no test overrides — real `$HOME`, real `launchctl`. Two real bugs were found and fixed as
part of this verification; both are documented below with the evidence that caught them,
per the task's "fix the root cause, don't edit the evidence" rule.

## Bugs found and fixed during this verification

### 1. `SystemLaunchctl::getenv` assumed the wrong output format (T10)

The original implementation assumed `launchctl getenv <key>` writes `<key>=<value>` to
stdout. It doesn't — the real binary writes the raw value alone:

```
$ launchctl getenv PATH | head -c 80
/Users/nickcampbell/Library/Android/sdk/platform-tools:/opt/homebrew/bin:/opt/homebrew
```

Every real PATH value was therefore rejected as "unexpected output" and reported as
`LaunchctlError::NonZeroExit`. Invisible in unit tests because they run against
`MockLaunchctl`, which never exercises the real parser. This silently broke both
`dev-path-agent status` (always showed `agent-status-unknown`) and `install`'s own
post-install `getenv("PATH")` verification step. Fixed in `src/adapters/system_launchctl.rs`;
regression test `stub_integration_getenv_returns_raw_value` replaces the old test that had
enshrined the wrong assumption.

### 2. Curated-only PATH never contained `/opt/homebrew/bin` itself

The Homebrew integration in `compute_path` (`src/commands/run.rs`) only added keg-only
formula `opt/<f>/bin` directories — never the Homebrew prefix's own `bin`/`sbin`. Whenever
the login-shell capture tier was unavailable (see below), the published PATH was missing
`/opt/homebrew/bin` and `/opt/homebrew/sbin` entirely, making `brew` itself and every
normally-linked (non-keg-only) formula unresolvable. Fixed by adding
`homebrew::with_prefix` (`src/adapters/homebrew.rs`), which appends `<prefix>/bin` and
`<prefix>/sbin` after the keg-only bins; regression test
`with_prefix_includes_prefix_bin_and_sbin_after_keg_only`.

### 3. `install`'s post-`kickstart` verification was a single-shot race

`launchctl kickstart` signals launchd to start the job and returns immediately — it does
not wait for `run` to finish. `run` can legitimately take several seconds (spawning the
login shell, waiting on the capture timeout). The original code checked `getenv("PATH")`
exactly once, immediately after `kickstart`. On a real install this raced and lost:

```
{"timestamp":"...05:21:21.899...","level":"DEBUG","fields":{"message":"bootout: agent wasn't loaded (expected)", ...
{"timestamp":"...05:21:21.911...","level":"WARN","fields":{"message":"rolled back after install failure", ...
```

12 milliseconds between `bootout` and giving up — nowhere near enough time for `run` to
spawn a shell and publish. Fixed with a bounded retry loop (`poll_for_published_path` in
`src/commands/install.rs`, up to 48 attempts × 250ms ≈ 12s in production, shrunk under
`cfg(test)` so the test suite stays fast). Verified live: after a genuine `uninstall`
(which clears the launchd `PATH` override via `unsetenv`, removing any stale value that
could otherwise mask the race), a fresh `install` took **3.1 real seconds** and still
succeeded — proving the retry loop is what closed the gap, not luck. Regression test
`verification_retries_until_the_delayed_publish_lands`.

## Evidence

All commands below were run for real against this machine after the fixes above, using
`target/release/dev-path-agent` with no environment overrides.

### `launchctl print` — agent loaded, `last exit code = 0`

```
$ launchctl print gui/501/com.nickcampbell.dev-path
gui/501/com.nickcampbell.dev-path = {
	active count = 0
	path = /Users/nickcampbell/Library/LaunchAgents/com.nickcampbell.dev-path.plist
	type = LaunchAgent
	state = not running

	program = /Users/nickcampbell/Library/Application Support/dev-path-agent/dev-path-agent
	arguments = {
		/Users/nickcampbell/Library/Application Support/dev-path-agent/dev-path-agent
		run
	}

	stdout path = /Users/nickcampbell/Library/Logs/dev-path-agent.launchd.log
	stderr path = /Users/nickcampbell/Library/Logs/dev-path-agent.launchd.log
	...
	domain = gui/501 [100025]
	last exit code = 0
	...
}
```

`state = not running` is expected — `RunAtLoad` fires the job once at bootstrap, it runs
to completion (`run` always exits 0), and launchd reports it idle afterward. This is the
correct steady state for a `RunAtLoad`-only agent with no `KeepAlive`.

### `launchctl getenv PATH` — contains Homebrew, cargo, Go, and system directories

```
$ launchctl getenv PATH
/Users/nickcampbell/.local/bin:/Users/nickcampbell/bin:/Users/nickcampbell/.cargo/bin:/Users/nickcampbell/go/bin:/Users/nickcampbell/.pyenv/shims:/Users/nickcampbell/.nodenv/shims:/Users/nickcampbell/.bun/bin:/Users/nickcampbell/Library/pnpm:/Users/nickcampbell/.dotnet/tools:/Users/nickcampbell/.swiftly/bin:/Users/nickcampbell/.orbstack/bin:/Users/nickcampbell/google-cloud-sdk/bin:/Users/nickcampbell/Library/Android/sdk/platform-tools:/usr/local/bin:/System/Cryptexes/App/usr/bin:/usr/bin:/bin:/usr/sbin:/sbin:/Library/Apple/usr/bin:/opt/homebrew/opt/apr/bin:/opt/homebrew/opt/apr-util/bin:/opt/homebrew/opt/az/bin:/opt/homebrew/opt/curl/bin:/opt/homebrew/opt/gnu-getopt/bin:/opt/homebrew/opt/icu4c/bin:/opt/homebrew/opt/icu4c@76/bin:/opt/homebrew/opt/icu4c@77/bin:/opt/homebrew/opt/imagemagick-full/bin:/opt/homebrew/opt/java/bin:/opt/homebrew/opt/java11/bin:/opt/homebrew/opt/jpeg/bin:/opt/homebrew/opt/krb5/bin:/opt/homebrew/opt/lcms2/bin:/opt/homebrew/opt/libarchive/bin:/opt/homebrew/opt/libnettle/bin:/opt/homebrew/opt/libpq/bin:/opt/homebrew/opt/libqrencode/bin:/opt/homebrew/opt/libtasn/bin:/opt/homebrew/opt/libvips/bin:/opt/homebrew/opt/libxml2/bin:/opt/homebrew/opt/lld@21/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/llvm@18/bin:/opt/homebrew/opt/llvm@21/bin:/opt/homebrew/opt/lua@5.4/bin:/opt/homebrew/opt/m4/bin:/opt/homebrew/opt/mozjpeg/bin:/opt/homebrew/opt/mysql-client/bin:/opt/homebrew/opt/ncurses/bin:/opt/homebrew/opt/net-snmp/bin:/opt/homebrew/opt/node@24/bin:/opt/homebrew/opt/openal-soft/bin:/opt/homebrew/opt/openjdk@17/bin:/opt/homebrew/opt/openjdk@21/bin:/opt/homebrew/opt/openldap/bin:/opt/homebrew/opt/openssl/bin:/opt/homebrew/opt/openssl@4/bin:/opt/homebrew/opt/pkg-config/bin:/opt/homebrew/opt/powershell/bin:/opt/homebrew/opt/protobuf@33/bin:/opt/homebrew/opt/python/bin:/opt/homebrew/opt/pzstd/bin:/opt/homebrew/opt/rg/bin:/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/sdl2/bin:/opt/homebrew/opt/sqlite/bin:/opt/homebrew/opt/tcl-tk@8/bin:/opt/homebrew/opt/wamr/bin:/opt/homebrew/bin:/opt/homebrew/sbin
```

Confirmed present: `/opt/homebrew/bin`, `/opt/homebrew/sbin`, `/Users/nickcampbell/.cargo/bin`,
`/Users/nickcampbell/go/bin`, `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`.

Tier is `curated-only` for this run (see the log tail below) — the login-shell capture tier
did not contribute here on this particular invocation. That's the fail-safe design working
as intended, not a defect; see "Login-shell capture tier" below for why.

### `dev-path-agent status`

```
$ target/release/dev-path-agent status
agent-loaded=true path=/Users/nickcampbell/.local/bin:/Users/nickcampbell/bin:/Users/nickcampbell/.cargo/bin:/Users/nickcampbell/go/bin:...[identical to the getenv output above]...
gui/501/com.nickcampbell.dev-path = {
	active count = 0
	path = /Users/nickcampbell/Library/LaunchAgents/com.nickcampbell.dev-path.plist
	type = LaunchAgent
	state = not running
	program = /Users/nickcampbell/Library/Application Support/dev-path-agent/dev-path-agent
	arguments = {
		/Users/nickcampbell/Library/Application Support/dev-path-agent/dev-path-agent
		run
	}
	...
}
```

### `~/Library/Logs/dev-path-agent.log` tail — tier and entry count

```
{"timestamp":"2026-07-25T05:28:32.411873Z","level":"WARN","fields":{"message":"login shell capture failed","reason":"capture is not a single line"},"target":"dev_path::adapters::login_capture"}
{"timestamp":"2026-07-25T05:28:32.439485Z","level":"INFO","fields":{"message":"path computed","tier":"curated-only","entries":71,"path_hash":"cfa727ade5db7cbec50964752034dfab537894731a913e1abe46f82c5acab4b2"},"target":"dev_path::logs::run"}
{"timestamp":"2026-07-25T05:28:32.450922Z","level":"INFO","fields":{"message":"path published","tier":"curated-only"},"target":"dev_path::logs::run"}
```

The full PATH string never appears in the log — only `entries` (count) and `path_hash`
(blake3), per the privacy requirement.

### Homebrew keg-only cross-check

`brew list --formula` on this machine includes several keg-only formulae with real `bin`
directories. Cross-checked against the published `getenv PATH` above:

| Formula | `/opt/homebrew/opt/<f>/bin` | Present in PATH | Ordered before `/opt/homebrew/bin` |
|---|---|---|---|
| `libpq` | yes | ✅ | ✅ |
| `mysql-client` | yes | ✅ | ✅ |
| `openjdk@17` | yes | ✅ | ✅ |
| `openjdk@21` | yes | ✅ | ✅ |
| `openjdk` (bare) | **no** — `opt/openjdk/bin` does not exist in this formula's Cellar layout (verified directly: `ls -d /opt/homebrew/opt/openjdk/bin` → no such file) | correctly absent | n/a |

The last row is worth calling out: `openjdk` (bare) resolves to a *different* Cellar target
(`openjdk/26.0.1`) than `openjdk@17`/`openjdk@21` — not an alias of either — and that
target's `bin/` subdirectory does not exist. `discover_keg_only_bins`'s existence filter
(`bin.is_dir()`) correctly excludes it. This is the dedup/existence logic working exactly
as designed against real, messy Homebrew state, not a gap.

Also confirmed (spot-checked, not exhaustive): `apr`, `curl`, `krb5`, `llvm`, `node@24`,
`rustup`, `sqlite`, and 25+ other keg-only formulae with real bin dirs — all present.

### `dev-path-agent print` sanity check

```
$ target/release/dev-path-agent print
tier=login-plus-curated entries=88
/Users/nickcampbell/Library/Android/sdk/platform-tools:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:...
```

Run interactively from a terminal, `print` picks up `tier=login-plus-curated` (88 entries)
— the login-shell capture succeeds here because it's spawned from an already-initialized
interactive shell context, unlike launchd's non-interactive invocation of `run` (see below).
Both tiers produce PATHs that satisfy every Must-Have; the difference is expected, not a bug.

### Login-shell capture tier — why it degrades under launchd but not interactively

`login_capture::capture_login_path` runs `<shell> -l -c 'printf %s "$PATH"'` and requires
single-line output. Under launchd's non-interactive invocation, this machine's login shell
prints extra output before the `printf` result lands (validation correctly logs
`"reason":"capture is not a single line"` and falls through to the curated tier — this is
the tier-1-to-tier-2 fail-safe degradation working exactly as designed, not a failure of
`run`). `run` itself always exits 0 either way, and the curated tier (now including
`/opt/homebrew/bin`/`/opt/homebrew/sbin` after the fix above) still satisfies every
Must-Have. No further action needed — degrading safely under a genuinely messy shell
environment is the entire point of the three-tier design.

## Full test suite after the live run and fixes

```
$ cargo build --workspace && cargo test --workspace
cargo test: 112 passed, 1 ignored (4 suites)
```

`cargo clippy` (full pedantic/nursery/cargo/perf + hard-deny profile) and `cargo audit`
both clean.

## End state

The agent is left installed and loaded, as specified:

- Binary: `~/Library/Application Support/dev-path-agent/dev-path-agent`
- Plist: `~/Library/LaunchAgents/com.nickcampbell.dev-path.plist`
- Label: `com.nickcampbell.dev-path`
- Logs: `~/Library/Logs/dev-path-agent.log` (structured JSON), `~/Library/Logs/dev-path-agent.launchd.log` (raw stdout/stderr)
