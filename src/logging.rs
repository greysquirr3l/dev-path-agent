// src/logging.rs — tracing subscriber + atomic log rotation.
//
// `LogBuffer` owns the run log path and installs a JSON `tracing`
// subscriber writing to it. Rotation is size-capped and atomic
// (`fs::rename` to `.old`, then a fresh file): once explicitly via
// `rotate_if_needed()` (the `run` command calls this once at startup),
// and again per-write inside the installed writer so a long-lived
// process still self-rotates. All I/O here is best-effort — a broken
// log path must never break the tool it's logging for, so every
// failure is swallowed rather than propagated.
//
// The one hard invariant: `init()` may install the process-global
// `tracing` subscriber exactly once. A `OnceLock<()>` guard turns a
// second call into a clean `LogError` instead of relying solely on
// `tracing_subscriber`'s own "already set" error.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

/// Default maximum log size in bytes before rotation.
pub const DEFAULT_MAX_LOG_BYTES: u64 = 100_000;

/// Process-wide guard so `LogBuffer::init` can only succeed once. The
/// underlying `tracing` global subscriber is also single-set, but we
/// don't want a second caller's error message to depend on exactly
/// which layer of that machinery rejected it.
static LOG_INIT: OnceLock<()> = OnceLock::new();

/// Errors from installing or rotating the log subscriber.
///
/// Deliberately small: rotation and write failures are swallowed at
/// the point they happen (see module docs) rather than surfaced here.
/// The only real failure mode a caller needs to react to is trying to
/// initialise logging twice in the same process.
#[derive(Debug, thiserror::Error)]
pub enum LogError {
    /// `LogBuffer::init` was called more than once in this process.
    #[error("logging already initialized for this process")]
    AlreadyInitialized,

    /// `tracing_subscriber` rejected installing the global subscriber
    /// (e.g. something outside `LogBuffer` already set one). Kept
    /// distinct from `AlreadyInitialized` since it indicates a caller
    /// bypassed `LogBuffer` entirely rather than double-calling it.
    #[error("failed to install global tracing subscriber: {0}")]
    SubscriberInstall(String),
}

/// Log buffer handle: owns the run log path and (optionally) installs
/// the process-global `tracing` subscriber that writes to it.
///
/// Constructed by `main` and passed to commands as `&LogBuffer`.
#[derive(Debug, Clone)]
pub struct LogBuffer {
    path: PathBuf,
    max_bytes: u64,
}

impl LogBuffer {
    /// New `LogBuffer` at `path` with the default rotation threshold.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self {
            path,
            max_bytes: DEFAULT_MAX_LOG_BYTES,
        }
    }

    /// Builder override for the rotation threshold. Primarily for
    /// tests that want a small threshold instead of waiting for
    /// 100,000 bytes of output.
    #[must_use]
    pub const fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Rotate the log file now if it's already over the size cap.
    ///
    /// Intended for the `run` command to call once at startup, before
    /// `init()`, so a long-idle log file gets rotated up front instead
    /// of only on the next write. Rotation failures (missing parent
    /// directory, permission errors, etc.) are swallowed — this always
    /// returns `Ok` because logging must never break the run it's
    /// observing.
    pub fn rotate_if_needed(&self) -> Result<(), LogError> {
        rotate_if_oversized(&self.path, self.max_bytes);
        Ok(())
    }

    /// Install a JSON `tracing` subscriber writing to this buffer's
    /// path as the process-global default.
    ///
    /// Fails with `LogError::AlreadyInitialized` if called more than
    /// once in this process (checked via a `OnceLock` guard, not just
    /// `tracing`'s own "already set" behaviour) and with
    /// `LogError::SubscriberInstall` if `tracing_subscriber` itself
    /// rejects the install (e.g. something else already set a global
    /// default).
    pub fn init(&self) -> Result<(), LogError> {
        if LOG_INIT.set(()).is_err() {
            return Err(LogError::AlreadyInitialized);
        }

        let writer = RotatingWriter::new(self.path.clone(), self.max_bytes);
        let layer = tracing_subscriber::fmt::layer().json().with_writer(writer);

        tracing_subscriber::registry()
            .with(layer)
            .try_init()
            .map_err(|e| LogError::SubscriberInstall(e.to_string()))
    }
}

/// Rename `path` to `path.with_extension("old")` if it exists and
/// exceeds `max_bytes`, then recreate a fresh empty file at `path` so
/// the next writer open finds it ready. Every failure (missing
/// parent, permission denied, concurrent removal) is swallowed: this
/// is best-effort housekeeping, never a hard requirement for the
/// caller to succeed.
fn rotate_if_oversized(path: &Path, max_bytes: u64) {
    let Ok(meta) = fs::metadata(path) else {
        return; // nothing to rotate — treat "doesn't exist" as fresh already
    };
    if meta.len() <= max_bytes {
        return;
    }
    let old_path = path.with_extension("old");
    if fs::rename(path, &old_path).is_err() {
        return; // e.g. read-only parent dir — swallow, never break the run
    }
    let _ = File::create(path);
}

/// Open `path` for appending, creating it if absent. `None` on any
/// failure (missing parent directory, permissions, ...) — callers
/// treat `None` as "discard writes" rather than propagating an error.
fn open_append(path: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// `tracing_subscriber` writer with size-capped atomic rotation.
///
/// Holds a `Mutex<Option<File>>` so every `tracing` event shares one
/// open handle instead of reopening the file per line. Rotation is
/// re-checked on every write using the *held file descriptor's*
/// metadata — not a fresh `stat` of `path` — because `fs::rename`
/// doesn't invalidate an already-open fd on Unix; checking the fd
/// directly is the only way to reliably detect "this session's file
/// just grew past the cap" regardless of what else touched `path`.
struct RotatingWriter {
    path: PathBuf,
    max_bytes: u64,
    file: Mutex<Option<File>>,
}

impl RotatingWriter {
    fn new(path: PathBuf, max_bytes: u64) -> Self {
        rotate_if_oversized(&path, max_bytes);
        let file = open_append(&path);
        Self {
            path,
            max_bytes,
            file: Mutex::new(file),
        }
    }

    /// Rotate-then-write, all in one lock hold so concurrent events
    /// can't interleave a rotation with a partial write. Always
    /// reports the full buffer as written — a dropped log line is an
    /// acceptable loss, but a spurious write error must never bubble
    /// up through `tracing` into the caller's control flow.
    fn write_locked(&self, buf: &[u8]) -> usize {
        let Ok(mut guard) = self.file.lock() else {
            return buf.len(); // poisoned mutex: swallow, never break the run
        };

        let needs_rotation = guard
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .is_some_and(|m| m.len() > self.max_bytes);

        if needs_rotation {
            let old_path = self.path.with_extension("old");
            let _ = fs::rename(&self.path, &old_path);
            *guard = open_append(&self.path);
        } else if guard.is_none() {
            *guard = open_append(&self.path);
        }

        if let Some(f) = guard.as_mut() {
            let _ = io::Write::write_all(f, buf);
        }
        buf.len()
    }

    fn flush_locked(&self) {
        if let Ok(mut guard) = self.file.lock()
            && let Some(f) = guard.as_mut()
        {
            let _ = io::Write::flush(f);
        }
    }
}

impl<'a> MakeWriter<'a> for RotatingWriter {
    type Writer = RotatingWriterHandle<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingWriterHandle(self)
    }
}

/// Per-event handle into the shared `RotatingWriter`. `tracing_subscriber`
/// calls `make_writer()` once per event and writes the formatted line
/// through the returned `io::Write`.
struct RotatingWriterHandle<'a>(&'a RotatingWriter);

impl io::Write for RotatingWriterHandle<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(self.0.write_locked(buf))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush_locked();
        Ok(())
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "test-only: setup failures here mean the test itself is broken, not a runtime bug"
)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    /// Env var marking "this process is the re-exec'd child" for
    /// `init_writes_json_with_target_and_rejects_double_init` below.
    const REEXEC_MARKER: &str = "__DEV_PATH_LOGGING_INIT_TEST_CHILD";

    /// The only test in this module (and the only one in the crate)
    /// that calls `LogBuffer::init`. Two hazards, not one:
    ///
    /// 1. `tracing`'s global dispatcher and our `OnceLock` guard are
    ///    both process-wide, so a second test in this module trying to
    ///    "be the one that inits" would race this one.
    /// 2. `adapters::login_capture` has its own `#[traced_test]`
    ///    (`tracing-test` crate) tests that *also* claim the global
    ///    dispatcher, guarded by a `Once` shared across that whole
    ///    crate. Unit tests across every module share one process, so
    ///    whichever claims the dispatcher first wins and the other
    ///    errors — a genuine cross-module race no lock inside this
    ///    file alone can prevent.
    ///
    /// Folding the happy path into one test handles hazard 1. Hazard 2
    /// is handled by re-executing *only this test* in a fresh child
    /// process (the same self-exec trick CLI tools use for process
    /// isolation): the child links the same binary but, since it's
    /// filtered to run exactly this test, no `#[traced_test]` code
    /// ever runs in it, so it owns the dispatcher outright regardless
    /// of what else is in the crate's test suite or how the harness
    /// schedules threads.
    #[test]
    fn init_writes_json_with_target_and_rejects_double_init() {
        if std::env::var_os(REEXEC_MARKER).is_some() {
            init_writes_json_with_target_and_rejects_double_init_body();
            return;
        }

        let exe = std::env::current_exe().expect("current_exe");
        let output = std::process::Command::new(exe)
            .arg("--exact")
            .arg("logging::tests::init_writes_json_with_target_and_rejects_double_init")
            .env(REEXEC_MARKER, "1")
            .output()
            .expect("spawn isolated child test process");

        assert!(
            output.status.success(),
            "isolated child test failed (status {:?})\n--- child stdout ---\n{}\n--- child stderr ---\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }

    /// Actual assertions, run only inside the re-exec'd child process
    /// where it's guaranteed to be the first (and only) code trying to
    /// claim the global `tracing` dispatcher.
    fn init_writes_json_with_target_and_rejects_double_init_body() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("agent.log");
        let buf = LogBuffer::new(path.clone());

        buf.init().expect("first init must succeed");

        tracing::info!(field = "value123", "test message");

        let contents = fs::read_to_string(&path).expect("read log file");
        assert!(
            contents.contains("\"field\""),
            "expected structured field in JSON line: {contents}"
        );
        assert!(
            contents.contains("value123"),
            "expected field value in JSON line: {contents}"
        );
        assert!(
            contents.contains("\"target\""),
            "expected stable `target` key in JSON line: {contents}"
        );

        let err = buf
            .init()
            .expect_err("second init must fail, not re-initialize");
        assert!(matches!(err, LogError::AlreadyInitialized), "got: {err}");
    }

    #[test]
    fn rotate_if_needed_rotates_oversized_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("agent.log");
        let original =
            "x".repeat(usize::try_from(DEFAULT_MAX_LOG_BYTES).expect("fits in usize") + 1);
        fs::write(&path, &original).expect("seed oversized log");

        let buf = LogBuffer::new(path.clone());
        buf.rotate_if_needed().expect("rotate_if_needed");

        let old_path = path.with_extension("old");
        let old_contents = fs::read_to_string(&old_path).expect("read .old");
        assert_eq!(old_contents, original, ".old must keep the original bytes");

        let active_len = fs::metadata(&path).expect("active file must exist").len();
        assert_eq!(
            active_len, 0,
            "active log must be fresh/empty after rotation"
        );
    }

    #[test]
    fn rotate_if_needed_is_noop_under_threshold() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("agent.log");
        fs::write(&path, b"small").expect("seed small log");

        let buf = LogBuffer::new(path.clone()).with_max_bytes(1_000);
        buf.rotate_if_needed().expect("rotate_if_needed");

        assert!(
            !path.with_extension("old").exists(),
            "no rotation expected under threshold"
        );
        assert_eq!(fs::read_to_string(&path).expect("read"), "small");
    }

    #[test]
    fn rotate_if_needed_swallows_permission_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("agent.log");
        let original =
            "x".repeat(usize::try_from(DEFAULT_MAX_LOG_BYTES).expect("fits in usize") + 1);
        fs::write(&path, &original).expect("seed oversized log");

        // Deny write on the parent dir so both the rename and the
        // fresh-file create inside rotate_if_oversized must fail.
        let mut perms = fs::metadata(dir.path())
            .expect("dir metadata")
            .permissions();
        perms.set_mode(0o500);
        fs::set_permissions(dir.path(), perms).expect("chmod dir read-only");

        let buf = LogBuffer::new(path);
        let result = buf.rotate_if_needed();

        // Restore write perms before the tempdir's Drop tries to clean up.
        let mut restore = fs::metadata(dir.path())
            .expect("dir metadata")
            .permissions();
        restore.set_mode(0o700);
        fs::set_permissions(dir.path(), restore).expect("chmod dir restore");

        result.expect("rotate_if_needed must swallow permission errors, not fail the caller");
    }

    #[test]
    fn writer_never_fails_on_unwritable_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        // Parent directory ("missing") doesn't exist — every open must fail.
        let unwritable = dir.path().join("missing").join("agent.log");

        let writer = RotatingWriter::new(unwritable, DEFAULT_MAX_LOG_BYTES);
        let mut handle = writer.make_writer();

        let n = handle.write(b"hello").expect("write must never error");
        assert_eq!(
            n, 5,
            "write must report the full length even when discarded"
        );
        handle.flush().expect("flush must never error");
    }

    #[test]
    fn writer_rotates_when_held_fd_exceeds_cap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("agent.log");

        let writer = RotatingWriter::new(path.clone(), 10);
        {
            // 11 bytes strictly exceeds max_bytes=10 (rotation is a
            // `>` check, not `>=`), so this is the write that leaves
            // the held fd oversized.
            let mut handle = writer.make_writer();
            handle.write_all(b"01234567890").expect("seed write");
        }
        {
            // Rotation is re-checked at the *start* of the next write,
            // using the held fd's own metadata — this call should see
            // the oversized fd and rotate before writing "more".
            let mut handle = writer.make_writer();
            handle.write_all(b"more").expect("triggers rotation");
        }

        assert!(
            path.with_extension("old").exists(),
            "expected rotation to have occurred"
        );
        let old = fs::read_to_string(path.with_extension("old")).expect("read .old file");
        assert_eq!(old, "01234567890", ".old must keep the oversized bytes");
        let active = fs::read_to_string(&path).expect("read active file");
        assert_eq!(
            active, "more",
            "post-rotation writes must land in the fresh file"
        );
    }
}
