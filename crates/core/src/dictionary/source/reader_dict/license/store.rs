//! Persistence of the reader.dict license, its dictionaries and pending requests.

use super::{
    LicenseError, LicenseItem, LicenseSnapshot, LicenseStatus, PendingRequest, RequestKind,
};
use crate::db::Database;
use crate::db::types::UnixTimestamp;
use crate::encryption::{Encryption, EncryptionError, Purpose};
use secrecy::{ExposeSecret, SecretString};
use sqlx::{SqliteConnection, SqlitePool};

/// The reader.dict token as it exists in the database.
pub(super) enum TokenState {
    Missing,
    Saved(SecretString),
    Unreadable,
    Unavailable,
}

/// The base address of a reader.dict server, under which its license, items and
/// requests are stored. A license saved for one address is never sent to
/// another.
#[derive(Clone, sqlx::Type)]
#[sqlx(transparent)]
struct Origin(String);

/// The stored license, dictionaries and requests of one [`Origin`].
#[derive(Clone)]
pub(super) struct LicenseStore {
    pool: SqlitePool,
    encryption: Encryption,
    origin: Origin,
}

impl LicenseStore {
    pub(super) fn new(database: &Database, encryption: &Encryption, origin: &str) -> Self {
        Self {
            pool: database.pool().clone(),
            encryption: encryption.clone(),
            origin: Origin(origin.to_owned()),
        }
    }

    /// Tests encryption by encrypting a probe value. Without a device key this
    /// fails before a Purchase exists.
    pub(super) fn can_encrypt(&self) -> bool {
        self.encryption
            .encrypt(
                Purpose::ReaderDictLicense,
                &SecretString::from("probe".to_owned()),
            )
            .is_ok()
    }

    pub(super) async fn token(&self) -> Result<TokenState, LicenseError> {
        let blob = sqlx::query_scalar!(
            "SELECT token FROM reader_dict_license WHERE origin = ?",
            self.origin
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;

        let Some(blob) = blob else {
            return Ok(TokenState::Missing);
        };

        match self.encryption.decrypt(Purpose::ReaderDictLicense, &blob) {
            Ok(plaintext) => match String::from_utf8(plaintext.expose_secret().to_vec()) {
                Ok(token) => Ok(TokenState::Saved(SecretString::from(token))),
                Err(_) => Ok(TokenState::Unreadable),
            },
            Err(EncryptionError::Decrypt) => Ok(TokenState::Unreadable),
            Err(EncryptionError::Unavailable) => Ok(TokenState::Unavailable),
        }
    }

    /// One transaction. A new token replaces the license: unflagged items and
    /// all requests go, flagged items stay, `rejected` is cleared.
    pub(super) async fn save_created(
        &self,
        token: Option<&SecretString>,
        request: &PendingRequest,
    ) -> Result<(), LicenseError> {
        let encrypted = match token {
            Some(token) => Some(self.encrypt_token(token)?),
            None => None,
        };

        let mut tx = self.pool.begin().await.map_err(storage)?;
        match encrypted {
            Some(blob) => {
                sqlx::query!(
                    "INSERT INTO reader_dict_license (origin, token, rejected) VALUES (?, ?, 0) ON CONFLICT(origin) DO UPDATE SET token = excluded.token, rejected = 0",
                    self.origin,
                    blob.as_slice()
                )
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
                sqlx::query!(
                    "DELETE FROM reader_dict_license_item WHERE origin = ? AND needs_restore = 0",
                    self.origin
                )
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
                sqlx::query!(
                    "DELETE FROM reader_dict_request WHERE origin = ?",
                    self.origin
                )
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            }
            None => {
                let present = sqlx::query_scalar!(
                    "SELECT rejected FROM reader_dict_license WHERE origin = ?",
                    self.origin
                )
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?;
                if present.is_none() {
                    return Err(LicenseError::Storage(
                        "no reader.dict license exists for this origin".to_owned(),
                    ));
                }
            }
        }

        let (kind, dictionary) = kind_to_db(&request.kind);
        sqlx::query!(
            "INSERT INTO reader_dict_request (origin, kind, dictionary, code, url, deadline) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(origin, kind, dictionary) DO UPDATE SET code = excluded.code, url = excluded.url, deadline = excluded.deadline",
            self.origin,
            kind,
            dictionary,
            request.code.as_str(),
            request.url.as_deref(),
            i64::from(request.deadline)
        )
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(())
    }

    /// Reads the items, pending requests and rejected flag in one transaction,
    /// so a check that commits in between cannot produce an answer that misses
    /// both its items and its ended request.
    pub(super) async fn snapshot(&self) -> Result<LicenseSnapshot, LicenseError> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        let items = items_in(&mut tx, &self.origin).await?;
        let requests = requests_in(&mut tx, &self.origin).await?;
        let rejected = is_rejected_in(&mut tx, &self.origin).await?;
        tx.commit().await.map_err(storage)?;
        Ok(LicenseSnapshot {
            items,
            requests,
            rejected,
        })
    }

    pub(super) async fn items(&self) -> Result<Vec<LicenseItem>, LicenseError> {
        let mut conn = self.pool.acquire().await.map_err(storage)?;
        items_in(&mut conn, &self.origin).await
    }

    pub(super) async fn requests(&self) -> Result<Vec<PendingRequest>, LicenseError> {
        let mut conn = self.pool.acquire().await.map_err(storage)?;
        requests_in(&mut conn, &self.origin).await
    }

    pub(super) async fn is_rejected(&self) -> Result<bool, LicenseError> {
        let mut conn = self.pool.acquire().await.map_err(storage)?;
        is_rejected_in(&mut conn, &self.origin).await
    }

    /// One transaction: replaces the unflagged items, keeps or updates flagged
    /// ones, and removes the ended requests.
    ///
    /// A flagged dictionary listed with a status other than `pending` takes
    /// the answer's status and order number and loses its flag. A `pending`
    /// answer for a flagged dictionary leaves the flagged row unchanged, and a
    /// flagged dictionary missing from the answer stays.
    pub(super) async fn save_check(
        &self,
        items: &[LicenseItem],
        ended: &[RequestKind],
    ) -> Result<(), LicenseError> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        sqlx::query!(
            "DELETE FROM reader_dict_license_item WHERE origin = ? AND needs_restore = 0",
            self.origin
        )
        .execute(&mut *tx)
        .await
        .map_err(storage)?;

        for item in items {
            match item.status {
                LicenseStatus::Pending => {
                    sqlx::query!(
                        "INSERT INTO reader_dict_license_item (origin, dictionary, status, purchase, needs_restore) VALUES (?, ?, ?, ?, 0) ON CONFLICT(origin, dictionary) DO NOTHING",
                        self.origin,
                        item.dictionary.as_str(),
                        status_to_db(item.status),
                        item.purchase.as_deref()
                    )
                    .execute(&mut *tx)
                    .await
                    .map_err(storage)?;
                }
                LicenseStatus::Active
                | LicenseStatus::Revoked
                | LicenseStatus::Unknown
                | LicenseStatus::NeedsRestore => {
                    sqlx::query!(
                        "INSERT INTO reader_dict_license_item (origin, dictionary, status, purchase, needs_restore) VALUES (?, ?, ?, ?, 0) ON CONFLICT(origin, dictionary) DO UPDATE SET status = excluded.status, purchase = excluded.purchase, needs_restore = 0",
                        self.origin,
                        item.dictionary.as_str(),
                        status_to_db(item.status),
                        item.purchase.as_deref()
                    )
                    .execute(&mut *tx)
                    .await
                    .map_err(storage)?;
                }
            }
        }

        for kind in ended {
            match kind {
                RequestKind::Purchase { dictionary } => {
                    sqlx::query!(
                        "DELETE FROM reader_dict_request WHERE origin = ? AND kind = 'purchase' AND dictionary = ?",
                        self.origin,
                        dictionary.as_str()
                    )
                    .execute(&mut *tx)
                    .await
                    .map_err(storage)?;
                }
                RequestKind::Restore => {
                    sqlx::query!(
                        "DELETE FROM reader_dict_request WHERE origin = ? AND kind = 'restore'",
                        self.origin
                    )
                    .execute(&mut *tx)
                    .await
                    .map_err(storage)?;
                }
            }
        }

        tx.commit().await.map_err(storage)?;
        Ok(())
    }

    /// One transaction. Marks the license as rejected, drops pending items and
    /// all requests, and flags active or unknown items for restoring. Revoked
    /// items keep their status without the flag, and an item already flagged
    /// stays flagged. The token stays until a new one replaces it.
    pub(super) async fn reject(&self) -> Result<(), LicenseError> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        sqlx::query!(
            "UPDATE reader_dict_license SET rejected = 1 WHERE origin = ?",
            self.origin
        )
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        sqlx::query!(
            "UPDATE reader_dict_license_item SET needs_restore = 1 WHERE origin = ? AND status IN ('active', 'unknown')",
            self.origin
        )
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        sqlx::query!(
            "DELETE FROM reader_dict_license_item WHERE origin = ? AND status = 'pending'",
            self.origin
        )
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        sqlx::query!(
            "DELETE FROM reader_dict_request WHERE origin = ?",
            self.origin
        )
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(())
    }

    /// Deletes one flagged item and reports whether it existed.
    pub(super) async fn remove_flagged(&self, dictionary: &str) -> Result<bool, LicenseError> {
        let result = sqlx::query!(
            "DELETE FROM reader_dict_license_item WHERE origin = ? AND dictionary = ? AND needs_restore = 1",
            self.origin,
            dictionary
        )
        .execute(&self.pool)
        .await
        .map_err(storage)?;
        Ok(result.rows_affected() > 0)
    }

    fn encrypt_token(&self, token: &SecretString) -> Result<Vec<u8>, LicenseError> {
        self.encryption
            .encrypt(Purpose::ReaderDictLicense, token)
            .map_err(|error| match error {
                EncryptionError::Unavailable | EncryptionError::Decrypt => {
                    LicenseError::EncryptionUnavailable
                }
            })
    }
}

async fn items_in(
    conn: &mut SqliteConnection,
    origin: &Origin,
) -> Result<Vec<LicenseItem>, LicenseError> {
    let rows = sqlx::query!(
        "SELECT dictionary, status, purchase, needs_restore FROM reader_dict_license_item WHERE origin = ? ORDER BY dictionary",
        origin
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(storage)?;
    Ok(rows
        .into_iter()
        .map(|row| LicenseItem {
            dictionary: row.dictionary,
            status: if row.needs_restore != 0 {
                LicenseStatus::NeedsRestore
            } else {
                status_from_db(&row.status)
            },
            purchase: row.purchase,
        })
        .collect())
}

async fn requests_in(
    conn: &mut SqliteConnection,
    origin: &Origin,
) -> Result<Vec<PendingRequest>, LicenseError> {
    let rows = sqlx::query!(
        r#"SELECT kind, dictionary, code, url, deadline AS "deadline: UnixTimestamp"
               FROM reader_dict_request WHERE origin = ? ORDER BY kind, dictionary"#,
        origin
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(storage)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let kind = kind_from_db(&row.kind, row.dictionary);
            PendingRequest {
                kind,
                code: row.code,
                url: row.url,
                deadline: row.deadline,
            }
        })
        .collect())
}

async fn is_rejected_in(
    conn: &mut SqliteConnection,
    origin: &Origin,
) -> Result<bool, LicenseError> {
    let rejected = sqlx::query_scalar!(
        "SELECT rejected FROM reader_dict_license WHERE origin = ?",
        origin
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(storage)?;
    Ok(rejected.is_some_and(|value| value != 0))
}

fn storage(error: sqlx::Error) -> LicenseError {
    LicenseError::Storage(error.to_string())
}

fn status_to_db(status: LicenseStatus) -> &'static str {
    match status {
        LicenseStatus::Pending => "pending",
        LicenseStatus::Active => "active",
        LicenseStatus::Revoked => "revoked",
        LicenseStatus::Unknown => "unknown",
        LicenseStatus::NeedsRestore => "unknown",
    }
}

fn status_from_db(value: &str) -> LicenseStatus {
    match value {
        "pending" => LicenseStatus::Pending,
        "active" => LicenseStatus::Active,
        "revoked" => LicenseStatus::Revoked,
        _ => LicenseStatus::Unknown,
    }
}

fn kind_to_db(kind: &RequestKind) -> (&'static str, &str) {
    match kind {
        RequestKind::Purchase { dictionary } => ("purchase", dictionary.as_str()),
        RequestKind::Restore => ("restore", ""),
    }
}
fn kind_from_db(kind: &str, dictionary: String) -> RequestKind {
    match kind {
        "restore" => RequestKind::Restore,
        _ => RequestKind::Purchase { dictionary },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn request(kind: RequestKind) -> PendingRequest {
        let code = match &kind {
            RequestKind::Purchase { dictionary } => format!("P-{dictionary}"),
            RequestKind::Restore => "R-CODE".to_owned(),
        };
        PendingRequest {
            kind,
            code,
            url: Some("https://www.reader-dict.com/device/WDJB-MJHT".to_owned()),
            deadline: UnixTimestamp::from(1_700_000_000),
        }
    }

    fn purchase(dictionary: &str) -> RequestKind {
        RequestKind::Purchase {
            dictionary: dictionary.to_owned(),
        }
    }

    fn secret(value: &str) -> SecretString {
        SecretString::from(value.to_owned())
    }

    async fn test_db() -> Database {
        let mut db = Database::new(":memory:").await.expect("in-memory db");
        db.init_for_test(0).await.expect("init database");
        db
    }

    async fn token_rows(db: &Database) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM reader_dict_license")
            .fetch_one(db.pool())
            .await
            .expect("count license rows")
    }

    #[tokio::test]
    async fn save_and_load() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        store
            .save_created(Some(&secret("rd_saved")), &request(purchase("es-fr")))
            .await
            .expect("save created");

        let TokenState::Saved(token) = store.token().await.expect("token") else {
            panic!("expected a saved token");
        };
        assert_eq!(token.expose_secret(), "rd_saved");
        assert_eq!(
            store.requests().await.expect("requests"),
            vec![request(purchase("es-fr"))]
        );
        assert!(!store.is_rejected().await.expect("rejected"));
    }

    #[tokio::test]
    async fn stored_blob_does_not_contain_the_token() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        store
            .save_created(
                Some(&secret("rd_plain_secret")),
                &request(RequestKind::Restore),
            )
            .await
            .expect("save created");
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT token FROM reader_dict_license WHERE origin = ?")
                .bind("https://example.test")
                .fetch_one(db.pool())
                .await
                .expect("stored blob");
        assert!(
            !stored
                .windows(b"rd_plain_secret".len())
                .any(|window| window == b"rd_plain_secret")
        );
    }

    #[tokio::test]
    async fn unavailable_key_is_reported() {
        let db = test_db().await;
        let origin = "https://example.test";
        let unavailable = LicenseStore::new(&db, &Encryption::unavailable(), origin);
        assert!(!unavailable.can_encrypt());
        assert!(matches!(
            unavailable.token().await.expect("token"),
            TokenState::Missing
        ));

        let store = LicenseStore::new(&db, &Encryption::development(), origin);
        assert!(store.can_encrypt());
        store
            .save_created(Some(&secret("rd_saved")), &request(RequestKind::Restore))
            .await
            .expect("save created");
        assert!(matches!(
            unavailable.token().await.expect("token"),
            TokenState::Unavailable
        ));
        assert_eq!(token_rows(&db).await, 1);
    }

    #[tokio::test]
    async fn token_under_another_key_is_unreadable_and_kept() {
        let db = test_db().await;
        let origin = "https://example.test";
        let store = LicenseStore::new(&db, &Encryption::development(), origin);
        store
            .save_created(Some(&secret("rd_saved")), &request(RequestKind::Restore))
            .await
            .expect("save created");

        let other = LicenseStore::new(&db, &Encryption::from_key_bytes([7; 32]), origin);
        assert!(matches!(
            other.token().await.expect("token"),
            TokenState::Unreadable
        ));
        assert_eq!(token_rows(&db).await, 1);

        let TokenState::Saved(token) = store.token().await.expect("token") else {
            panic!("expected the original store to read its token");
        };
        assert_eq!(token.expose_secret(), "rd_saved");
    }

    #[tokio::test]
    async fn new_token_keeps_flagged_items_and_drops_unflagged_items_and_requests() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        store
            .save_created(Some(&secret("rd_first")), &request(purchase("es-fr")))
            .await
            .expect("first create");
        store
            .save_check(
                &[
                    LicenseItem {
                        dictionary: "es-fr".to_owned(),
                        status: LicenseStatus::Active,
                        purchase: Some("01KDCX".to_owned()),
                    },
                    LicenseItem {
                        dictionary: "de-fr".to_owned(),
                        status: LicenseStatus::Revoked,
                        purchase: Some("01KDCY".to_owned()),
                    },
                ],
                &[],
            )
            .await
            .expect("save check");
        store.reject().await.expect("reject");

        store
            .save_created(Some(&secret("rd_second")), &request(purchase("fr-fr")))
            .await
            .expect("second create");

        let TokenState::Saved(token) = store.token().await.expect("token") else {
            panic!("expected a saved token");
        };
        assert_eq!(token.expose_secret(), "rd_second");
        assert_eq!(
            store.items().await.expect("items"),
            vec![LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::NeedsRestore,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
        assert_eq!(
            store.requests().await.expect("requests"),
            vec![request(purchase("fr-fr"))]
        );
        assert!(!store.is_rejected().await.expect("rejected"));
    }

    #[tokio::test]
    async fn second_request_without_token_keeps_license() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        assert!(matches!(
            store
                .save_created(None, &request(purchase("es-fr")))
                .await
                .expect_err("no license yet"),
            LicenseError::Storage(_)
        ));

        store
            .save_created(Some(&secret("rd_saved")), &request(purchase("es-fr")))
            .await
            .expect("first create");
        store
            .save_created(None, &request(RequestKind::Restore))
            .await
            .expect("second create");

        let TokenState::Saved(token) = store.token().await.expect("token") else {
            panic!("expected a saved token");
        };
        assert_eq!(token.expose_secret(), "rd_saved");
        assert_eq!(
            store.requests().await.expect("requests"),
            vec![request(purchase("es-fr")), request(RequestKind::Restore)]
        );
    }

    #[tokio::test]
    async fn save_check_replaces_items_and_removes_only_ended_requests() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        store
            .save_created(Some(&secret("rd_saved")), &request(purchase("es-fr")))
            .await
            .expect("create purchase");
        store
            .save_created(None, &request(purchase("de-fr")))
            .await
            .expect("create second purchase");
        store
            .save_created(None, &request(RequestKind::Restore))
            .await
            .expect("create restore");

        let first_items = [
            LicenseItem {
                dictionary: "de-fr".to_owned(),
                status: LicenseStatus::Pending,
                purchase: None,
            },
            LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::Active,
                purchase: Some("01KDCX".to_owned()),
            },
        ];
        store
            .save_check(&first_items, &[purchase("es-fr")])
            .await
            .expect("first check");
        assert_eq!(store.items().await.expect("items"), first_items.to_vec());
        assert_eq!(
            store.requests().await.expect("requests"),
            vec![request(purchase("de-fr")), request(RequestKind::Restore)]
        );

        let second_items = [LicenseItem {
            dictionary: "es-fr".to_owned(),
            status: LicenseStatus::Unknown,
            purchase: None,
        }];
        store
            .save_check(&second_items, &[RequestKind::Restore])
            .await
            .expect("second check");
        assert_eq!(store.items().await.expect("items"), second_items.to_vec());
        assert_eq!(
            store.requests().await.expect("requests"),
            vec![request(purchase("de-fr"))]
        );
    }

    #[tokio::test]
    async fn reject_flags_active_and_unknown_drops_pending_keeps_revoked_and_token() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        store
            .save_created(Some(&secret("rd_saved")), &request(purchase("es-fr")))
            .await
            .expect("create");
        store
            .save_created(None, &request(purchase("de-fr")))
            .await
            .expect("create second");
        store
            .save_check(
                &[
                    LicenseItem {
                        dictionary: "de-fr".to_owned(),
                        status: LicenseStatus::Pending,
                        purchase: None,
                    },
                    LicenseItem {
                        dictionary: "es-fr".to_owned(),
                        status: LicenseStatus::Active,
                        purchase: Some("01KDCX".to_owned()),
                    },
                    LicenseItem {
                        dictionary: "fr-fr".to_owned(),
                        status: LicenseStatus::Unknown,
                        purchase: Some("01KDCY".to_owned()),
                    },
                    LicenseItem {
                        dictionary: "it-fr".to_owned(),
                        status: LicenseStatus::Revoked,
                        purchase: Some("01KDCZ".to_owned()),
                    },
                ],
                &[],
            )
            .await
            .expect("save check");

        store.reject().await.expect("reject");

        assert!(store.is_rejected().await.expect("rejected"));
        assert_eq!(
            store.items().await.expect("items"),
            vec![
                LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::NeedsRestore,
                    purchase: Some("01KDCX".to_owned()),
                },
                LicenseItem {
                    dictionary: "fr-fr".to_owned(),
                    status: LicenseStatus::NeedsRestore,
                    purchase: Some("01KDCY".to_owned()),
                },
                LicenseItem {
                    dictionary: "it-fr".to_owned(),
                    status: LicenseStatus::Revoked,
                    purchase: Some("01KDCZ".to_owned()),
                },
            ]
        );
        assert!(store.requests().await.expect("requests").is_empty());
        let TokenState::Saved(token) = store.token().await.expect("token") else {
            panic!("expected the token to stay");
        };
        assert_eq!(token.expose_secret(), "rd_saved");
    }

    #[tokio::test]
    async fn origins_do_not_see_each_other() {
        let db = test_db().await;
        let encryption = Encryption::development();
        let first = LicenseStore::new(&db, &encryption, "https://first.test");
        let second = LicenseStore::new(&db, &encryption, "https://second.test");

        first
            .save_created(Some(&secret("rd_first")), &request(purchase("es-fr")))
            .await
            .expect("first create");
        first
            .save_check(
                &[LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                }],
                &[],
            )
            .await
            .expect("first check");
        first.reject().await.expect("reject first");

        second
            .save_created(Some(&secret("rd_second")), &request(purchase("de-fr")))
            .await
            .expect("second create");

        let TokenState::Saved(token) = second.token().await.expect("token") else {
            panic!("expected the second token");
        };
        assert_eq!(token.expose_secret(), "rd_second");
        assert!(second.items().await.expect("items").is_empty());
        assert_eq!(
            second.requests().await.expect("requests"),
            vec![request(purchase("de-fr"))]
        );
        assert!(!second.is_rejected().await.expect("rejected"));
        assert_eq!(
            first.items().await.expect("items"),
            vec![LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::NeedsRestore,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
        assert!(first.requests().await.expect("requests").is_empty());
    }

    #[tokio::test]
    async fn rejects_unknown_kind_and_duplicate_code() {
        let db = test_db().await;
        let store = LicenseStore::new(&db, &Encryption::development(), "https://example.test");
        store
            .save_created(Some(&secret("rd_saved")), &request(purchase("es-fr")))
            .await
            .expect("create");
        let unknown = sqlx::query(
            "INSERT INTO reader_dict_request (origin, kind, dictionary, code, url, deadline) VALUES (?, 'gift', 'es-fr', 'X', NULL, 1)",
        )
        .bind("https://example.test")
        .execute(db.pool())
        .await;
        assert!(unknown.is_err());
        let duplicate = PendingRequest {
            kind: purchase("de-fr"),
            code: "P-es-fr".to_owned(),
            url: None,
            deadline: UnixTimestamp::from(1_700_000_000),
        };
        assert!(store.save_created(None, &duplicate).await.is_err());
    }
}
