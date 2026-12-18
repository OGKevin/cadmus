//! Example store embedded in `docs/src/contributing/sensitive-data.md`.

use cadmus_core::encryption::{Encryption, EncryptionError, Purpose};
use secrecy::{ExposeSecret, SecretString};
use sqlx::SqlitePool;

/// A single secret kept encrypted in the `secret` table.
pub struct SecretStore {
    pool: SqlitePool,
    encryption: Encryption,
}

impl SecretStore {
    /// Creates a store that encrypts with the app's `Encryption`.
    pub fn new(pool: SqlitePool, encryption: &Encryption) -> Self {
        Self {
            pool,
            encryption: encryption.clone(),
        }
    }

    /// Encrypts `secret` and writes it. Nothing is written without a key.
    pub async fn save(&self, secret: &SecretString) -> anyhow::Result<()> {
        let blob = self.encryption.encrypt(Purpose::GithubToken, secret)?;
        sqlx::query(
            "INSERT INTO secret (id, value) VALUES (1, ?) \
             ON CONFLICT(id) DO UPDATE SET value = excluded.value",
        )
        .bind(blob)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Reads and decrypts the secret.
    ///
    /// A value that cannot be decrypted is reported as an error and stays
    /// stored; deleting it is the caller's choice. Without a key the value reads
    /// as absent and is kept, because a later run may have the key again.
    pub async fn load(&self) -> anyhow::Result<Option<SecretString>> {
        let blob: Option<Vec<u8>> = sqlx::query_scalar("SELECT value FROM secret WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        let Some(blob) = blob else {
            return Ok(None);
        };
        match self.encryption.decrypt(Purpose::GithubToken, &blob) {
            Ok(plaintext) => Ok(Some(SecretString::from(String::from_utf8(
                plaintext.expose_secret().to_vec(),
            )?))),
            Err(EncryptionError::Unavailable) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}
