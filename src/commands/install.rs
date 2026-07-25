// src/commands/install.rs — idempotent install of the binary + LaunchAgent.
//
// Copies the running binary into the install prefix, renders the
// embedded plist template, validates it (plist crate parse + `plutil
// -lint`), loads it via modern launchctl subcommands (bootout →
// bootstrap → kickstart), and verifies the result via `launchctl getenv
// PATH`. Any failure after the plist is written to its final path
// triggers rollback: the previous plist (if any) is restored and the
// half-loaded agent is booted out.
//
// Every write to a final destination path goes through
// `tempfile::NamedTempFile` created in the destination directory,
// followed by `.persist()` — never a partial write directly to
// `binary_dest` or `plist_dest`.

use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context as _;
use tempfile::NamedTempFile;

use crate::logging::LogBuffer;
use crate::ports::{Env, Launchctl, LaunchctlError, Plist};

/// The plist template, embedded at compile time. Contains two
/// placeholder tokens (`__BINARY_PATH__`, `__LOG_DIR__`) sitting inside
/// otherwise-valid `<string>` values, so the raw template itself parses
/// as plist XML — see the `system_plist` tests for proof.
const RAW_TEMPLATE: &str = include_str!("../../agent/com.nickcampbell.dev-path.plist");

/// The launchd label, shared by `install`/`uninstall`/`status` — all
/// three need to agree on the same value to find what `install` placed.
/// A reverse-DNS-style bundle identifier, not a filesystem path.
pub(crate) const LABEL: &str = "com.nickcampbell.dev-path";

/// The installed binary's file name inside `prefix`. `pub(crate)` so
/// `uninstall` (T18) can find the exact file `install` placed without
/// duplicating the string literal.
pub(crate) const BINARY_NAME: &str = "dev-path-agent";

/// Default install prefix: `~/Library/Application Support/dev-path-agent`.
/// A user-writable, no-sudo-required, macOS-conventional location.
/// `pub(crate)` so `uninstall`/`status` (T18/T19) can find what
/// `install` placed without duplicating the join logic.
pub(crate) fn default_prefix(home: &Path) -> PathBuf {
    home.join("Library/Application Support/dev-path-agent")
}

/// How many times to poll `getenv("PATH")` after `kickstart` before
/// giving up. `kickstart` returns as soon as launchd starts the job —
/// it does not wait for `run` to finish, and `run` can legitimately
/// take several seconds (login-shell spawn, capture timeout). Shrunk
/// under `cfg(test)` so a scripted-to-never-verify test doesn't spend
/// real wall-clock time on a retry loop it can never win.
#[cfg(not(test))]
const VERIFY_MAX_ATTEMPTS: u32 = 48;
#[cfg(test)]
const VERIFY_MAX_ATTEMPTS: u32 = 5;

/// Delay between `getenv` polls. 48 attempts × 250ms ≈ 12s in
/// production — comfortably above the default 10s login-capture
/// timeout plus overhead.
#[cfg(not(test))]
const VERIFY_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
#[cfg(test)]
const VERIFY_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(2);

/// Default `LaunchAgents` directory: `~/Library/LaunchAgents`. The
/// standard per-user launchd agent directory — no sudo required.
pub(crate) fn default_agent_dir(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
}

/// Idempotent install of the `LaunchAgent` and binary.
///
/// Unlike `run()`, which always exits 0 because launchd must never see
/// it as crashed, `install` is user-invoked and interactive: a real,
/// unrecovered failure (after rollback) returns `ExitCode::FAILURE`
/// with a clear stderr message. That's the correct, expected CLI
/// behaviour for a command a human runs and reads the output of.
pub fn install(
    env: &dyn Env,
    launchctl: &dyn Launchctl,
    plist: &dyn Plist,
    log: &LogBuffer,
    prefix: Option<PathBuf>,
    agent_dir: Option<PathBuf>,
    dry_run: bool,
) -> ExitCode {
    // Best-effort, mirrors `run`'s startup rotation — install writes
    // through the same global `tracing` subscriber.
    let _ = log.rotate_if_needed();

    match install_inner(env, launchctl, plist, prefix, agent_dir, dry_run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(target: "dev_path::logs::install", error = %e, "install failed");
            eprintln!("install failed: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// The real install work. See the module docs for the step order.
///
/// # Errors
///
/// Returns `Err` if any step fails. Every failure after the plist is
/// persisted to `agent_dir` triggers `rollback` before the error is
/// returned.
fn install_inner(
    env: &dyn Env,
    launchctl: &dyn Launchctl,
    plist: &dyn Plist,
    prefix: Option<PathBuf>,
    agent_dir: Option<PathBuf>,
    dry_run: bool,
) -> anyhow::Result<()> {
    let home = env.home().context("resolving home directory")?;
    let uid = env.uid().context("resolving uid")?;
    let prefix = prefix.unwrap_or_else(|| default_prefix(&home));
    let agent_dir = agent_dir.unwrap_or_else(|| default_agent_dir(&home));

    let binary_dest = prefix.join(BINARY_NAME);
    let plist_dest = agent_dir.join(format!("{LABEL}.plist"));

    let log_path = env.log_path().context("resolving log path")?;
    let log_dir = log_path
        .parent()
        .map(Path::to_path_buf)
        .context("log path has no parent directory")?;
    let launchd_log = log_dir.join("dev-path-agent.launchd.log");

    // Render before touching any real destination file: a validation
    // failure must leave nothing on disk.
    let rendered = RAW_TEMPLATE
        .replace("__BINARY_PATH__", &binary_dest.to_string_lossy())
        .replace("__LOG_DIR__", &log_dir.to_string_lossy());

    plist
        .parse(rendered.as_bytes())
        .context("parsing rendered plist")?;
    if !env.skip_plutil().context("resolving skip_plutil")? {
        plist
            .validate_renders(rendered.as_bytes())
            .context("plutil -lint on rendered plist")?;
    }

    if dry_run {
        let current_exe = std::env::current_exe().map_or_else(
            |_| "<unresolved current_exe>".to_owned(),
            |p| p.display().to_string(),
        );
        println!("dev-path-agent install --dry-run — no changes will be made:");
        println!("  binary source: {current_exe}");
        println!("  binary dest:   {}", binary_dest.display());
        println!("  plist dest:    {}", plist_dest.display());
        println!("  launchctl bootout gui/{uid} {LABEL}");
        println!("  launchctl bootstrap gui/{uid} {}", plist_dest.display());
        println!("  launchctl kickstart gui/{uid}/{LABEL}");
        println!("  launchctl getenv PATH  (verification)");
        return Ok(());
    }

    fs::create_dir_all(&prefix)
        .with_context(|| format!("creating prefix directory {}", prefix.display()))?;
    fs::create_dir_all(&agent_dir)
        .with_context(|| format!("creating agent directory {}", agent_dir.display()))?;

    copy_binary(&prefix, &binary_dest)?;

    // Snapshot any existing plist before we overwrite it, so a failure
    // partway through loading can restore it exactly.
    let bak_path: Option<PathBuf> = if plist_dest.exists() {
        let bak = plist_dest.with_extension("plist.bak");
        fs::copy(&plist_dest, &bak).context("backing up existing plist")?;
        Some(bak)
    } else {
        None
    };

    write_plist(&agent_dir, &plist_dest, &rendered)?;

    // From here on, any failure rolls back the plist and boots out the
    // possibly-half-loaded agent before returning.
    if let Err(err) = launchctl.bootout(uid, LABEL) {
        match err {
            // Not-loaded is the expected, fine outcome on a fresh
            // install; launchctl itself running is all we need here.
            LaunchctlError::NonZeroExit { .. } => {
                tracing::debug!(
                    target: "dev_path::logs::install",
                    error = %err,
                    "bootout: agent wasn't loaded (expected)"
                );
            }
            LaunchctlError::Spawn(_) => {
                rollback(launchctl, uid, LABEL, &plist_dest, bak_path.as_deref());
                return Err(err).context("launchctl bootout");
            }
        }
    }

    if let Err(err) = launchctl.bootstrap(uid, &plist_dest) {
        rollback(launchctl, uid, LABEL, &plist_dest, bak_path.as_deref());
        return Err(err).context("launchctl bootstrap");
    }

    if let Err(err) = launchctl.kickstart(uid, LABEL) {
        rollback(launchctl, uid, LABEL, &plist_dest, bak_path.as_deref());
        return Err(err).context("launchctl kickstart");
    }

    let (verified_value, last_getenv_err) = poll_for_published_path(launchctl);

    if verified_value.is_none() {
        rollback(launchctl, uid, LABEL, &plist_dest, bak_path.as_deref());
        if let Some(err) = last_getenv_err {
            return Err(err).context("launchctl getenv PATH");
        }
        anyhow::bail!(
            "PATH verification failed after install; check the launchd log at {}",
            launchd_log.display()
        );
    }

    println!("dev-path-agent installed successfully.");
    println!("  binary: {}", binary_dest.display());
    println!("  plist:  {}", plist_dest.display());
    println!("  label:  {LABEL}");
    println!("  logs:   tail -f {}", launchd_log.display());
    println!("Already-running GUI apps must be relaunched to see the new PATH.");

    Ok(())
}

/// Poll `getenv("PATH")` after `kickstart` until it returns a
/// `/usr/bin`-containing value or `VERIFY_MAX_ATTEMPTS` is exhausted.
///
/// `kickstart` only signals launchd to start the job — it returns
/// before `run` has necessarily finished. Checking `getenv` exactly
/// once, immediately, is a race (confirmed on a real machine: `run`
/// took several seconds to publish, and a single immediate check saw
/// nothing yet).
///
/// Returns `(Some(verified_path), _)` on success, or `(None,
/// last_observed_error)` — the second field is `None` if the loop only
/// ever saw an unverified `Ok` (empty/missing `/usr/bin`), and `Some`
/// if the last attempt hit a real `LaunchctlError`.
fn poll_for_published_path(launchctl: &dyn Launchctl) -> (Option<String>, Option<LaunchctlError>) {
    let mut last_err: Option<LaunchctlError> = None;
    for attempt in 0..VERIFY_MAX_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(VERIFY_POLL_INTERVAL);
        }
        match launchctl.getenv("PATH") {
            Ok(Some(v)) if !v.is_empty() && v.contains("/usr/bin") => return (Some(v), None),
            Ok(_) => last_err = None,
            Err(err) => last_err = Some(err),
        }
    }
    (None, last_err)
}

/// Copy the running binary into `prefix` atomically: write into a
/// `NamedTempFile` created in `prefix`, set mode 0o755, then
/// `.persist()` onto `binary_dest`. Persisting is an atomic rename, so
/// this is safe even if `dev-path-agent` is currently running under
/// the old inode.
fn copy_binary(prefix: &Path, binary_dest: &Path) -> anyhow::Result<()> {
    let current_exe = std::env::current_exe().context("resolving current executable path")?;
    let mut src = fs::File::open(&current_exe).context("opening current executable")?;
    let mut tmp = NamedTempFile::new_in(prefix).context("creating temp file for binary")?;
    io::copy(&mut src, tmp.as_file_mut()).context("copying binary bytes")?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))
        .context("setting binary permissions")?;
    tmp.persist(binary_dest).context("persisting binary")?;
    Ok(())
}

/// Write `rendered` into `agent_dir` atomically: `NamedTempFile` in
/// `agent_dir`, then `.persist()` onto `plist_dest`.
fn write_plist(agent_dir: &Path, plist_dest: &Path, rendered: &str) -> anyhow::Result<()> {
    let mut tmp = NamedTempFile::new_in(agent_dir).context("creating temp file for plist")?;
    tmp.write_all(rendered.as_bytes())
        .context("writing rendered plist")?;
    tmp.persist(plist_dest).context("persisting plist")?;
    Ok(())
}

/// Restore the previous state after a failed load: if a `.bak` was
/// taken, copy its bytes back over `plist_dest` and remove the `.bak`;
/// otherwise (fresh install, no prior plist) remove `plist_dest` so no
/// stray plist is left behind. Then best-effort `bootout` the
/// possibly-half-loaded agent — either outcome (was loaded, wasn't) is
/// fine here, so the result is discarded.
fn rollback(
    launchctl: &dyn Launchctl,
    uid: u32,
    label: &str,
    plist_dest: &Path,
    bak_path: Option<&Path>,
) {
    match bak_path {
        Some(bak) => {
            if fs::copy(bak, plist_dest).is_ok() {
                let _ = fs::remove_file(bak);
            }
        }
        None => {
            let _ = fs::remove_file(plist_dest);
        }
    }
    let _ = launchctl.bootout(uid, label);
    tracing::warn!(
        target: "dev_path::logs::install",
        restored_previous_plist = bak_path.is_some(),
        "rolled back after install failure"
    );
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use tracing_test::traced_test;

    use super::*;
    use crate::adapters::system_launchctl::SystemLaunchctl;
    use crate::adapters::system_plist::SystemPlist;
    use crate::ports::env::MockEnv;
    use crate::ports::launchctl::{LaunchctlCall, LaunchctlError, MockLaunchctl};
    use crate::ports::plist::MockPlist;

    /// Everything a test needs: a `MockEnv` pointed at fresh tempdirs
    /// for `home`/`prefix`/`agent_dir`/`log`, plus the tempdir guards
    /// that must outlive the test.
    struct Fixture {
        env: MockEnv,
        prefix: PathBuf,
        agent_dir: PathBuf,
        _home_dir: tempfile::TempDir,
        _prefix_dir: tempfile::TempDir,
        _agent_dir: tempfile::TempDir,
        _log_dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let home_dir = tempfile::tempdir().expect("home tempdir");
        let prefix_dir = tempfile::tempdir().expect("prefix tempdir");
        let agent_dir_dir = tempfile::tempdir().expect("agent_dir tempdir");
        let log_dir = tempfile::tempdir().expect("log tempdir");

        let prefix = prefix_dir.path().join("prefix");
        let agent_dir = agent_dir_dir.path().join("agent");

        let env = MockEnv::new();
        *env.home.lock().expect("lock") = Some(home_dir.path().to_path_buf());
        *env.uid.lock().expect("lock") = Some(501);
        *env.log_path.lock().expect("lock") = Some(log_dir.path().join("dev-path-agent.log"));
        *env.skip_plutil.lock().expect("lock") = Some(true);

        Fixture {
            env,
            prefix,
            agent_dir,
            _home_dir: home_dir,
            _prefix_dir: prefix_dir,
            _agent_dir: agent_dir_dir,
            _log_dir: log_dir,
        }
    }

    fn log_buffer_in(dir: &tempfile::TempDir) -> LogBuffer {
        LogBuffer::new(dir.path().join("agent.log"))
    }

    /// Script a `MockLaunchctl` with a valid `getenv("PATH")` response
    /// so verification passes.
    fn passing_launchctl() -> MockLaunchctl {
        let lc = MockLaunchctl::new();
        *lc.getenv_response.lock().expect("lock") = Some("/usr/bin:/bin".into());
        lc
    }

    #[test]
    fn fresh_install_writes_binary_and_plist_and_calls_launchctl_in_order() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl = passing_launchctl();
        let plist = MockPlist::new();

        let exit = install(
            &fx.env,
            &launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(exit, ExitCode::SUCCESS);

        let binary_dest = fx.prefix.join(BINARY_NAME);
        let meta = fs::metadata(&binary_dest).expect("binary exists");
        assert_eq!(meta.permissions().mode() & 0o777, 0o755);

        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        let rendered = fs::read_to_string(&plist_dest).expect("read rendered plist");
        assert!(
            !rendered.contains("__"),
            "no placeholder tokens must remain: {rendered}"
        );
        assert!(rendered.contains(&binary_dest.to_string_lossy().into_owned()));

        let calls = launchctl.calls_snapshot();
        let kinds: Vec<&str> = calls
            .iter()
            .map(|c| match c {
                LaunchctlCall::Bootout { .. } => "bootout",
                LaunchctlCall::Bootstrap { .. } => "bootstrap",
                LaunchctlCall::Kickstart { .. } => "kickstart",
                LaunchctlCall::Getenv { .. } => "getenv",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            vec!["bootout", "bootstrap", "kickstart", "getenv"],
            "got: {calls:?}"
        );
    }

    #[test]
    fn idempotent_double_install_converges() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl1 = passing_launchctl();
        let plist1 = MockPlist::new();

        let exit1 = install(
            &fx.env,
            &launchctl1,
            &plist1,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );
        assert_eq!(exit1, ExitCode::SUCCESS);

        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        let first_bytes = fs::read(&plist_dest).expect("read plist after first install");

        let launchctl2 = passing_launchctl();
        let plist2 = MockPlist::new();
        let exit2 = install(
            &fx.env,
            &launchctl2,
            &plist2,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );
        assert_eq!(exit2, ExitCode::SUCCESS);

        let second_bytes = fs::read(&plist_dest).expect("read plist after second install");
        assert_eq!(
            first_bytes, second_bytes,
            "rendered plist must be byte-identical across runs"
        );

        // Second run's bootout finds a real, previously-loaded agent
        // (from the mock's point of view it's just scripted success),
        // so it's still the first call.
        let calls = launchctl2.calls_snapshot();
        assert!(
            matches!(calls.first(), Some(LaunchctlCall::Bootout { .. })),
            "got: {calls:?}"
        );
    }

    #[test]
    #[traced_test]
    fn rollback_restores_original_plist_on_bootstrap_failure() {
        let fx = fixture();
        fs::create_dir_all(&fx.agent_dir).expect("pre-create agent_dir");
        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        let original_bytes = b"<plist>ORIGINAL-PRE-EXISTING-BYTES</plist>".to_vec();
        fs::write(&plist_dest, &original_bytes).expect("seed pre-existing plist");

        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl = passing_launchctl();
        *launchctl.fail_bootstrap.lock().expect("lock") = Some(LaunchctlError::NonZeroExit {
            subcommand: "bootstrap".into(),
            code: Some(1),
            stderr: "boom".into(),
        });
        let plist = MockPlist::new();

        let exit = install(
            &fx.env,
            &launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(exit, ExitCode::FAILURE);

        let restored = fs::read(&plist_dest).expect("plist still present after rollback");
        assert_eq!(
            restored, original_bytes,
            "original plist bytes must be restored exactly"
        );

        let entries: Vec<String> = fs::read_dir(&fx.agent_dir)
            .expect("read agent_dir")
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(
            entries,
            vec![format!("{LABEL}.plist")],
            "no .tmp/.bak litter must remain in agent_dir: {entries:?}"
        );
    }

    #[test]
    #[traced_test]
    fn verification_failure_rolls_back_and_mentions_log_path() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        // getenv_response stays None (unset) — verification fails.
        let launchctl = MockLaunchctl::new();
        let plist = MockPlist::new();

        let exit = install(
            &fx.env,
            &launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(exit, ExitCode::FAILURE);
        assert!(logs_contain("check the launchd log at"));

        // Fresh install, no prior plist → rollback removes plist_dest
        // entirely and boots out the half-loaded agent.
        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        assert!(
            !plist_dest.exists(),
            "plist must be removed after a fresh-install rollback"
        );
        let calls = launchctl.calls_snapshot();
        let bootout_count = calls
            .iter()
            .filter(|c| matches!(c, LaunchctlCall::Bootout { .. }))
            .count();
        assert_eq!(
            bootout_count, 2,
            "expected one bootout pre-load + one rollback bootout: {calls:?}"
        );
    }

    #[test]
    fn dry_run_makes_zero_mutations() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl = MockLaunchctl::new();
        let plist = MockPlist::new();

        let exit = install(
            &fx.env,
            &launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            true,
        );

        assert_eq!(exit, ExitCode::SUCCESS);
        assert!(
            launchctl.calls_snapshot().is_empty(),
            "dry-run must not call launchctl"
        );
        assert!(
            !fx.prefix.exists(),
            "dry-run must not create the prefix directory"
        );
        assert!(
            !fx.agent_dir.exists(),
            "dry-run must not create the agent_dir directory"
        );
    }

    #[test]
    fn default_prefix_and_agent_dir_are_home_relative() {
        let home = PathBuf::from("/Users/example");
        assert_eq!(
            default_prefix(&home),
            PathBuf::from("/Users/example/Library/Application Support/dev-path-agent")
        );
        assert_eq!(
            default_agent_dir(&home),
            PathBuf::from("/Users/example/Library/LaunchAgents")
        );
    }

    /// One real-filesystem integration test using the **real**
    /// `SystemLaunchctl` (stub script, same technique as T10's own
    /// tests) and the **real** `SystemPlist`, proving the whole
    /// pipeline works end-to-end outside of the mocks.
    #[test]
    fn real_adapters_end_to_end_against_stub_launchctl() {
        let script_dir = tempfile::tempdir().expect("script tempdir");
        let script = script_dir.path().join("launchctl");
        fs::write(
            &script,
            "#!/bin/sh\n\
             [ \"$1\" = \"getenv\" ] && { echo \"PATH=/usr/local/bin:/usr/bin:/bin\"; exit 0; }\n\
             exit 0\n",
        )
        .expect("write stub launchctl");
        let mut perms = fs::metadata(&script).expect("stat").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).expect("chmod stub launchctl");

        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl = SystemLaunchctl::new(script);
        let plist = SystemPlist::new();

        let exit = install(
            &fx.env,
            &launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(
            exit,
            ExitCode::SUCCESS,
            "real-adapter end-to-end install must succeed"
        );

        let binary_dest = fx.prefix.join(BINARY_NAME);
        assert!(binary_dest.exists(), "binary must be installed");
        let plist_dest = fx.agent_dir.join(format!("{LABEL}.plist"));
        assert!(plist_dest.exists(), "plist must be installed");
    }

    /// Regression test for the `kickstart`/`getenv` race found on a
    /// live install: `getenv` reports empty for the first two calls
    /// (simulating `run` still being in flight after `kickstart`
    /// returns) before reporting the published PATH. Every other
    /// method delegates to an inner `MockLaunchctl` so call-order
    /// assertions elsewhere aren't affected by this one.
    struct DelayedGetenvLaunchctl {
        inner: MockLaunchctl,
        getenv_calls: std::sync::atomic::AtomicU32,
    }

    impl Launchctl for DelayedGetenvLaunchctl {
        fn setenv(&self, key: &str, value: &str) -> Result<(), LaunchctlError> {
            self.inner.setenv(key, value)
        }
        fn unsetenv(&self, key: &str) -> Result<(), LaunchctlError> {
            self.inner.unsetenv(key)
        }
        fn getenv(&self, key: &str) -> Result<Option<String>, LaunchctlError> {
            let n = self
                .getenv_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.inner.getenv(key)?;
            if n < 2 {
                Ok(None)
            } else {
                Ok(Some("/usr/bin:/bin".to_owned()))
            }
        }
        fn bootstrap(&self, uid: u32, plist: &Path) -> Result<(), LaunchctlError> {
            self.inner.bootstrap(uid, plist)
        }
        fn bootout(&self, uid: u32, label: &str) -> Result<(), LaunchctlError> {
            self.inner.bootout(uid, label)
        }
        fn kickstart(&self, uid: u32, label: &str) -> Result<(), LaunchctlError> {
            self.inner.kickstart(uid, label)
        }
        fn print_agent(&self, uid: u32, label: &str) -> Result<String, LaunchctlError> {
            self.inner.print_agent(uid, label)
        }
    }

    #[test]
    fn verification_retries_until_the_delayed_publish_lands() {
        let fx = fixture();
        let log_scratch = tempfile::tempdir().expect("log scratch");
        let log = log_buffer_in(&log_scratch);
        let launchctl = DelayedGetenvLaunchctl {
            inner: MockLaunchctl::new(),
            getenv_calls: std::sync::atomic::AtomicU32::new(0),
        };
        let plist = MockPlist::new();

        let exit = install(
            &fx.env,
            &launchctl,
            &plist,
            &log,
            Some(fx.prefix.clone()),
            Some(fx.agent_dir.clone()),
            false,
        );

        assert_eq!(
            exit,
            ExitCode::SUCCESS,
            "install must retry past a transiently-empty getenv rather than failing on the first check"
        );
        assert!(
            launchctl
                .getenv_calls
                .load(std::sync::atomic::Ordering::SeqCst)
                >= 3,
            "expected at least 3 getenv attempts (2 empty + 1 verified)"
        );
    }
}
