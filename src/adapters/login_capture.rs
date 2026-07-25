// src/adapters/login_capture.rs — best-effort capture of the PATH a real
// login shell produces.
//
// The user's shell config (nvm, pyenv init, custom exports, etc.) is
// reflected without being trusted blindly: the child runs under a hard
// timeout and its output is strictly validated before it is ever handed
// back as `Some`. Every failure mode — spawn failure, timeout, non-zero
// exit, malformed output — collapses to `Ok(None)`, never an `Err`. The
// caller (the `run` command) treats `None` as "fall through to the next
// tier", never as fatal.
//
// This module reads no environment variables itself. The shell path and
// timeout are parameters, supplied by the caller via `Env`.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use wait_timeout::ChildExt;

use crate::domain::error::DomainError;

/// Maximum accepted length of the captured PATH, in bytes. Chosen well
/// above any real-world PATH but far below anything a runaway shell
/// init script could produce accidentally.
const MAX_CAPTURE_LEN: usize = 8000;

/// Characters permitted in a validated PATH capture. Deliberately
/// narrow: alphanumerics plus the handful of punctuation characters
/// that legitimately appear in Unix paths. Anything else (shell
/// prompts, ANSI escapes, control characters) fails validation.
const fn is_allowed_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, ' ' | '~' | '/' | ':' | '.' | '_' | '+' | '@' | '%' | '-')
}

/// Capture the PATH produced by a real login shell invocation, subject
/// to a hard timeout and strict output validation.
///
/// Runs `<shell> -l -c 'printf %s "$PATH"'` with stdin nulled, stdout
/// piped, and stderr nulled. `printf %s` (no trailing newline) is the
/// contract: a well-behaved shell's captured PATH is exactly one line
/// with no trailing newline, which the validator checks.
///
/// Returns `Ok(Some(path))` only when the child exits zero within
/// `timeout` and its stdout passes every validation check. Every other
/// outcome — spawn failure, timeout, non-zero exit, empty output,
/// output missing `/usr/bin`, multi-line output, output over
/// [`MAX_CAPTURE_LEN`] bytes, or output containing a character outside
/// the allowed set — returns `Ok(None)` and logs a `tracing::warn!`
/// event carrying a `reason` field, so the cause is auditable without
/// ever propagating a bad PATH.
///
/// This function never panics and never returns `Err`; the `Result` in
/// the signature exists for symmetry with the rest of the fallible
/// port/adapter boundary in this crate.
pub fn capture_login_path(shell: &Path, timeout: Duration) -> Result<Option<String>, DomainError> {
    let mut child = match Command::new(shell)
        .args(["-l", "-c", "printf %s \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            tracing::warn!(reason = %format!("failed to spawn login shell: {e}"), "login shell capture failed");
            return Ok(None);
        }
    };

    let status = match child.wait_timeout(timeout) {
        Ok(Some(status)) => status,
        Ok(None) => {
            // Still running: kill and reap so we never leave an
            // orphaned process behind, then report no capture.
            if let Err(e) = child.kill() {
                tracing::warn!(reason = %format!("failed to kill timed-out login shell: {e}"), "login shell capture failed");
                return Ok(None);
            }
            if let Err(e) = child.wait() {
                tracing::warn!(reason = %format!("failed to reap killed login shell: {e}"), "login shell capture failed");
                return Ok(None);
            }
            tracing::warn!(
                reason = "login shell timed out",
                "login shell capture failed"
            );
            return Ok(None);
        }
        Err(e) => {
            tracing::warn!(reason = %format!("failed to wait on login shell: {e}"), "login shell capture failed");
            return Ok(None);
        }
    };

    if !status.success() {
        tracing::warn!(
            reason = %format!("login shell exited non-zero: {}", status.code().map_or_else(|| "signal".to_owned(), |c| c.to_string())),
            "login shell capture failed"
        );
        return Ok(None);
    }

    // Only read stdout after a successful, in-time exit — the child is
    // no longer writing, so there is no pipe-buffer deadlock risk.
    let Some(mut stdout) = child.stdout.take() else {
        tracing::warn!(
            reason = "login shell had no captured stdout",
            "login shell capture failed"
        );
        return Ok(None);
    };
    let mut raw = Vec::new();
    if let Err(e) = std::io::Read::read_to_end(&mut stdout, &mut raw) {
        tracing::warn!(reason = %format!("failed to read login shell stdout: {e}"), "login shell capture failed");
        return Ok(None);
    }

    match validate_capture(&raw) {
        Ok(path) => Ok(Some(path)),
        Err(reason) => {
            tracing::warn!(reason, "login shell capture failed");
            Ok(None)
        }
    }
}

/// Validate raw captured stdout bytes against the strict PATH contract.
/// Returns the validated `String` on success, or a static reason string
/// suitable for the `reason` tracing field on failure.
fn validate_capture(raw: &[u8]) -> Result<String, &'static str> {
    if raw.len() >= MAX_CAPTURE_LEN {
        return Err("capture exceeds maximum length");
    }
    let Ok(text) = std::str::from_utf8(raw) else {
        return Err("capture is not valid UTF-8");
    };
    if text.is_empty() {
        return Err("capture is empty");
    }
    if text.contains('\n') || text.contains('\r') {
        return Err("capture is not a single line");
    }
    if !text.contains("/usr/bin") {
        return Err("capture does not contain /usr/bin");
    }
    if !text.chars().all(is_allowed_char) {
        return Err("capture contains disallowed characters");
    }
    Ok(text.to_owned())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Instant;
    use tempfile::TempDir;
    use tracing_test::traced_test;

    /// Write an executable shell script into a fresh tempdir and return
    /// (the tempdir, so it stays alive; the script path).
    fn write_script(body: &str) -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake_shell.sh");
        fs::write(&script, body).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();
        (dir, script)
    }

    #[test]
    fn valid_path_is_captured() {
        let (_dir, script) =
            write_script("#!/bin/sh\nprintf %s \"/usr/bin:/bin:/usr/local/bin\"\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, Some("/usr/bin:/bin:/usr/local/bin".to_owned()));
    }

    #[test]
    fn hung_shell_times_out_quickly() {
        let (_dir, script) = write_script("#!/bin/sh\nsleep 60\n");
        let start = Instant::now();
        let result = capture_login_path(&script, Duration::from_millis(500)).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(result, None);
        assert!(elapsed.as_secs() < 5, "took too long: {elapsed:?}");
    }

    #[test]
    fn garbage_output_with_newlines_is_rejected() {
        let (_dir, script) = write_script("#!/bin/sh\nprintf 'not a path\\nwith a newline'\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn output_missing_usr_bin_is_rejected() {
        let (_dir, script) =
            write_script("#!/bin/sh\nprintf %s \"/opt/homebrew/bin:/opt/homebrew/sbin\"\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn output_with_disallowed_characters_is_rejected() {
        let (_dir, script) = write_script("#!/bin/sh\nprintf %s \"/usr/bin:\\$(rm -rf /)\"\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn oversized_output_is_rejected() {
        let (_dir, script) = write_script(&format!(
            "#!/bin/sh\nprintf %s \"/usr/bin:$(printf 'a%.0s' $(seq 1 {MAX_CAPTURE_LEN}))\"\n"
        ));
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn nonexistent_shell_returns_none_without_panic() {
        let result =
            capture_login_path(Path::new("/does/not/exist/shell"), Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn nonzero_exit_returns_none() {
        let (_dir, script) = write_script("#!/bin/sh\nprintf %s \"/usr/bin:/bin\"\nexit 1\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn empty_output_is_rejected() {
        let (_dir, script) = write_script("#!/bin/sh\nexit 0\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    #[traced_test]
    fn validation_failure_logs_warn_with_reason() {
        let (_dir, script) = write_script("#!/bin/sh\nprintf %s \"no usr bin here\"\n");
        let result = capture_login_path(&script, Duration::from_secs(5)).unwrap();
        assert_eq!(result, None);
        assert!(
            logs_contain("reason"),
            "expected a WARN event carrying a `reason` field"
        );
        assert!(
            logs_contain("/usr/bin"),
            "expected the reason to mention the missing /usr/bin check"
        );
    }
}
