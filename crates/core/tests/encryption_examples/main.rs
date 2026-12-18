//! Compiled examples embedded in `docs/src/contributing/sensitive-data.md`.

#![cfg(any(
    feature = "emulator",
    all(
        feature = "deviceless",
        not(any(feature = "kobo", feature = "emulator"))
    )
))]

mod secret_store;

use cadmus_core::encryption::{Encryption, KeySource};
use secrecy::{ExposeSecret, SecretString};
use secret_store::SecretStore;
use sqlx::SqlitePool;
use sqlx::sqlite::SqlitePoolOptions;

/// Opens an in-memory database with the example's `secret` table.
async fn secret_db() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory db");
    sqlx::query(
        "CREATE TABLE secret (
            id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
            value BLOB NOT NULL CHECK (length(value) > 0)
        ) STRICT",
    )
    .execute(&pool)
    .await
    .expect("create secret table");
    pool
}

/// Counts stored rows, to see whether a value was written or deleted.
async fn row_count(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM secret")
        .fetch_one(pool)
        .await
        .expect("count rows")
}

#[tokio::test]
async fn saved_secret_reads_back_on_the_same_device() {
    let pool = secret_db().await;
    let store = SecretStore::new(pool, &Encryption::development());

    store
        .save(&SecretString::from("hunter2".to_owned()))
        .await
        .expect("save");

    let loaded = store.load().await.expect("load").expect("secret");
    assert_eq!(loaded.expose_secret(), "hunter2");
}

#[tokio::test]
async fn secret_from_another_device_fails_and_stays_stored() {
    let pool = secret_db().await;
    SecretStore::new(pool.clone(), &Encryption::development())
        .save(&SecretString::from("hunter2".to_owned()))
        .await
        .expect("save");

    let dir = tempfile::tempdir().expect("tempdir");
    let other_device =
        Encryption::from_source(&KeySource::File(dir.path().join("device.key"))).await;
    let store = SecretStore::new(pool.clone(), &other_device);

    assert!(store.load().await.is_err());
    assert_eq!(row_count(&pool).await, 1);
}

#[tokio::test]
async fn without_a_key_nothing_is_written_and_nothing_is_lost() {
    let pool = secret_db().await;
    SecretStore::new(pool.clone(), &Encryption::development())
        .save(&SecretString::from("hunter2".to_owned()))
        .await
        .expect("save");
    let store = SecretStore::new(pool.clone(), &Encryption::unavailable());

    assert!(
        store
            .save(&SecretString::from("other".to_owned()))
            .await
            .is_err()
    );
    assert!(store.load().await.expect("load").is_none());
    assert_eq!(row_count(&pool).await, 1);
}
