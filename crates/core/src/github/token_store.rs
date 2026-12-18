//! GitHub token saved in the Cadmus database.

use crate::encryption::{Encryption, EncryptionError, Purpose};
use secrecy::{ExposeSecret, SecretString};

/// The GitHub token saved in the Cadmus database.
#[derive(Clone)]
pub struct TokenStore {
    pool: sqlx::SqlitePool,
    encryption: Encryption,
}

impl TokenStore {
    /// Creates a store backed by `database`'s connection pool and `encryption`.
    pub fn new(database: &crate::db::Database, encryption: &Encryption) -> Self {
        Self {
            pool: database.pool().clone(),
            encryption: encryption.clone(),
        }
    }

    /// Persists a GitHub OAuth token in the database for reuse across app restarts.
    ///
    /// Replaces any previously stored token.
    ///
    /// # Errors
    ///
    /// Returns an error string if the token cannot be encrypted or written.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn save(&self, token: &SecretString) -> Result<(), String> {
        tracing::debug!("Saving GitHub token");
        let encrypted = self
            .encryption
            .encrypt(Purpose::GithubToken, token)
            .map_err(|error| format!("Failed to encrypt GitHub token: {error}"))?;
        sqlx::query!(
            "INSERT INTO github_token (id, token) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET token = excluded.token",
            encrypted.as_slice()
        )
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to save GitHub token: {e}"))?;
        tracing::info!("GitHub token saved");
        Ok(())
    }

    /// Loads a previously saved GitHub OAuth token from the database.
    ///
    /// Returns `None` if no token is stored (first-time setup).
    ///
    /// # Errors
    ///
    /// Returns an error string if the query fails.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn load(&self) -> Result<Option<SecretString>, String> {
        tracing::debug!("Loading GitHub token");
        let blob = sqlx::query_scalar!("SELECT token FROM github_token WHERE id = 1")
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| format!("Failed to load GitHub token: {e}"))?;
        let Some(blob) = blob else {
            tracing::debug!("No saved token found");
            return Ok(None);
        };

        match self.encryption.decrypt(Purpose::GithubToken, &blob) {
            Ok(plaintext) => match String::from_utf8(plaintext.expose_secret().to_vec()) {
                Ok(token) => {
                    tracing::info!("GitHub token loaded from database");
                    Ok(Some(SecretString::from(token)))
                }
                Err(_) => {
                    tracing::warn!("Saved GitHub token is not valid UTF-8; deleting it");
                    self.delete_if_unchanged(&blob).await?;
                    Ok(None)
                }
            },
            Err(EncryptionError::Decrypt) => {
                tracing::warn!("Saved GitHub token could not be decrypted; deleting it");
                self.delete_if_unchanged(&blob).await?;
                Ok(None)
            }
            Err(EncryptionError::Unavailable) => {
                tracing::warn!("Device key unavailable; leaving saved GitHub token untouched");
                Ok(None)
            }
        }
    }

    /// Deletes the saved GitHub OAuth token from the database.
    ///
    /// Called when a saved token is found to be invalid or revoked, so the next
    /// authentication attempt starts fresh via device flow.
    ///
    /// Returns `Ok(())` if a token was deleted or none existed.
    ///
    /// # Errors
    ///
    /// Returns an error string if the delete fails.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn delete(&self) -> Result<(), String> {
        tracing::debug!("Deleting GitHub token");
        sqlx::query!("DELETE FROM github_token")
            .execute(&self.pool)
            .await
            .map_err(|e| format!("Failed to delete GitHub token: {e}"))?;
        tracing::info!("GitHub token deleted");
        Ok(())
    }

    /// Deletes the saved token only if it still holds `blob`, the value that
    /// failed to decrypt, so a token saved since that read is kept.
    async fn delete_if_unchanged(&self, blob: &[u8]) -> Result<(), String> {
        sqlx::query!("DELETE FROM github_token WHERE id = 1 AND token = ?", blob)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("Failed to delete unreadable GitHub token: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use secrecy::ExposeSecret;

    async fn test_db() -> Database {
        let mut db = Database::new(":memory:").await.unwrap();
        db.init_for_test(0).await.unwrap();
        db
    }

    async fn stored_rows(db: &Database) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM github_token")
            .fetch_one(db.pool())
            .await
            .expect("count rows")
    }

    #[tokio::test]
    async fn cleanup_keeps_a_token_saved_after_the_failed_read() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());
        TokenStore::new(&db, &Encryption::from_key_bytes([7; 32]))
            .save(&SecretString::from("gho_other_device".to_owned()))
            .await
            .expect("save other device token");
        let failed: Vec<u8> = sqlx::query_scalar("SELECT token FROM github_token WHERE id = 1")
            .fetch_one(db.pool())
            .await
            .expect("read failed blob");
        store
            .save(&SecretString::from("gho_new".to_owned()))
            .await
            .expect("save new token");

        store.delete_if_unchanged(&failed).await.expect("cleanup");

        assert_eq!(
            store
                .load()
                .await
                .expect("load")
                .expect("token")
                .expose_secret(),
            "gho_new"
        );
    }

    #[tokio::test]
    async fn save_and_load_round_trips() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());

        store
            .save(&SecretString::from("gho_saved".to_owned()))
            .await
            .expect("save");
        let loaded = store.load().await.expect("load");

        assert_eq!(
            loaded.expect("token").expose_secret(),
            "gho_saved",
            "save must persist the token for load"
        );
    }

    #[tokio::test]
    async fn stored_column_is_not_plain_token() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());

        store
            .save(&SecretString::from("gho_plain".to_owned()))
            .await
            .expect("save");
        let stored: Vec<u8> = sqlx::query_scalar("SELECT token FROM github_token WHERE id = 1")
            .fetch_one(db.pool())
            .await
            .expect("stored token");

        assert_ne!(stored, b"gho_plain");
    }

    #[tokio::test]
    async fn load_returns_none_when_missing() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());

        assert!(store.load().await.expect("load").is_none());
    }

    #[tokio::test]
    async fn delete_is_idempotent() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());
        store
            .save(&SecretString::from("gho_saved".to_owned()))
            .await
            .expect("save");

        store.delete().await.expect("first delete");
        assert!(store.load().await.expect("load").is_none());
        store.delete().await.expect("second delete");
    }

    #[tokio::test]
    async fn save_overwrites_existing_token() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());

        store
            .save(&SecretString::from("gho_first".to_owned()))
            .await
            .expect("first save");
        store
            .save(&SecretString::from("gho_second".to_owned()))
            .await
            .expect("second save");

        assert_eq!(
            store
                .load()
                .await
                .expect("load")
                .expect("token")
                .expose_secret(),
            "gho_second"
        );
        assert_eq!(stored_rows(&db).await, 1, "only one token row may exist");
    }

    #[tokio::test]
    async fn row_under_another_key_is_deleted_and_loads_as_none() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());
        store
            .save(&SecretString::from("gho_from_other_device".to_owned()))
            .await
            .expect("save");

        let other_store = TokenStore::new(&db, &Encryption::from_key_bytes([7; 32]));
        assert!(
            other_store.load().await.expect("load").is_none(),
            "a token from another device must not load"
        );
        assert_eq!(
            stored_rows(&db).await,
            0,
            "an undecryptable row must be deleted"
        );
    }

    #[tokio::test]
    async fn unavailable_save_writes_nothing() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::unavailable());

        assert!(
            store
                .save(&SecretString::from("gho_unsaved".to_owned()))
                .await
                .is_err(),
            "save without a key must fail"
        );
        assert_eq!(
            stored_rows(&db).await,
            0,
            "an unavailable save must not write a row"
        );
    }

    #[tokio::test]
    async fn unavailable_load_keeps_row_and_returns_none() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());
        store
            .save(&SecretString::from("gho_saved".to_owned()))
            .await
            .expect("save");

        let unavailable = TokenStore::new(&db, &Encryption::unavailable());
        assert!(unavailable.load().await.expect("load").is_none());
        assert_eq!(
            stored_rows(&db).await,
            1,
            "an unavailable load must keep the stored row"
        );
        assert_eq!(
            store
                .load()
                .await
                .expect("load")
                .expect("token")
                .expose_secret(),
            "gho_saved"
        );
    }
}
