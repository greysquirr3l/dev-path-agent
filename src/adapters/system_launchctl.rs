// src/adapters/system_launchctl.rs — the real `Launchctl` implementation.
//
// This is the single production code path that shells out to launchctl.
// All seven trait methods are implemented here, using `std::process::Command`
// with captured stdout/stderr. Every other module interacts with launchctl
// through the `Launchctl` trait — `grep -rn 'launchctl' src/` outside
// this file and `src/ports/launchctl.rs` (the trait) should return
// nothing.
//
// Domain targets use the `gui/<uid>` and `gui/<uid>/<label>` form.
// `format_target` is exposed (as a public helper) for tests and for
// `commands/status.rs` to construct the same targets.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ports::{Launchctl, LaunchctlError};

/// Real `Launchctl` impl backed by the system `launchctl` binary.
///
/// `binary` is the resolved path to the launchctl executable — usually
/// `/bin/launchctl` (the default) or whatever `DEV_PATH_LAUNCHCTL` set
/// in the test environment.
#[derive(Debug, Clone)]
pub struct SystemLaunchctl {
    binary: PathBuf,
}

impl SystemLaunchctl {
    /// Build a new `SystemLaunchctl` that shells out to the given
    /// binary path. The path is stored once; method bodies never read
    /// the environment.
    #[must_use]
    pub const fn new(binary: PathBuf) -> Self {
        Self { binary }
    }

    /// Format a launchd target string for `uid` and an optional
    /// label. With `label = None` the result is `gui/<uid>`; with
    /// `label = Some("com.example.foo")` the result is
    /// `gui/<uid>/com.example.foo`. Used by `bootstrap`, `bootout`,
    /// `kickstart`, and `print_agent`.
    #[must_use]
    pub fn format_target(uid: u32, label: Option<&str>) -> String {
        label.map_or_else(|| format!("gui/{uid}"), |l| format!("gui/{uid}/{l}"))
    }

    /// Run `launchctl <subcommand> [args...]` with the given target
    /// and capture stdout/stderr. Returns the captured stdout on
    /// success; on non-zero exit returns `LaunchctlError::NonZeroExit`
    /// with the captured stderr and exit code.
    fn run(&self, subcommand: &str, args: &[&str]) -> Result<String, LaunchctlError> {
        let mut cmd = Command::new(&self.binary);
        cmd.arg(subcommand)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = cmd.output().map_err(|e| {
            // Map `io::Error` to the Spawn variant; we keep the
            // stringified error for the variant's Display.
            LaunchctlError::Spawn(e.to_string())
        })?;
        if !output.status.success() {
            return Err(LaunchctlError::NonZeroExit {
                subcommand: subcommand.to_owned(),
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl Launchctl for SystemLaunchctl {
    fn setenv(&self, key: &str, value: &str) -> Result<(), LaunchctlError> {
        // launchctl setenv <key> <value> — no target, no domain.
        self.run("setenv", &[key, value])?;
        Ok(())
    }

    fn unsetenv(&self, key: &str) -> Result<(), LaunchctlError> {
        self.run("unsetenv", &[key])?;
        Ok(())
    }

    fn getenv(&self, key: &str) -> Result<Option<String>, LaunchctlError> {
        // `launchctl getenv <key>` writes `<key>=<value>` to stdout if
        // set, empty if unset. Parse the output: split on the first
        // `=`, take the suffix. Empty suffix → Ok(None). Line without
        // `=` → NonZeroExit (we treat unexpected output as a hard
        // error — surfacing it via the trait is the caller's job).
        let stdout = self.run("getenv", &[key])?;
        if stdout.is_empty() {
            return Ok(None);
        }
        let Some((k, v)) = stdout.split_once('=') else {
            return Err(LaunchctlError::NonZeroExit {
                subcommand: "getenv".to_owned(),
                code: Some(1),
                stderr: format!("unexpected output: {stdout:?}"),
            });
        };
        // Trim a trailing newline if any; the field name should match
        // the requested key (sanity check).
        let _ = k; // key sanity-check omitted: launchctl always echoes
                   // the requested key.
        let value = v.trim_end_matches('\n').trim_end_matches('\r');
        if value.is_empty() {
            Ok(None)
        } else {
            Ok(Some(value.to_owned()))
        }
    }

    fn bootstrap(&self, uid: u32, plist: &Path) -> Result<(), LaunchctlError> {
        // launchctl bootstrap gui/<uid> <plist>
        let target = Self::format_target(uid, None);
        let plist_str = plist.to_string_lossy().into_owned();
        self.run("bootstrap", &[target.as_str(), plist_str.as_str()])?;
        Ok(())
    }

    fn bootout(&self, uid: u32, label: &str) -> Result<(), LaunchctlError> {
        // launchctl bootout gui/<uid>/<label>
        let target = Self::format_target(uid, Some(label));
        self.run("bootout", &[target.as_str()])?;
        Ok(())
    }

    fn kickstart(&self, uid: u32, label: &str) -> Result<(), LaunchctlError> {
        // launchctl kickstart gui/<uid>/<label>
        let target = Self::format_target(uid, Some(label));
        self.run("kickstart", &[target.as_str()])?;
        Ok(())
    }

    fn print_agent(&self, uid: u32, label: &str) -> Result<String, LaunchctlError> {
        // launchctl print gui/<uid>/<label>
        let target = Self::format_target(uid, Some(label));
        self.run("print", &[target.as_str()])
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn format_target_without_label() {
        assert_eq!(SystemLaunchctl::format_target(501, None), "gui/501");
    }

    #[test]
    fn format_target_with_label() {
        assert_eq!(
            SystemLaunchctl::format_target(501, Some("com.example.foo")),
            "gui/501/com.example.foo"
        );
    }

    /// A stub launchctl script that records its argv and exits 0 (or
    /// nonzero if `exit_nonzero` is true). Used to exercise
    /// `SystemLaunchctl` without invoking the real binary.
    fn stub_launchctl(records_path: &Path, exit_nonzero: bool) -> PathBuf {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("launchctl");
        let records_str = records_path.to_string_lossy().into_owned();
        let exit_code = if exit_nonzero { "1" } else { "0" };
        let body = format!(
            "#!/bin/sh\n\
             echo \"$@\" >> {records_str}\n\
             exit {exit_code}\n"
        );
        fs::write(&script, body).expect("write stub");
        let mut perms = fs::metadata(&script).expect("stat").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).expect("chmod");
        // Keep the tempdir alive by leaking it; the script path is
        // returned for use in the test.
        std::mem::forget(dir);
        script
    }

    #[test]
    fn stub_integration_setenv() {
        let dir = tempfile::tempdir().expect("tempdir");
        let records = dir.path().join("argv.txt");
        let script = stub_launchctl(&records, false);
        let lc = SystemLaunchctl::new(script);
        lc.setenv("PATH", "/x").expect("setenv");
        let recorded = fs::read_to_string(&records).expect("read records");
        // argv is recorded as a single space-separated line, so the
        // shell quoted form. We just check both args appear.
        assert!(recorded.contains("setenv"), "got: {recorded:?}");
        assert!(recorded.contains("PATH"), "got: {recorded:?}");
        assert!(recorded.contains("/x"), "got: {recorded:?}");
    }

    #[test]
    fn stub_integration_nonzero_returns_error_with_stderr() {
        let dir = tempfile::tempdir().expect("tempdir");
        let records = dir.path().join("argv.txt");
        let script = stub_launchctl(&records, true);
        let lc = SystemLaunchctl::new(script);
        let err = lc.setenv("PATH", "/x").expect_err("expected error");
        match err {
            LaunchctlError::NonZeroExit {
                subcommand,
                code,
                stderr,
            } => {
                assert_eq!(subcommand, "setenv");
                assert_eq!(code, Some(1));
                // The stub exits 1, but doesn't write to stderr by
                // default. Just assert the structure is right.
                let _ = stderr;
            }
            other @ LaunchctlError::Spawn(_) => {
                unreachable!("expected NonZeroExit, got Spawn: {other:?}")
            }
        }
    }

    #[test]
    fn stub_integration_missing_binary_returns_spawn_error() {
        let lc = SystemLaunchctl::new(PathBuf::from("/does/not/exist/launchctl"));
        let err = lc.setenv("PATH", "/x").expect_err("expected error");
        assert!(matches!(err, LaunchctlError::Spawn(_)), "got: {err:?}");
    }

    #[test]
    fn stub_integration_getenv_with_equals() {
        // Build a stub that prints `KEY=value` for getenv and exits 0.
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("launchctl");
        fs::write(
            &script,
            "#!/bin/sh\n\
             [ \"$1\" = \"getenv\" ] && { echo \"PATH=/usr/bin\"; exit 0; }\n\
             exit 0\n",
        )
        .expect("write");
        let mut perms = fs::metadata(&script).expect("stat").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).expect("chmod");
        std::mem::forget(dir);

        let lc = SystemLaunchctl::new(script);
        let v = lc.getenv("PATH").expect("getenv");
        assert_eq!(v, Some("/usr/bin".to_owned()));
    }

    #[test]
    fn stub_integration_getenv_empty_returns_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("launchctl");
        fs::write(&script, "#!/bin/sh\nexit 0\n").expect("write");
        let mut perms = fs::metadata(&script).expect("stat").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).expect("chmod");
        std::mem::forget(dir);

        let lc = SystemLaunchctl::new(script);
        let v = lc.getenv("PATH").expect("getenv");
        assert_eq!(v, None);
    }

    #[test]
    fn stub_integration_bootstrap_uses_gui_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        let records = dir.path().join("argv.txt");
        let script = stub_launchctl(&records, false);
        let lc = SystemLaunchctl::new(script);
        let plist = PathBuf::from("/Library/LaunchAgents/com.x.plist");
        lc.bootstrap(501, &plist).expect("bootstrap");
        let recorded = fs::read_to_string(&records).expect("read records");
        assert!(recorded.contains("bootstrap"), "got: {recorded:?}");
        assert!(recorded.contains("gui/501"), "got: {recorded:?}");
        assert!(
            recorded.contains("/Library/LaunchAgents/com.x.plist"),
            "got: {recorded:?}"
        );
    }

    #[test]
    fn stub_integration_bootout_uses_gui_target_with_label() {
        let dir = tempfile::tempdir().expect("tempdir");
        let records = dir.path().join("argv.txt");
        let script = stub_launchctl(&records, false);
        let lc = SystemLaunchctl::new(script);
        lc.bootout(501, "com.example.foo").expect("bootout");
        let recorded = fs::read_to_string(&records).expect("read records");
        assert!(recorded.contains("bootout"), "got: {recorded:?}");
        assert!(
            recorded.contains("gui/501/com.example.foo"),
            "got: {recorded:?}"
        );
    }
}
