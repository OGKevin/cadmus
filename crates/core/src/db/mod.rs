pub mod backup;
pub mod migrations;
pub mod types;
pub mod version;

use anyhow::{Context, Error};
use log::LevelFilter;
use sqlx::ConnectOptions;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use crate::device::AppDevice;
use crate::encryption::Encryption;
use crate::settings::Settings;
use crate::version::get_current_version;

/// The filename of the SQLite database used by Cadmus.
pub const DB_FILENAME: &str = "cadmus.sqlite";

/// Connection to one SQLite file.
///
/// The owner picks the path and the migrator. This type does not apply Cadmus
/// startup policy (integrity, version gate, or backup).
#[derive(Clone)]
pub(crate) struct SqliteFile {
    pool: SqlitePool,
    /// The path to the database file.
    db_path: PathBuf,
    /// The directory containing the database file.
    ///
    /// Will be empty if the database path is in-memory or has no parent directory.
    db_dir: Option<PathBuf>,
}

impl SqliteFile {
    /// Open `path` and a pool, creating missing parent directories.
    ///
    /// Does not migrate. The owner passes its own migrator to
    /// [`SqliteFile::run_migrations`].
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(fields(db_path = %path.as_ref().display()))
    )]
    pub async fn connect<P: AsRef<Path> + std::fmt::Debug>(path: P) -> Result<Self, Error> {
        let path = path.as_ref();
        let db_dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf);

        if let Some(dir) = &db_dir {
            tokio::fs::create_dir_all(dir).await?;
        }

        let path_str = path.display().to_string();

        tracing::info!(db_path = %path_str, "connecting to database");

        let pool = open_pool(path).await?;
        tracing::info!(db_path = %path_str, "database connected");
        Ok(SqliteFile {
            pool,
            db_path: path.to_path_buf(),
            db_dir,
        })
    }

    /// Borrow the pool so callers can query without owning the file.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Path of the file on disk.
    ///
    /// Restore and backup address the file after the pool is closed, so the path
    /// has to outlive any one pool.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn path(&self) -> &Path {
        &self.db_path
    }

    /// Parent directory of the database file, when the path has one.
    ///
    /// In-memory databases have nowhere to put a backup, so callers must stop
    /// when this is `None`.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn dir(&self) -> Option<&Path> {
        self.db_dir.as_deref()
    }

    /// Close every connection so the process releases the file.
    ///
    /// Required before unmount, and before a later step replaces the file.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(db_path = %self.db_path.display()))
    )]
    pub async fn close(&self) {
        tracing::info!("closing database connection pool");
        self.pool.close().await;
        tracing::info!("database connection pool closed");
    }

    /// Open a new pool on the same path.
    ///
    /// The previous pool must already be closed. Restore uses this after it
    /// replaces the file with a backup.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(db_path = %self.db_path.display()))
    )]
    pub async fn reopen(&mut self) -> Result<(), Error> {
        self.pool = open_pool(&self.db_path).await?;
        Ok(())
    }

    /// Apply `migrator` to this file.
    ///
    /// The migrator belongs to the caller, so this type is not tied to one schema.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, migrator)))]
    pub async fn run_migrations(&self, migrator: &sqlx::migrate::Migrator) -> Result<(), Error> {
        migrator
            .run(&self.pool)
            .await
            .context("failed to run database migrations")?;
        Ok(())
    }
}

/// Database handle over async SQLx.
///
/// Callers use `async` methods on the pool directly and `.await` them.
#[derive(Clone)]
pub struct Database {
    file: SqliteFile,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database").finish()
    }
}

impl Database {
    /// Create a new database connection pool.
    ///
    /// Does not run any migrations — call [`Database::init`] after construction.
    ///
    /// # Arguments
    /// * `path` - Path to the SQLite database file (will be created if it doesn't exist)
    ///
    /// # Returns
    /// * `Ok(Database)` - Successfully connected database
    /// * `Err(Error)` - Connection failure
    #[cfg_attr(feature = "tracing", tracing::instrument(fields(db_path = %path.as_ref().display())))]
    pub async fn new<P: AsRef<Path> + std::fmt::Debug>(path: P) -> Result<Self, Error> {
        Ok(Self {
            file: SqliteFile::connect(path).await?,
        })
    }

    /// Close all connections in the pool, checkpointing WAL and releasing file handles.
    ///
    /// After calling this, no further database operations should be performed.
    /// This must be called before unmounting the filesystem that contains the database file,
    /// to ensure SQLite releases all file descriptors and flushes any pending WAL data.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn close(&self) {
        self.file.close().await;
    }

    /// Returns a reference to the SQLite connection pool.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn pool(&self) -> &SqlitePool {
        self.file.pool()
    }

    /// Path of this library database, so a caller can place a sibling file beside it.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// Returns a `MigrationRunner` bound to this database's pool.
    ///
    /// Use this to execute all registered runtime migrations after the
    /// database is initialized.
    pub fn migration_runner(&self) -> migrations::MigrationRunner {
        migrations::MigrationRunner::new(self.file.pool().clone())
    }

    /// Initialises the database for use by the application.
    ///
    /// Performs, in order:
    /// 1. Integrity check (`PRAGMA quick_check`).
    /// 2. Version gate — detects upgrades, downgrades, and fresh installs.
    /// 3. Restore from backup if corruption or downgrade is detected.
    /// 4. Schema and runtime migrations.
    /// 5. Version stamp update.
    /// 6. Post-migration backup (every startup when retention is greater than zero).
    ///
    /// Must be called once after [`Database::new`] before the database is used.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, device, settings, encryption))
    )]
    pub async fn init(
        &mut self,
        device: &AppDevice,
        backup_retention: usize,
        settings: &mut Settings,
        encryption: &Encryption,
    ) -> Result<(), Error> {
        let app_version = get_current_version();

        self.restore_if_needed(&app_version).await?;
        self.migrate(device, settings, encryption).await?;
        version::stamp_db_version(
            self.file.pool(),
            &app_version,
            &version::current_migration_hash(),
        )
        .await?;
        tracing::info!(app_version = %app_version, "database version stamped");
        self.create_version_backup(&app_version, backup_retention)
            .await?;
        Ok(())
    }

    /// Runs database initialization using a default [`TestDevice`](crate::device::test_device::TestDevice) for migrations.
    #[cfg(any(test, all(feature = "bench", not(feature = "kobo"))))]
    pub async fn init_for_test(&mut self, backup_retention: usize) -> Result<(), Error> {
        let device = crate::device::test_device::TestDevice::new();
        let mut settings = Settings::default();
        let encryption = Encryption::development();
        self.init(&device, backup_retention, &mut settings, &encryption)
            .await
    }

    /// Checks integrity and the version gate, restoring a backup when either fails.
    ///
    /// Corruption and downgrade are treated identically: close the pool, restore
    /// the best available backup for `app_version`, and reopen the pool so the
    /// caller can continue with migrations against a known-good database.
    ///
    /// Returns an error if a restore is needed but no backup directory or
    /// compatible backup exists.
    ///
    /// # Invariant
    ///
    /// `db_path` is always a real file path at the point where the pool is
    /// reopened. This is guaranteed because `db_dir` is `None` only for
    /// `:memory:` databases, which return early before reaching that point.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn restore_if_needed(
        &mut self,
        app_version: &crate::version::GitVersion,
    ) -> Result<(), Error> {
        tracing::info!("checking database integrity");
        let integrity = self.check_integrity().await;

        let gate = if integrity.is_ok() {
            version::check_version_gate(self.file.pool(), app_version).await?
        } else {
            version::VersionGateResult::Unknown
        };

        let needs_restore = integrity.is_err() || gate == version::VersionGateResult::Downgrade;

        if !needs_restore {
            log_version_gate(gate);
            return Ok(());
        }

        let Some(db_dir) = self.file.dir().map(Path::to_path_buf) else {
            if let Err(e) = integrity {
                tracing::error!(
                    app_version = %app_version,
                    "database corruption detected but no database directory available for backup restore"
                );
                return Err(e);
            }
            tracing::error!(
                app_version = %app_version,
                "downgrade detected but no database directory available for backup restore"
            );
            return Err(Error::msg(
                "downgrade detected but no database directory available for backup restore",
            ));
        };

        let db_version = if integrity.is_ok() {
            version::read_db_version(self.file.pool())
                .await?
                .unwrap_or_else(|| app_version.clone())
        } else {
            app_version.clone()
        };

        if integrity.is_err() {
            tracing::warn!(
                app_version = %app_version,
                "database corruption detected; attempting restore from backup"
            );
        } else {
            tracing::warn!(
                app_version = %app_version,
                db_version = %db_version,
                "database was touched by a newer Cadmus version; restoring backup"
            );
        }

        let backup_manager = backup::DbBackupManager::new(db_dir, app_version.clone());
        self.file.pool().close().await;

        let restore_context = if integrity.is_err() {
            "corruption detected but no compatible backup found to restore"
        } else {
            "downgrade detected but no compatible backup found to restore"
        };

        let backup_path = backup_manager
            .restore_best_backup(self.file.path(), &db_version)
            .await
            .map_err(|e| {
                tracing::error!(app_version = %app_version, error = %e, restore_context, "restore failed");
                Error::from(e).context(restore_context)
            })?;

        self.file.reopen().await?;

        tracing::info!(backup_path = %backup_path.display(), "database restored from backup");

        Ok(())
    }

    /// Creates a versioned backup after migrations on every startup.
    ///
    /// Skipped in test builds, when the database is in-memory (no `db_dir`),
    /// or when `retention` is zero.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn create_version_backup(
        &self,
        app_version: &crate::version::GitVersion,
        retention: usize,
    ) -> Result<(), Error> {
        let Some(db_dir) = self.file.dir().map(Path::to_path_buf) else {
            return Ok(());
        };

        if cfg!(test) {
            return Ok(());
        }

        if retention == 0 {
            tracing::debug!("database backups disabled (db_backup_retention = 0)");
            return Ok(());
        }

        let backup_manager = backup::DbBackupManager::new(db_dir, app_version.clone());
        backup_manager
            .create_backup(self.file.pool(), self.file.path(), retention)
            .await?;

        Ok(())
    }

    /// Runs schema migrations (sqlx) followed by runtime migrations.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, device, settings, encryption))
    )]
    async fn migrate(
        &mut self,
        device: &AppDevice,
        settings: &mut Settings,
        encryption: &Encryption,
    ) -> Result<(), Error> {
        tracing::info!("running schema migrations");
        {
            let migrator = sqlx::migrate!("./migrations");
            let migrations = self.file.run_migrations(&migrator);
            #[cfg(feature = "tracing")]
            let migrations = {
                use tracing::Instrument as _;
                migrations.instrument(tracing::info_span!("sqlx_migrations"))
            };
            migrations.await?;
        }

        tracing::info!("running runtime migrations");
        self.migration_runner()
            .run_all(device, settings, encryption)
            .await?;
        self.reclaim_free_pages().await?;

        Ok(())
    }

    /// Reclaims free pages left by `DROP TABLE` so the next backup does not
    /// copy them.
    ///
    /// `PRAGMA page_count`, `PRAGMA freelist_count`, and `VACUUM` are not in
    /// the offline query cache. Typed `query_scalar!` cannot describe them, so
    /// this uses untyped [`sqlx::query`] and [`sqlx::query_scalar`] the same
    /// way [`Database::check_integrity`] does for `PRAGMA wal_checkpoint`.
    ///
    /// In-memory databases have no file to shrink, so they return immediately.
    /// `VACUUM` failure is logged and ignored; a failed page-count read is
    /// returned.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn reclaim_free_pages(&self) -> Result<(), Error> {
        if self.file.dir().is_none() {
            return Ok(());
        }

        let page_count: i64 = sqlx::query_scalar("PRAGMA page_count")
            .fetch_one(self.file.pool())
            .await
            .context("failed to read PRAGMA page_count")?;
        let freelist_count: i64 = sqlx::query_scalar("PRAGMA freelist_count")
            .fetch_one(self.file.pool())
            .await
            .context("failed to read PRAGMA freelist_count")?;

        if freelist_count.saturating_mul(2) > page_count
            && let Err(error) = sqlx::query("VACUUM").execute(self.file.pool()).await
        {
            tracing::warn!(error = %error, "failed to vacuum library database");
        }

        Ok(())
    }

    /// Runs a lightweight SQLite integrity check.
    ///
    /// Checkpoints the WAL first so that any WAL corruption is caught and all
    /// WAL pages are flushed into the main file before `PRAGMA quick_check`
    /// runs. Without this, a corrupt WAL would be invisible to `quick_check`.
    ///
    /// `PRAGMA wal_checkpoint` returns nullable integer columns (`busy`, `log`,
    /// `checkpointed`) that sqlx typed macros cannot map, so an untyped
    /// [`sqlx::query()`] with `.execute()` is used — only the success or failure
    /// of the checkpoint matters here.
    ///
    /// Returns `Ok(())` if both the checkpoint and `PRAGMA quick_check` succeed.
    /// On failure, logs the error and returns it so the caller can decide
    /// whether to restore.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn check_integrity(&self) -> Result<(), Error> {
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(self.file.pool())
            .await
            .context("failed to run PRAGMA wal_checkpoint")?;

        let result: Option<String> = sqlx::query_scalar!("PRAGMA quick_check")
            .fetch_one(self.file.pool())
            .await
            .context("failed to run PRAGMA quick_check")?;

        if result == Some("ok".to_string()) {
            tracing::info!("database integrity check passed");
            Ok(())
        } else {
            tracing::error!(result = ?result, "database integrity check failed");
            Err(Error::msg(format!(
                "database integrity check failed: {:?}",
                result
            )))
        }
    }
}

/// Logs the outcome of a version gate check that does not require a restore.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(gate)))]
fn log_version_gate(gate: version::VersionGateResult) {
    match gate {
        version::VersionGateResult::Upgrade => {
            tracing::info!("database is from an older Cadmus version; upgrading");
        }
        version::VersionGateResult::Unknown => {
            tracing::info!("no version stamp found in database; treating as fresh install");
        }
        version::VersionGateResult::Current => {
            tracing::info!("database version matches current app version");
        }
        version::VersionGateResult::CompatibleDowngrade => {
            tracing::info!(
                "database was written by a newer Cadmus version with matching migrations"
            );
        }
        version::VersionGateResult::Downgrade => unreachable!(),
    }
}

/// Returns the maximum number of connections the pool for `path` may open.
///
/// Connections to an in-memory database share one cache, where a locked table
/// fails at once with `SQLITE_LOCKED` and the busy timeout does not apply. A
/// dropped transaction rolls back in the background, so a second connection can
/// hit its lock. One connection makes the next query wait for the rollback.
fn max_connections(path: &Path) -> u32 {
    if path == Path::new(":memory:") { 1 } else { 5 }
}

/// Opens a connection pool for the given SQLite database path.
///
/// A 30-second busy timeout keeps concurrent writers from failing with
/// `SQLITE_BUSY`. WAL is enabled with a best-effort pragma after the pool
/// connects rather than as a connect option: WAL persists on the database file,
/// so one success covers every later connection, and a corrupt database still
/// opens so the integrity check can detect it and restore a backup.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(path)))]
async fn open_pool(path: &Path) -> Result<SqlitePool, Error> {
    let path_str = path.display().to_string();
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path_str))?
        .create_if_missing(true)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(30))
        .log_slow_statements(LevelFilter::Warn, Duration::from_secs(2));

    let pool = SqlitePoolOptions::new()
        .max_connections(max_connections(path))
        .connect_with(options)
        .await
        .context("failed to open database pool")?;

    if let Err(error) = sqlx::query("PRAGMA journal_mode=WAL").execute(&pool).await {
        tracing::warn!(error = %error, "failed to enable WAL journal mode");
    }

    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_database_creation() {
        let mut db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.init_for_test(0).await.expect("failed to run migrations");

        let result: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='books'",
        )
        .fetch_one(db.pool())
        .await
        .expect("failed to query sqlite_master");
        assert_eq!(result.0, 1, "books table should exist after migrations");
    }

    #[tokio::test]
    async fn test_migrate_stamps_version_on_first_run() {
        let mut db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.init_for_test(0).await.expect("failed to run migrations");

        let version = version::read_db_version(db.pool()).await.unwrap();
        assert_eq!(
            version,
            Some(get_current_version()),
            "first migrate should stamp the database with the current app version"
        );
    }

    #[tokio::test]
    async fn test_migrate_current_version_is_idempotent() {
        let mut db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.init_for_test(0).await.expect("first migrate");
        db.init_for_test(0)
            .await
            .expect("second migrate should succeed (Current path)");

        let version = version::read_db_version(db.pool()).await.unwrap();
        assert_eq!(version, Some(get_current_version()));
    }

    #[tokio::test]
    async fn test_migrate_upgrade_from_older_version() {
        let mut db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.init_for_test(0).await.expect("initial migrate");

        let older = crate::version::GitVersion::parse("v0.0.1").unwrap();
        let migration_hash = version::current_migration_hash();
        version::stamp_db_version(db.pool(), &older, &migration_hash)
            .await
            .unwrap();

        db.init_for_test(0)
            .await
            .expect("migrate should succeed (Upgrade path)");

        let version = version::read_db_version(db.pool()).await.unwrap();
        assert_eq!(
            version,
            Some(get_current_version()),
            "migrate should re-stamp with current version after upgrade"
        );
    }

    #[tokio::test]
    async fn test_migrate_downgrade_without_db_dir_errors() {
        let mut db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.init_for_test(0).await.expect("initial migrate");

        let newer = crate::version::GitVersion::parse("v99.99.99").unwrap();
        let migration_hash = incompatible_migration_hash();
        version::stamp_db_version(db.pool(), &newer, &migration_hash)
            .await
            .unwrap();

        let err = db
            .init_for_test(0)
            .await
            .expect_err("init should fail on downgrade without db_dir");
        assert!(
            err.to_string().contains("no database directory available"),
            "unexpected error: {}",
            err
        );
    }

    #[tokio::test]
    async fn test_migrate_downgrade_with_db_dir_errors_without_backup() {
        let dir = tempfile::Builder::new()
            .prefix("cadmus-downgrade-no-backup-")
            .tempdir()
            .expect("failed to create temp dir");
        let db_path = dir.path().join("test.sqlite");

        let mut db = Database::new(db_path.to_str().unwrap())
            .await
            .expect("failed to create database");
        db.init_for_test(0).await.expect("initial migrate");

        let newer = crate::version::GitVersion::parse("v99.99.99").unwrap();
        let migration_hash = incompatible_migration_hash();
        version::stamp_db_version(db.pool(), &newer, &migration_hash)
            .await
            .unwrap();

        let err = db
            .init_for_test(0)
            .await
            .expect_err("init should fail when no backup is available");
        assert!(
            err.to_string().contains("no compatible backup found"),
            "unexpected error: {}",
            err
        );
    }

    #[tokio::test]
    async fn test_migrate_downgrade_with_db_dir_restores_backup() {
        let dir = tempfile::Builder::new()
            .prefix("cadmus-downgrade-restore-")
            .tempdir()
            .expect("failed to create temp dir");
        let db_path = dir.path().join("test.sqlite");

        let mut db = Database::new(db_path.to_str().unwrap())
            .await
            .expect("failed to create database");
        db.init_for_test(0).await.expect("initial migrate");

        let app_version = get_current_version();
        let backup_manager =
            backup::DbBackupManager::new(dir.path().to_path_buf(), app_version.clone());
        backup_manager
            .create_backup(db.pool(), &db_path, 2)
            .await
            .unwrap();

        let newer = crate::version::GitVersion::parse("v99.99.99").unwrap();
        let migration_hash = incompatible_migration_hash();
        version::stamp_db_version(db.pool(), &newer, &migration_hash)
            .await
            .unwrap();

        db.init_for_test(0)
            .await
            .expect("migrate should succeed on downgrade with db_dir (restore path)");

        let version = version::read_db_version(db.pool()).await.unwrap();
        assert_eq!(
            version,
            Some(get_current_version()),
            "migrate should re-stamp with current version after downgrade restore"
        );

        let demoted = dir
            .path()
            .join("backups")
            .join(format!("cadmus-{}-demoted.sqlite", newer));
        assert!(
            demoted.exists(),
            "demoted file should be named after the DB version ({}), not the app version",
            newer
        );
    }

    #[tokio::test]
    async fn test_check_integrity_passes_on_valid_database() {
        let db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.check_integrity()
            .await
            .expect("integrity check should pass on a fresh database");
    }

    #[tokio::test]
    async fn reclaim_free_pages_on_fresh_file_returns_ok() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("cadmus.sqlite");
        let mut db = Database::new(&db_path)
            .await
            .expect("failed to create database");
        db.init_for_test(0).await.expect("failed to run migrations");
        db.reclaim_free_pages()
            .await
            .expect("reclaim on a fresh file database");
    }

    #[tokio::test]
    async fn reclaim_free_pages_shrinks_a_freelist_heavy_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("cadmus.sqlite");
        let mut db = Database::new(&db_path)
            .await
            .expect("failed to create database");
        db.init_for_test(0).await.expect("failed to run migrations");

        sqlx::query("CREATE TABLE reclaim_pad (blob BLOB)")
            .execute(db.pool())
            .await
            .expect("create pad");
        sqlx::query("INSERT INTO reclaim_pad (blob) VALUES (zeroblob(1048576))")
            .execute(db.pool())
            .await
            .expect("pad");
        sqlx::query("DROP TABLE reclaim_pad")
            .execute(db.pool())
            .await
            .expect("drop pad");

        let before: i64 = sqlx::query_scalar("PRAGMA page_count")
            .fetch_one(db.pool())
            .await
            .expect("page_count before");
        db.reclaim_free_pages().await.expect("reclaim");
        let after: i64 = sqlx::query_scalar("PRAGMA page_count")
            .fetch_one(db.pool())
            .await
            .expect("page_count after");

        assert!(after < before);
    }

    /// A marker row written before the backup tells a restored database apart
    /// from the clean, equally stamped database `init` would create if it never
    /// restored anything.
    #[tokio::test]
    async fn test_init_restores_backup_on_corruption() {
        let dir = tempfile::Builder::new()
            .prefix("cadmus-corruption-restore-")
            .tempdir()
            .expect("failed to create temp dir");
        let db_path = dir.path().join("cadmus.sqlite");

        let mut db = Database::new(db_path.to_str().unwrap())
            .await
            .expect("failed to create database");
        db.init_for_test(0)
            .await
            .expect("failed to run initial migrations");

        sqlx::query("CREATE TABLE restore_marker (value TEXT NOT NULL)")
            .execute(db.pool())
            .await
            .expect("failed to create marker table");
        sqlx::query("INSERT INTO restore_marker (value) VALUES ('written before backup')")
            .execute(db.pool())
            .await
            .expect("failed to insert marker row");

        let app_version = get_current_version();
        let backup_manager =
            backup::DbBackupManager::new(dir.path().to_path_buf(), app_version.clone());
        backup_manager
            .create_backup(db.pool(), &db_path, 2)
            .await
            .unwrap();

        db.pool().close().await;

        {
            let mut bytes = std::fs::read(&db_path).expect("failed to read db file");
            for chunk in bytes[100..].chunks_mut(512) {
                chunk.fill(0xFF);
            }
            std::fs::write(&db_path, &bytes).expect("failed to write corrupted db");
        }

        let mut db = Database::new(db_path.to_str().unwrap())
            .await
            .expect("failed to reopen database");
        db.init_for_test(0)
            .await
            .expect("init should restore from backup on corruption");

        let marker: String = sqlx::query_scalar("SELECT value FROM restore_marker")
            .fetch_one(db.pool())
            .await
            .expect("restored database should retain the row written before the backup");
        assert_eq!(
            marker, "written before backup",
            "init must restore the backup instead of recreating an empty database"
        );

        let version = version::read_db_version(db.pool()).await.unwrap();
        assert_eq!(
            version,
            Some(get_current_version()),
            "restored database should be stamped with current version"
        );
    }

    /// A verified truncating checkpoint flushes every WAL frame into the main
    /// file first, so a surviving WAL cannot replay pages over the corruption
    /// and mask it from the integrity check.
    #[tokio::test]
    async fn test_check_integrity_fails_on_corrupted_database() {
        let dir = tempfile::Builder::new()
            .prefix("cadmus-integrity-test-")
            .tempdir()
            .expect("failed to create temp dir");
        let db_path = dir.path().join("corrupt.sqlite");

        let mut db = Database::new(db_path.to_str().unwrap())
            .await
            .expect("failed to create database");
        db.init_for_test(0).await.expect("failed to run migrations");

        backup::wal_checkpoint_truncate(db.pool())
            .await
            .expect("failed to flush WAL into the database file before corrupting it");
        db.pool().close().await;

        {
            let mut bytes = std::fs::read(&db_path).expect("failed to read db file");
            for chunk in bytes[100..].chunks_mut(512) {
                chunk.fill(0xFF);
            }
            std::fs::write(&db_path, &bytes).expect("failed to write corrupted db");
        }

        let db = Database::new(db_path.to_str().unwrap())
            .await
            .expect("failed to reopen database");
        let result = db.check_integrity().await;
        let err = result.expect_err("integrity check should fail on corrupted database");
        let err_msg = err.to_string();
        assert!(
            err_msg.contains("integrity check failed")
                || err_msg.contains("PRAGMA quick_check")
                || err_msg.contains("wal_checkpoint"),
            "expected integrity-related failure, got: {err_msg}"
        );
    }

    fn incompatible_migration_hash() -> version::MigrationHash {
        blake3::hash(uuid::Uuid::now_v7().as_bytes())
            .to_hex()
            .to_string()
            .parse()
            .unwrap()
    }
}
