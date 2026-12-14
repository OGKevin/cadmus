//! Structured logging infrastructure with JSON output and OpenTelemetry integration.
//!
//! This module provides logging functionality for Cadmus, including:
//! - JSON-structured logs written to rotating files
//! - Configurable log levels and filtering
//! - Automatic log file cleanup based on retention policies
//! - Optional OpenTelemetry export (when `otel` feature is enabled)
//! - Unique run ID for correlating logs across a session
//!
//! # Architecture
//!
//! The logging system is built on the `tracing` crate ecosystem:
//! - `tracing_subscriber` for composable logging layers
//! - `tracing_appender` for non-blocking file I/O
//! - JSON formatting for structured, machine-readable logs
//! - `EnvFilter` for flexible log level control
//!
//! Each application run generates a unique Run ID (UUID v7) that appears in:
//! - The log filename: `cadmus-<run_id>.json`
//! - OpenTelemetry resource attributes
//! - All log entries for correlation
//!
//! # Log File Management
//!
//! Log files are automatically managed:
//! - Files are named with the run ID: `cadmus-<run_id>.json`
//! - Older files are deleted when `max_files` limit is exceeded
//! - Cleanup happens at initialization, keeping only the most recent files
//!
//! # Configuration
//!
//! Logging is configured via `LoggingSettings`:
//!
//! ```toml
//! [logging]
//! enabled = true
//! level = "info"
//! max-files = 3
//! directory = "logs"
//! otlp-endpoint = "http://localhost:4318"  # Optional
//! ```
//!
//! The log level can be overridden with the `RUST_LOG` environment variable:
//!
//! ```bash
//! RUST_LOG=debug ./cadmus
//! RUST_LOG=cadmus::view=trace,info ./cadmus
//! ```
//!
//! # Example Usage
//!
//! ```no_run
//! # async fn example() -> Result<(), anyhow::Error> {
//! use cadmus_core::settings::LoggingSettings;
//! use cadmus_core::logging::{init_logging, shutdown_logging, get_run_id};
//!
//! let settings = LoggingSettings {
//!     enabled: true,
//!     level: "info".to_string(),
//!     max_files: 3,
//!     directory: "logs".into(),
//!     otlp_endpoint: None,
//!     pyroscope_endpoint: None,
//!     enable_kern_log: false,
//!     enable_dbus_log: false,
//!     enable_third_party_log: false,
//! };
//!
//! // Initialize at application startup
//! let log_dir = std::path::PathBuf::from("/mnt/onboard/logs");
//! init_logging(&settings, log_dir).await?;
//! eprintln!("Started with run ID: {}", get_run_id());
//!
//! // Use tracing macros throughout the application
//! tracing::info!("Application started");
//!
//! // Shutdown at application exit (flushes buffers)
//! shutdown_logging().await;
//! # Ok(())
//! # }
//! ```

#[cfg(feature = "test")]
use crate::runtime::Job;
use crate::settings::LoggingSettings;
#[cfg(feature = "tracing")]
use crate::telemetry;
use crate::version::get_current_version;
use anyhow::{Context, Error, ensure};
use arc_swap::ArcSwap;
use std::fs;
use std::fs::DirEntry;
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::filter::{EnvFilter, LevelFilter};
use tracing_subscriber::prelude::*;
use uuid::Uuid;

mod kern;

const LOG_FILE_PREFIX: &str = "cadmus-";
const LOG_FILE_SUFFIX: &str = "json";

static LOG_GUARD: OnceLock<Mutex<Option<WorkerGuard>>> = OnceLock::new();
#[cfg(feature = "test")]
static KERN_LOG_JOB: OnceLock<Mutex<Option<Job>>> = OnceLock::new();
static RUN_ID: OnceLock<String> = OnceLock::new();
static WRITER_INNER: OnceLock<ArcSwap<NonBlocking>> = OnceLock::new();

struct SwappableWriter {
    inner: &'static ArcSwap<NonBlocking>,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SwappableWriter {
    type Writer = NonBlocking;

    /// Performs a lock-free atomic load of the current writer.
    fn make_writer(&'a self) -> Self::Writer {
        self.inner.load().as_ref().clone()
    }
}

/// Returns the unique run ID for this application session.
///
/// The run ID is a UUID v7 generated at first access and remains constant
/// for the lifetime of the process. It is used to:
/// - Name the log file: `cadmus-<run_id>.json`
/// - Tag OpenTelemetry telemetry exports
/// - Correlate all operations within a single run
///
/// # Returns
///
/// A string slice containing the run ID, valid for the program's lifetime.
///
/// # Example
///
/// ```
/// use cadmus_core::logging::get_run_id;
///
/// let run_id = get_run_id();
/// eprintln!("Application run ID: {}", run_id);
/// assert_eq!(get_run_id(), run_id); // Consistent across calls
/// ```
pub fn get_run_id() -> &'static str {
    RUN_ID.get_or_init(|| Uuid::now_v7().to_string()).as_str()
}

/// Returns the file name of the current run's log file.
///
/// Shared by the appender configuration and the startup/redirect notices so the
/// reported path always names the file that is actually written.
fn log_file_name() -> String {
    format!("{}{}.{}", LOG_FILE_PREFIX, get_run_id(), LOG_FILE_SUFFIX)
}

/// Removes old log files to maintain the configured retention limit.
///
/// This function scans the log directory for files matching the pattern
/// `cadmus-*.json` and deletes the oldest files if the count exceeds `max_files`.
///
/// Note: this relies on the run ID being a UUID v7 (time-ordered). Filenames are
/// `cadmus-<run_id>.json` where `<run_id>` is generated with `Uuid::now_v7()`,
/// so lexicographic sorting of the filenames corresponds to chronological order.
/// Sorting by file name therefore yields oldest-first ordering for removal.
///
/// # Arguments
///
/// * `log_dir` - Path to the directory containing log files
/// * `max_files` - Maximum number of log files to retain (0 = keep all)
///
/// # Returns
///
/// Returns `Ok(())` on success.
///
/// # Errors
///
/// Returns an error if:
/// - The log directory cannot be read
/// - Individual directory entries cannot be read
/// - Old log files cannot be deleted
fn cleanup_run_logs(log_dir: &std::path::Path, max_files: usize) -> Result<(), Error> {
    if max_files == 0 {
        return Ok(());
    }

    let mut entries = collect_run_log_entries(log_dir)?;
    if entries.len() <= max_files {
        return Ok(());
    }

    entries.sort_by_key(|entry| entry.file_name());
    let remove_count = entries.len().saturating_sub(max_files);
    for entry in entries.into_iter().take(remove_count) {
        fs::remove_file(entry.path())
            .with_context(|| format!("can't remove old log file {}", entry.path().display()))?;
    }

    Ok(())
}

/// Collects all Cadmus log file entries from the specified directory.
///
/// Only files matching the pattern `cadmus-*.json` are collected.
///
/// # Arguments
///
/// * `log_dir` - Path to the directory to scan
///
/// # Returns
///
/// Returns a vector of directory entries representing log files.
///
/// # Errors
///
/// Returns an error if the directory cannot be read or entries are inaccessible.
fn collect_run_log_entries(log_dir: &std::path::Path) -> Result<Vec<DirEntry>, Error> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(log_dir)
        .with_context(|| format!("can't read log directory {}", log_dir.display()))?
    {
        let entry = entry.context("can't read log directory entry")?;
        if is_run_log_entry(&entry) {
            entries.push(entry);
        }
    }

    Ok(entries)
}

/// Determines whether a directory entry is a Cadmus log file.
///
/// Returns `true` if the filename starts with `cadmus-` and ends with `.json`.
///
/// # Arguments
///
/// * `entry` - Directory entry to check
///
/// # Returns
///
/// `true` if the entry is a log file, `false` otherwise.
fn is_run_log_entry(entry: &DirEntry) -> bool {
    let file_name = entry.file_name();
    let file_name = file_name.to_string_lossy();
    if !file_name.starts_with(LOG_FILE_PREFIX) {
        return false;
    }

    file_name.ends_with(LOG_FILE_SUFFIX)
}

/// Initializes the logging system with JSON output and optional OpenTelemetry export.
///
/// This function sets up the complete logging infrastructure:
/// - Creates the log directory if it doesn't exist
/// - Cleans up old log files based on retention policy
/// - Configures a rolling file appender with non-blocking I/O
/// - Applies log level filtering from settings or environment
/// - Sets up JSON formatting for structured logs
/// - Initializes tracing export if the `tracing` feature is enabled
/// - Bridges `log::` records (e.g. from pyroscope-rs) into the tracing pipeline
///   so they appear in Loki alongside tracing events via the tracing-log
///   layer automatically enabled by tracing-subscriber.
///
/// The function should only be called once at application startup.
/// The logging system remains active until `shutdown_logging()` is called.
///
/// # Arguments
///
/// * `settings` - Logging configuration including level, directory name, and
///   retention settings.
/// * `log_dir` - Absolute path to the directory where log files are written.
///   The caller is responsible for computing this from
///   [`DevicePaths::data_path`](crate::device::DevicePaths::data_path) so that logs land
///   on the SD card when one is present.
///
/// # Returns
///
/// Returns `Ok(())` on successful initialization.
///
/// # Errors
///
/// Returns an error if:
/// - The log directory cannot be created
/// - Log file cleanup fails
/// - The rolling file appender cannot be initialized
/// - The tracing subscriber cannot be initialized
/// - OpenTelemetry initialization fails (when `otel` feature is enabled)
///
/// # Example
///
/// ```no_run
/// # async fn example() -> Result<(), anyhow::Error> {
/// use cadmus_core::settings::LoggingSettings;
/// use cadmus_core::logging::init_logging;
///
/// let settings = LoggingSettings {
///     enabled: true,
///     level: "debug".to_string(),
///     max_files: 5,
///     directory: "logs".into(),
///     otlp_endpoint: Some("http://localhost:4318".to_string()),
///     pyroscope_endpoint: None,
///     enable_kern_log: false,
///     enable_dbus_log: false,
///     enable_third_party_log: false,
/// };
///
/// let log_dir = std::path::PathBuf::from("/mnt/onboard/logs");
/// init_logging(&settings, log_dir).await?;
/// # Ok(())
/// # }
/// ```
pub async fn init_logging(
    settings: &LoggingSettings,
    log_dir: std::path::PathBuf,
) -> Result<(), Error> {
    if !settings.enabled {
        return Ok(());
    }

    ensure!(
        log_dir.is_absolute(),
        "log_dir must be absolute, got {}",
        log_dir.display()
    );

    fs::create_dir_all(&log_dir)
        .with_context(|| format!("can't create log directory {}", &log_dir.display()))?;

    cleanup_run_logs(&log_dir, settings.max_files)?;

    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::NEVER)
        .filename_prefix(format!("{}{}", LOG_FILE_PREFIX, get_run_id()))
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(settings.max_files)
        .build(&log_dir)
        .context("can't initialize rolling log file appender")?;

    let (non_blocking, guard) = tracing_appender::non_blocking(appender);
    let _ = LOG_GUARD.set(Mutex::new(Some(guard)));
    let _ = WRITER_INNER.set(ArcSwap::new(Arc::new(non_blocking)));

    let swappable = SwappableWriter {
        inner: WRITER_INNER.get().expect("WRITER_INNER just set"),
    };

    let filter = build_filter(settings)?;

    let fmt_layer = tracing_subscriber::fmt::layer()
        .json()
        .with_ansi(false)
        .with_writer(swappable)
        .with_current_span(true);

    cfg_select! {
        feature = "tracing" => {
            let subscriber = tracing_subscriber::registry()
                .with(filter)
                .with(telemetry::tracing::init_telemetry(settings, get_run_id())?)
                .with(fmt_layer);

            subscriber
                .try_init()
                .context("can't initialize tracing subscriber")?;
        }
        _ => {
            let subscriber = tracing_subscriber::registry().with(filter).with(fmt_layer);

            subscriber
                .try_init()
                .context("can't initialize tracing subscriber")?;
        }
    }

    eprintln!(
        "Cadmus run started with ID: {} (version {})",
        get_run_id(),
        get_current_version()
    );
    eprintln!("Cadmus logs: {}", log_dir.join(log_file_name()).display());

    #[cfg(feature = "test")]
    if settings.enable_kern_log
        && let Some(job) = kern::spawn_kern_log_thread().await
    {
        let _ = KERN_LOG_JOB.set(Mutex::new(Some(job)));
    }

    Ok(())
}

/// Gracefully shuts down the logging system and flushes buffered data.
///
/// This function ensures all buffered log data is written to disk and, if enabled,
/// exported to OpenTelemetry endpoints before the application exits. It:
/// - Stops kernel log capture so its blocking task can finish
/// - Flushes the file appender buffer (happens automatically via `LOG_GUARD` drop)
/// - Shuts down OpenTelemetry providers (when `otel` feature is enabled)
/// - Ensures no log data is lost on exit
///
/// This function should be called once at application shutdown.
///
/// # Example
///
/// ```no_run
/// # async fn example() -> Result<(), anyhow::Error> {
/// use cadmus_core::logging::{init_logging, shutdown_logging};
/// use cadmus_core::settings::LoggingSettings;
///
/// // At application start
/// let settings = LoggingSettings::default();
/// let log_dir = std::path::PathBuf::from("/mnt/onboard/logs");
/// init_logging(&settings, log_dir).await?;
///
/// // ... application runs ...
///
/// // At application exit
/// shutdown_logging().await;
/// # Ok(())
/// # }
/// ```
pub async fn shutdown_logging() {
    #[cfg(feature = "test")]
    if let Some(job) = take_kern_log_job() {
        job.cancel();
        let _ = job.join(crate::runtime::SHUTDOWN_DEADLINE).await;
    }

    if let Some(mutex) = LOG_GUARD.get()
        && let Ok(mut guard_opt) = mutex.lock()
        && let Some(guard) = guard_opt.take()
    {
        let (tx, rx) = mpsc::channel();

        thread::spawn(move || {
            drop(guard);
            let _ = tx.send(());
        });

        let _ = rx.recv_timeout(Duration::from_secs(5));
        eprintln!("Logging shutdown complete.");
    }

    #[cfg(feature = "tracing")]
    telemetry::tracing::shutdown_telemetry();
}

/// Takes the kernel-log job out of its slot.
///
/// The lock is released before the caller joins, so the job's `await` never
/// runs while the slot is held.
#[cfg(feature = "test")]
fn take_kern_log_job() -> Option<crate::runtime::Job> {
    KERN_LOG_JOB
        .get()
        .and_then(|slot| slot.lock().ok())
        .and_then(|mut slot| slot.take())
}

/// Redirects log output to `dir`, flushing the current file first.
///
/// Used to keep logging alive across USB share when /mnt/onboard is unmounted.
///
/// This function creates a new rolling file appender in the specified directory and updates the
/// logging system to use it. The old appender is dropped, which flushes any buffered data to disk
/// after the new appender is in place to avoid log loss.
pub fn redirect_log_to_dir(dir: &Path, settings: &LoggingSettings) -> Result<(), Error> {
    ensure!(
        dir.is_absolute(),
        "log_dir must be absolute, got {}",
        dir.display()
    );

    let (Some(writer_swap), Some(guard_mutex)) = (WRITER_INNER.get(), LOG_GUARD.get()) else {
        return Ok(());
    };

    fs::create_dir_all(dir)
        .with_context(|| format!("can't create log directory {}", dir.display()))?;

    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::NEVER)
        .filename_prefix(format!("{}{}", LOG_FILE_PREFIX, get_run_id()))
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(settings.max_files)
        .build(dir)
        .context("can't build log appender for redirect")?;

    let (non_blocking, new_guard) = tracing_appender::non_blocking(appender);

    writer_swap.store(Arc::new(non_blocking));

    let old_guard = {
        let mut guard_opt = guard_mutex
            .lock()
            .map_err(|e| anyhow::anyhow!("failed to get lock for guard during redirect: {e}"))?;
        let old = guard_opt.take();
        *guard_opt = Some(new_guard);
        old
    };

    drop(old_guard);

    eprintln!(
        "Cadmus logs redirected to: {}",
        dir.join(log_file_name()).display()
    );

    Ok(())
}

/// Builds an `EnvFilter` from settings or environment variables.
///
/// The function checks for the `RUST_LOG` environment variable first, which
/// overrides the `level` setting. If `RUST_LOG` is not set, it uses the
/// directives from [`filter_directives`].
///
/// # Arguments
///
/// * `settings` - Logging settings containing the default level
///
/// # Returns
///
/// Returns a configured `EnvFilter` instance.
///
/// # Errors
///
/// Returns an error if the log level string cannot be parsed.
///
/// # Example Filter Syntax
///
/// ```bash
/// # Global level
/// RUST_LOG=debug
///
/// # Per-module levels
/// RUST_LOG=cadmus::view=trace,info
///
/// # Complex filtering
/// RUST_LOG=warn,cadmus::document=debug,cadmus::sync=trace
/// ```
fn build_filter(settings: &LoggingSettings) -> Result<EnvFilter, Error> {
    if let Ok(filter) = EnvFilter::try_from_default_env() {
        return Ok(filter);
    }

    EnvFilter::builder()
        .parse(filter_directives(settings))
        .context("invalid logging level")
}

include!(concat!(env!("OUT_DIR"), "/cadmus_log_targets.rs"));

/// Builds the directive string for `EnvFilter` from settings.
///
/// With third-party logging enabled, the level or directive string is used as
/// is. Otherwise `off` comes first so third-party output is dropped, followed
/// by one directive per Cadmus target at the last plain level in the string
/// (`info` when it has none). Every other directive (a target, optionally with
/// a level) is appended last so the user's directives win. Plain levels are
/// never appended, as they would replace the global `off`.
///
/// ```text
/// level = "debug"
/// => off,article_fetcher=debug,build_deps=debug,cadmus=debug,cadmus_core=debug,...
///
/// level = "warn,cadmus_core::view=trace"
/// => off,article_fetcher=warn,build_deps=warn,cadmus=warn,cadmus_core=warn,...,cadmus_core::view=trace
///
/// level = "debug", enable_third_party_log = true
/// => debug
/// ```
fn filter_directives(settings: &LoggingSettings) -> String {
    let level = settings.level.trim();
    let level = if level.is_empty() { "info" } else { level };

    if settings.enable_third_party_log {
        return level.to_owned();
    }

    let cadmus_level = base_level(level);
    let mut directives = vec!["off".to_owned()];
    directives.extend(
        CADMUS_LOG_TARGETS
            .iter()
            .map(|target| format!("{target}={cadmus_level}")),
    );
    directives.extend(
        level
            .split(',')
            .map(str::trim)
            .filter(|d| !d.is_empty() && d.parse::<LevelFilter>().is_err())
            .map(str::to_owned),
    );
    directives.join(",")
}

/// Reports a value only when it differs from the last reported value.
///
/// The first value is always reported. Call [`Self::reset`] to start a new
/// period where the next value is reported even if it matches the previous one.
#[derive(Debug)]
pub(crate) struct LogOnChange<T> {
    last: Option<T>,
}

impl<T> Default for LogOnChange<T> {
    fn default() -> Self {
        Self { last: None }
    }
}

impl<T: PartialEq> LogOnChange<T> {
    /// Records `value` and returns whether it differs from the last reported one.
    pub(crate) fn changed(&mut self, value: T) -> bool {
        if self.last.as_ref() == Some(&value) {
            return false;
        }
        self.last = Some(value);
        true
    }

    /// Clears the remembered value so the next value reports as the first.
    pub(crate) fn reset(&mut self) {
        self.last = None;
    }
}

/// Returns the base level of a level string: its last plain level directive, or `info` when it has none.
pub(crate) fn base_level(level: &str) -> &str {
    level
        .split(',')
        .map(str::trim)
        .rfind(|d| !d.is_empty() && d.parse::<LevelFilter>().is_ok())
        .unwrap_or("info")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn log_on_change_reports_first_value() {
        let mut log = LogOnChange::default();
        assert!(log.changed(1));
    }

    #[test]
    fn log_on_change_suppresses_repeats() {
        let mut log = LogOnChange::default();
        assert!(log.changed(1));
        assert!(!log.changed(1));
        assert!(!log.changed(1));
    }

    #[test]
    fn log_on_change_reports_changes() {
        let mut log = LogOnChange::default();
        assert!(log.changed(1));
        assert!(!log.changed(1));
        assert!(log.changed(2));
        assert!(!log.changed(2));
        assert!(log.changed(1));
    }

    #[test]
    fn log_on_change_reset_reports_first_value_again() {
        let mut log = LogOnChange::default();
        assert!(log.changed(1));
        assert!(!log.changed(1));
        log.reset();
        assert!(log.changed(1));
        assert!(!log.changed(1));
    }

    /// Guard that ensures `init_logging` is called at most once per test binary.
    ///
    /// `init_logging` registers a global tracing subscriber via `try_init()`, which
    /// panics (or returns an error) on a second call within the same process. All
    /// tests that need the logging statics populated must go through this helper.
    ///
    /// Initialise logging once for the whole test binary and return the log dir.
    ///
    /// Subsequent calls return the already-initialised directory, so the test can
    /// be run together with other tests without conflicts.
    ///
    /// `init_logging` is async (it starts the cancellable kernel-log task), so
    /// the `OnceLock` holds the directory and the first caller awaits the init.
    static LOGGING_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    static LOGGING_INIT: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

    async fn ensure_logging_init() -> &'static std::path::Path {
        LOGGING_INIT
            .get_or_init(|| async {
                crate::crypto::init_crypto_provider();
                let dir = TempDir::new().expect("failed to create temp dir for logging init");
                let settings = LoggingSettings {
                    enabled: true,
                    level: "info".to_string(),
                    max_files: 5,
                    directory: dir.path().to_path_buf(),
                    otlp_endpoint: None,
                    pyroscope_endpoint: None,
                    enable_kern_log: false,
                    enable_dbus_log: false,
                    enable_third_party_log: false,
                };
                init_logging(&settings, dir.path().to_path_buf())
                    .await
                    .expect("failed to initialize logging for tests");
                // The `TempDir` is intentionally leaked for the process lifetime:
                // the global appender keeps writing into it.
                let dir: &'static TempDir = Box::leak(Box::new(dir));
                let _ = LOGGING_DIR.set(dir.path().to_path_buf());
            })
            .await;
        LOGGING_DIR
            .get()
            .expect("logging initialised above")
            .as_path()
    }

    fn create_log_file(dir: &std::path::Path, index: usize) -> Result<(), Error> {
        let file_name = format!("{}{:04}.{}", LOG_FILE_PREFIX, index, LOG_FILE_SUFFIX);
        fs::write(dir.join(file_name), b"{}")?;
        Ok(())
    }

    fn collect_log_file_names(dir: &std::path::Path) -> Result<Vec<String>, Error> {
        let mut entries = collect_run_log_entries(dir)?;
        entries.sort_by_key(|entry| entry.file_name());
        Ok(entries
            .into_iter()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect())
    }

    /// Writes `line` through the appender installed by `init_logging` or
    /// `redirect_log_to_dir`.
    ///
    /// Writing through the appender instead of the subscriber keeps the check
    /// independent of the ambient `RUST_LOG` filter, which may drop even an
    /// `info!` event. The log file is created lazily on the first write.
    fn write_current_log_line(line: &str) {
        let writer_swap = WRITER_INNER
            .get()
            .expect("init_logging must install the writer before a redirect");
        let mut writer = writer_swap.load().as_ref().clone();
        std::io::Write::write_all(&mut writer, line.as_bytes()).expect("write log line");
    }

    #[test]
    fn test_cleanup_run_logs_removes_oldest_entries() -> Result<(), Error> {
        let temp_dir = TempDir::new()?;
        for index in 1..=5 {
            create_log_file(temp_dir.path(), index)?;
        }

        cleanup_run_logs(temp_dir.path(), 3)?;

        let remaining = collect_log_file_names(temp_dir.path())?;
        assert_eq!(remaining.len(), 3);
        assert_eq!(
            remaining,
            vec![
                format!("{}0003.{}", LOG_FILE_PREFIX, LOG_FILE_SUFFIX),
                format!("{}0004.{}", LOG_FILE_PREFIX, LOG_FILE_SUFFIX),
                format!("{}0005.{}", LOG_FILE_PREFIX, LOG_FILE_SUFFIX),
            ]
        );

        Ok(())
    }

    #[test]
    fn test_cleanup_run_logs_max_files_zero_keeps_all() -> Result<(), Error> {
        let temp_dir = TempDir::new()?;
        for index in 1..=3 {
            create_log_file(temp_dir.path(), index)?;
        }

        cleanup_run_logs(temp_dir.path(), 0)?;

        let remaining = collect_log_file_names(temp_dir.path())?;
        assert_eq!(remaining.len(), 3);

        Ok(())
    }

    /// Verify that `redirect_log_to_dir` creates a log file in the new target
    /// directory and that the file name matches the expected `cadmus-<run_id>.json`
    /// pattern.
    ///
    /// # Why this test needs `init_logging`
    ///
    /// `redirect_log_to_dir` is a no-op when the global `WRITER_INNER` / `LOG_GUARD`
    /// statics are unset. Those statics are populated only by `init_logging`, so we
    /// must call it (once, via `ensure_logging_init`) before exercising the redirect
    /// path. The `ensure_logging_init` helper uses a `OnceLock` so that the global
    /// tracing subscriber is registered at most once per test binary, avoiding the
    /// "subscriber already set" error that `try_init()` would otherwise produce.
    ///
    /// The write goes through the redirected appender rather than the subscriber,
    /// so an ambient `RUST_LOG` that filters out `info!` cannot hide the file.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_redirect_log_to_dir_creates_log_file_in_new_dir() -> Result<(), Error> {
        ensure_logging_init().await;

        let redirect_dir = TempDir::new()?;

        let settings = LoggingSettings {
            enabled: true,
            level: "info".to_string(),
            max_files: 5,
            directory: redirect_dir.path().to_path_buf(),
            otlp_endpoint: None,
            pyroscope_endpoint: None,
            enable_kern_log: false,
            enable_dbus_log: false,
            enable_third_party_log: false,
        };

        redirect_log_to_dir(redirect_dir.path(), &settings)?;
        write_current_log_line("test redirect log event\n");

        let expected_file_name = log_file_name();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut log_files = collect_log_file_names(redirect_dir.path())?;
        while !log_files.iter().any(|name| name == &expected_file_name)
            && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            log_files = collect_log_file_names(redirect_dir.path())?;
        }

        assert!(
            !log_files.is_empty(),
            "expected at least one log file in the redirect directory, but found none"
        );

        assert!(
            log_files.iter().any(|name| name == &expected_file_name),
            "expected a log file named '{}' in redirect dir, but found: {:?}",
            expected_file_name,
            log_files,
        );

        Ok(())
    }

    #[test]
    fn default_filter_scopes_level_to_cadmus_targets() {
        let settings = LoggingSettings {
            level: "debug".to_string(),
            ..Default::default()
        };
        let filter = filter_directives(&settings);
        assert!(filter.starts_with("off,"));
        assert!(filter.contains("cadmus_core=debug"));
        assert!(!filter.contains("xml5ever"));
        EnvFilter::builder()
            .parse(&filter)
            .expect("generated directives must parse");
    }

    #[test]
    fn third_party_log_uses_global_level() {
        let settings = LoggingSettings {
            level: "debug".to_string(),
            enable_third_party_log: true,
            ..Default::default()
        };
        assert_eq!(filter_directives(&settings), "debug");
    }

    #[test]
    fn expert_directive_is_layered_over_cadmus_filters() {
        let settings = LoggingSettings {
            level: "warn,cadmus::view=trace".to_string(),
            ..Default::default()
        };
        let filter = filter_directives(&settings);
        assert!(filter.starts_with("off,"));
        assert!(filter.contains(",cadmus_core=warn,"));
        assert!(filter.ends_with(",cadmus::view=trace"));
        assert!(!filter.contains(",warn,"));
        EnvFilter::builder()
            .parse(&filter)
            .expect("layered directives must parse");
    }

    #[test]
    fn expert_directive_without_bare_level_defaults_cadmus_to_info() {
        let settings = LoggingSettings {
            level: "cadmus::view=trace".to_string(),
            ..Default::default()
        };
        let filter = filter_directives(&settings);
        assert!(filter.contains(",cadmus_core=info,"));
        assert!(filter.ends_with(",cadmus::view=trace"));
    }

    #[test]
    fn target_only_directive_is_kept_as_override() {
        let settings = LoggingSettings {
            level: "cadmus_core::view,cadmus=debug".to_string(),
            ..Default::default()
        };
        let filter = filter_directives(&settings);
        assert!(filter.contains(",cadmus_core=info,"));
        assert!(filter.ends_with(",cadmus_core::view,cadmus=debug"));
        EnvFilter::builder()
            .parse(&filter)
            .expect("target-only directives must parse");
    }

    #[test]
    fn bare_level_in_expert_directive_keeps_dependencies_off() {
        let settings = LoggingSettings {
            level: "debug,cadmus_core::view=trace".to_string(),
            ..Default::default()
        };
        let filter = EnvFilter::builder()
            .parse(filter_directives(&settings))
            .expect("directives must parse");
        let subscriber = tracing_subscriber::registry().with(filter);

        tracing::subscriber::with_default(subscriber, || {
            assert!(!tracing::enabled!(target: "xml5ever", tracing::Level::WARN));
            assert!(tracing::enabled!(target: "cadmus_core", tracing::Level::DEBUG));
            assert!(tracing::enabled!(
                target: "cadmus_core::view",
                tracing::Level::TRACE
            ));
        });
    }

    #[test]
    fn base_level_is_the_last_plain_level() {
        assert_eq!(
            base_level("warn,cadmus_core::view=trace")
                .parse::<tracing::Level>()
                .ok(),
            Some(tracing::Level::WARN)
        );
        assert_eq!(base_level("cadmus::view=trace"), "info");
        assert_eq!(base_level(""), "info");
    }
}
