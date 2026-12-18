//! One-time import of the legacy GitHub token file into the database.
//!
//! Earlier builds stored the device-flow OAuth token in a file named
//! `.github_token` in the install directory. Two migrations hand it over:
//! the import encrypts the token and inserts it into the `github_token` table
//! without overwriting a token already stored there, and a second migration
//! removes the file once the import is recorded as succeeded.
//!
//! # Idempotency
//!
//! A missing file is treated as already migrated. Once the import has
//! succeeded it never runs again, so a token that OTA later clears from the
//! database is not imported a second time, even while removing the file keeps
//! failing. The removal only deletes the file and retries on every startup
//! until it succeeds. When the device key is unavailable the import fails
//! without inserting, the removal keeps the file, and both retry on the next
//! startup.

use std::io::ErrorKind;
use std::path::Path;

use anyhow::Context;
use sqlx::SqlitePool;

use crate::encryption::{Encryption, Purpose};
use secrecy::{ExposeSecret, SecretString};

/// Filename of the legacy token file in the install directory.
const LEGACY_TOKEN_FILENAME: &str = ".github_token";

crate::migration!(
    /// Imports the legacy `.github_token` file from the install directory into
    /// the `github_token` table, encrypted.
    ///
    /// An existing database token takes precedence. The file is left for
    /// `v2_remove_github_token_file`. Returns an error if the file cannot be
    /// read, encrypted, or stored so the runner retries on the next startup.
    "v1_import_github_token_file",
    async fn import_github_token_file(ctx: &mut crate::db::migrations::MigrationContext<'_>) {
        import_token_file(ctx.pool, &ctx.device.install_dir, &ctx.encryption).await
    }
);

crate::migration!(
    /// Removes the legacy `.github_token` file once
    /// `v1_import_github_token_file` is recorded as succeeded.
    ///
    /// Never inserts a token. Returns an error, keeping the file, while the
    /// import has not succeeded or the file cannot be removed, so the runner
    /// retries on the next startup.
    ///
    /// TODO: the runner does not stop at a failed migration, so this
    /// checks the import's status itself. Replace the check with a declared
    /// dependency on `v1_import_github_token_file` once migrations support it.
    "v2_remove_github_token_file",
    async fn remove_github_token_file(ctx: &mut crate::db::migrations::MigrationContext<'_>) {
        remove_token_file(ctx.pool, &ctx.device.install_dir).await
    }
);

async fn import_token_file(
    pool: &SqlitePool,
    install_dir: &Path,
    encryption: &Encryption,
) -> anyhow::Result<()> {
    let path = install_dir.join(LEGACY_TOKEN_FILENAME);

    let content = match tokio::fs::read_to_string(&path).await {
        Ok(content) => SecretString::from(content),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| {
                format!("failed to read legacy GitHub token file {}", path.display())
            });
        }
    };

    let token = SecretString::from(content.expose_secret().trim().to_owned());
    if !token.expose_secret().is_empty() {
        let encrypted = encryption
            .encrypt(Purpose::GithubToken, &token)
            .with_context(|| {
                format!(
                    "failed to encrypt legacy GitHub token from {}",
                    path.display()
                )
            })?;
        sqlx::query!(
            "INSERT INTO github_token (id, token) VALUES (1, ?) ON CONFLICT(id) DO NOTHING",
            encrypted.as_slice()
        )
        .execute(pool)
        .await
        .with_context(|| {
            format!(
                "failed to store legacy GitHub token from {} in the database",
                path.display()
            )
        })?;

        tracing::info!(
            path = %path.display(),
            "imported legacy GitHub token into the database"
        );
    }

    Ok(())
}

async fn remove_token_file(pool: &SqlitePool, install_dir: &Path) -> anyhow::Result<()> {
    let path = install_dir.join(LEGACY_TOKEN_FILENAME);
    let import_id = import_github_token_file::MIGRATION_ID;
    let imported = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM _cadmus_migrations WHERE id = ? AND status = 'success'",
        import_id
    )
    .fetch_one(pool)
    .await
    .context("failed to read the legacy GitHub token import status")?;
    if imported == 0 {
        anyhow::bail!(
            "legacy GitHub token import has not succeeded; keeping {}",
            path.display()
        );
    }

    match tokio::fs::remove_file(&path).await {
        Ok(()) => {
            tracing::info!(path = %path.display(), "removed legacy GitHub token file");
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| {
            format!(
                "failed to remove legacy GitHub token file {}",
                path.display()
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::github::token_store::TokenStore;

    async fn migrated_db() -> Database {
        let mut db = Database::new(":memory:").await.expect("in-memory db");
        db.init_for_test(0).await.expect("run migrations");
        db
    }

    async fn stored_token(db: &Database) -> Option<String> {
        use secrecy::ExposeSecret;
        TokenStore::new(db, &Encryption::development())
            .load()
            .await
            .expect("load token")
            .map(|token| token.expose_secret().to_owned())
    }

    async fn row_count(db: &Database) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM github_token")
            .fetch_one(db.pool())
            .await
            .expect("count rows")
    }

    async fn forget_import(db: &Database) {
        sqlx::query("DELETE FROM _cadmus_migrations WHERE id = ?")
            .bind(import_github_token_file::MIGRATION_ID)
            .execute(db.pool())
            .await
            .expect("forget import status");
    }

    #[tokio::test]
    async fn imports_trimmed_token_then_removes_file() {
        let db = migrated_db().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LEGACY_TOKEN_FILENAME);
        tokio::fs::write(&path, "  gho_secret_token\n\t")
            .await
            .expect("write token file");

        import_token_file(db.pool(), dir.path(), &Encryption::development())
            .await
            .expect("import token");
        assert!(path.exists(), "the import leaves the file for the removal");
        remove_token_file(db.pool(), dir.path())
            .await
            .expect("remove token file");

        assert_eq!(stored_token(&db).await.as_deref(), Some("gho_secret_token"));
        assert!(!path.exists(), "legacy token file must be removed");
    }

    #[tokio::test]
    async fn missing_file_is_noop() {
        let db = migrated_db().await;
        let dir = tempfile::tempdir().expect("tempdir");

        import_token_file(db.pool(), dir.path(), &Encryption::development())
            .await
            .expect("import token");
        remove_token_file(db.pool(), dir.path())
            .await
            .expect("remove token file");

        assert_eq!(stored_token(&db).await, None);
    }

    #[tokio::test]
    async fn keeps_existing_database_token_and_removes_file() {
        let db = migrated_db().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LEGACY_TOKEN_FILENAME);
        tokio::fs::write(&path, "gho_file_token")
            .await
            .expect("write token file");
        TokenStore::new(&db, &Encryption::development())
            .save(&secrecy::SecretString::from(
                "gho_existing_token".to_owned(),
            ))
            .await
            .expect("save existing token");

        import_token_file(db.pool(), dir.path(), &Encryption::development())
            .await
            .expect("import token");
        remove_token_file(db.pool(), dir.path())
            .await
            .expect("remove token file");

        assert_eq!(
            stored_token(&db).await.as_deref(),
            Some("gho_existing_token")
        );
        assert!(!path.exists(), "legacy token file must be removed");
    }

    #[tokio::test]
    async fn empty_file_is_removed_without_row() {
        let db = migrated_db().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LEGACY_TOKEN_FILENAME);
        tokio::fs::write(&path, " \n\t ")
            .await
            .expect("write empty token file");

        import_token_file(db.pool(), dir.path(), &Encryption::development())
            .await
            .expect("import token");
        remove_token_file(db.pool(), dir.path())
            .await
            .expect("remove token file");

        assert_eq!(stored_token(&db).await, None);
        assert!(!path.exists(), "legacy token file must be removed");
    }

    #[tokio::test]
    async fn unavailable_keeps_file_and_inserts_nothing() {
        let db = migrated_db().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LEGACY_TOKEN_FILENAME);
        tokio::fs::write(&path, "gho_file_token")
            .await
            .expect("write token file");

        import_token_file(db.pool(), dir.path(), &Encryption::unavailable())
            .await
            .expect_err("import without a key must fail");

        assert!(path.exists(), "legacy token file must be kept on failure");
        assert_eq!(row_count(&db).await, 0, "nothing may be inserted");
    }

    #[tokio::test]
    async fn removal_keeps_file_until_import_succeeded() {
        let db = migrated_db().await;
        forget_import(&db).await;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LEGACY_TOKEN_FILENAME);
        tokio::fs::write(&path, "gho_file_token")
            .await
            .expect("write token file");

        remove_token_file(db.pool(), dir.path())
            .await
            .expect_err("removal before the import must fail");

        assert!(path.exists(), "the file must be kept for the import");
    }

    #[tokio::test]
    async fn retried_removal_does_not_restore_a_cleared_token() {
        let db = migrated_db().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LEGACY_TOKEN_FILENAME);
        tokio::fs::write(&path, "gho_rejected_token")
            .await
            .expect("write token file");
        import_token_file(db.pool(), dir.path(), &Encryption::development())
            .await
            .expect("import token");
        TokenStore::new(&db, &Encryption::development())
            .delete()
            .await
            .expect("clear rejected token");

        remove_token_file(db.pool(), dir.path())
            .await
            .expect("remove token file");

        assert_eq!(row_count(&db).await, 0, "a cleared token stays cleared");
        assert!(!path.exists(), "legacy token file must be removed");
    }
}
