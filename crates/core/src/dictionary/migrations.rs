//! One-time data migrations for the dictionary index tables.

crate::migration!(
    /// No-op. The id stays so a library database that already recorded success
    /// does not run this migration again.
    ///
    /// The word index now lives in `dictionary.sqlite` and is rebuilt from the
    /// dictionary files. `018_drop_dictionary_index.sql` drops the old tables
    /// before runtime migrations run, so there is nothing left to stamp.
    "v1_dictionary_index_stamp",
    async fn backfill_index_stamps(_ctx: &mut MigrationContext<'_>) {
        Ok(())
    }
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[tokio::test]
    async fn records_success_on_initialized_library_database() {
        let mut db = Database::new(":memory:").await.expect("in-memory db");
        db.init_for_test(0).await.expect("run migrations");

        let successful: Vec<String> =
            sqlx::query_scalar!("SELECT id FROM _cadmus_migrations WHERE status = 'success'")
                .fetch_all(db.pool())
                .await
                .expect("query migration statuses");

        assert!(
            successful
                .iter()
                .any(|id| id == backfill_index_stamps::MIGRATION_ID),
            "the migration must be registered and reach success, got {successful:?}"
        );
    }
}
