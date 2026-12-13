//! Settings versioning and migration support.
//!
//! This module provides infrastructure for maintaining backward and forward
//! compatibility across application versions. Settings are stored in a
//! versioned directory structure with a manifest file tracking all versions.
//!
//! # Directory Structure
//!
//! ```text
//! Settings/
//! ├── .cadmus-index.toml        # Manifest file with version metadata
//! ├── Settings-v0.1.2.toml      # Version-specific settings files
//! ├── Settings-v0.1.3-5-gabc123.toml
//! └── Settings-v0.2.0.toml
//! ```
//!
//! # Migration Strategy
//!
//! When the application loads:
//! 1. Check for legacy `Settings.toml` in the root directory
//! 2. If it exists, migrate it to the versioned system and delete the old file
//! 3. Read the manifest to find the most recent version
//! 4. Load that version's settings file
//! 5. If the current version differs, copy to new version file
//!
//! When the application saves:
//! 1. Write to the current version file
//! 2. Update manifest metadata
//! 3. Remove old files exceeding retention limit
use crate::settings::Settings;
use crate::settings::UNSUPPORTED_SETTINGS_TABLES;
use crate::version::GitVersion;
use anyhow::{Context, Error};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const SETTINGS_DIR: &str = "Settings";
const MANIFEST_FILE: &str = ".cadmus-index.toml";
const LEGACY_SETTINGS_FILE: &str = "Settings.toml";

/// Metadata for a settings file version in the manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsEntry {
    /// The version (e.g., v0.1.2 or v0.1.3-5-gabc123).
    pub version: GitVersion,
    /// UUID v7 whose timestamp is the build timestamp (commit time, or the real
    /// build time in release), so string order follows build order. The payload
    /// derives from the commit id and enabled features.
    pub uuid: String,
    /// Path to the settings file (relative to Settings directory).
    pub file: String,
    /// When this settings file was last saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<String>,
}

/// Manifest file that tracks all settings versions.
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct SettingsManifest {
    /// All known settings versions, in order.
    #[serde(default)]
    pub entries: Vec<SettingsEntry>,
}

/// Manages versioned settings files and migrations.
#[derive(Clone)]
pub struct SettingsManager {
    settings_dir: PathBuf,
    manifest_path: PathBuf,
    current_version: GitVersion,
    build_uuid: String,
    root_dir: PathBuf,
}

impl SettingsManager {
    /// Creates a new settings manager rooted at `root_dir`.
    ///
    /// # Arguments
    ///
    /// * `root_dir` - The directory that contains the `Settings/` subdirectory
    ///   and the legacy `Settings.toml` file. Pass
    ///   [`DevicePaths::data_dir()`](crate::device::DevicePaths::data_dir) so that
    ///   versioned settings are stored on the SD card when one is present.
    /// * `current_version` - The current application version (from
    ///   `get_current_version()`)
    ///
    /// The build UUID is automatically obtained from the compile-time `BUILD_UUID`
    /// environment variable set by the core crate's build script.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use cadmus_core::settings::versioned::SettingsManager;
    /// use cadmus_core::version::get_current_version;
    ///
    /// let data_dir = std::path::PathBuf::from("/mnt/onboard");
    /// let manager = SettingsManager::new(data_dir, get_current_version());
    /// ```
    pub fn new(root_dir: PathBuf, current_version: GitVersion) -> Self {
        let settings_dir = root_dir.join(SETTINGS_DIR);
        let manifest_path = settings_dir.join(MANIFEST_FILE);

        SettingsManager {
            settings_dir,
            manifest_path,
            current_version,
            build_uuid: env!("BUILD_UUID").to_string(),
            root_dir,
        }
    }

    /// Loads settings from the versioned storage, migrating if necessary.
    ///
    /// This function is designed to be maximally resilient:
    /// 1. Creates Settings directory if it doesn't exist
    /// 2. Attempts to migrate legacy Settings.toml if it exists (non-fatal if it fails)
    /// 3. Reads the manifest to find the appropriate settings file
    /// 4. Loads and deserializes the settings
    ///
    /// The manifest is searched for an entry matching the current version.
    /// If no exact match exists, the entry with the most recent UUID is tried first.
    /// If a settings file cannot be read or parsed, older manifest entries are tried
    /// (newest UUID first). If the manifest is empty or every file fails, defaults
    /// are returned.
    ///
    /// # Returns
    ///
    /// Returns `Settings` in all cases:
    /// - Loaded from versioned file if available
    /// - Loaded from most recent version if exact match not found
    /// - Default settings if no versions exist or all file reads fail
    ///
    /// Never fails - returns defaults as ultimate fallback.
    ///
    /// # Diagnostic Output
    ///
    /// This function uses `println!` and `eprintln!` for diagnostic messages
    /// instead of `tracing::*` macros because logging/tracing is not yet
    /// configured at this point in the app startup sequence. Tracing is
    /// configured *after* settings are loaded, so using tracing macros here
    /// would result in messages being silently dropped or not properly routed.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), ret(level = tracing::Level::TRACE)))]
    pub async fn load(&self) -> Settings {
        if let Err(e) = tokio::fs::create_dir_all(&self.settings_dir).await {
            eprintln!("failed to create settings directory: {}; using defaults", e);
            return Settings::default();
        }

        self.migrate_legacy_settings().await;

        let manifest = match self.read_manifest().await {
            Ok(m) => m,
            Err(e) => {
                eprintln!("failed to read manifest: {}; using defaults", e);
                return Settings::default();
            }
        };

        let candidates = Self::settings_load_candidates(&manifest, self.current_version.clone());
        if candidates.is_empty() {
            println!(
                "No existing settings found for version {}, using defaults",
                self.current_version
            );
            return Settings::default();
        }

        for entry in candidates {
            println!(
                "Loading settings from version {} (file: {})",
                entry.version, entry.file
            );
            let file_path = self.settings_dir.join(&entry.file);
            match crate::helpers::read_toml::<Settings, _>(&file_path).await {
                Ok(mut settings) => {
                    if settings.sanitize() {
                        eprintln!("some settings value were invalid, they have been cleaned up");
                    }
                    report_unsupported_tables(&file_path).await;
                    return settings;
                }
                Err(e) => {
                    eprintln!(
                        "failed to load settings file {}: {}; trying next manifest entry",
                        file_path.display(),
                        e
                    );
                }
            }
        }

        eprintln!("all manifest settings files failed to load; using defaults");
        Settings::default()
    }

    /// Manifest entries to try when loading settings: exact current version first,
    /// then remaining entries newest UUID first.
    fn settings_load_candidates(
        manifest: &SettingsManifest,
        current_version: GitVersion,
    ) -> Vec<SettingsEntry> {
        let mut entries = manifest.entries.clone();
        if entries.is_empty() {
            return Vec::new();
        }

        let exact = entries
            .iter()
            .position(|e| e.version == current_version)
            .map(|idx| entries.remove(idx));

        entries.sort_by(|a, b| b.uuid.cmp(&a.uuid));

        let mut order = Vec::new();
        if let Some(entry) = exact {
            order.push(entry);
        }
        order.extend(entries);
        order
    }

    /// Saves settings to a versioned file and updates the manifest.
    ///
    /// This function:
    /// 1. Creates a new `Settings-<version>.toml` file
    /// 2. Updates the manifest with new entry
    /// 3. Removes old files exceeding retention limit
    ///
    /// # Arguments
    ///
    /// * `settings` - The settings to save
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - Settings file cannot be written
    /// - Manifest cannot be updated
    /// - Old files cannot be removed
    #[cfg_attr(
        feature = "tracing", tracing::instrument(
            skip(self, settings),
            fields(
                version = %self.current_version,
                settings_dir = %self.settings_dir.display(),
                build_uuid = %self.build_uuid
            ),
            ret(level = tracing::Level::TRACE)
        )
    )]
    pub async fn save(&self, settings: &Settings) -> Result<(), Error> {
        tracing::debug!(settings_dir = %self.settings_dir.display(), "creating settings directory");
        tokio::fs::create_dir_all(&self.settings_dir)
            .await
            .context("failed to create settings directory")?;

        let filename = format!("Settings-{}.toml", self.current_version);
        let file_path = self.settings_dir.join(&filename);

        tracing::debug!(file_path = %file_path.display(), "saving settings to file");
        crate::helpers::save_toml(settings, &file_path)
            .await
            .context("failed to save settings file")?;

        let file_size = tokio::fs::metadata(&file_path).await.ok().map(|m| m.len());

        tracing::info!(
            version = %self.current_version,
            file = %filename,
            file_path = %file_path.display(),
            file_size = ?file_size,
            "Saved versioned settings"
        );

        self.update_manifest_and_cleanup(&filename, settings)
            .await?;

        Ok(())
    }

    /// Migrates legacy Settings.toml from the root directory to the new versioned format.
    ///
    /// This method is automatically called during `load()` to handle upgrades from the
    /// old settings system. If a legacy `Settings.toml` file exists in the application's
    /// root directory, it is:
    ///
    /// 1. Loaded with all existing settings preserved
    /// 2. Saved to the new versioned location: `Settings/Settings-v<version>.toml`
    /// 3. Registered in the manifest as a historical entry
    /// 4. Deleted to prevent accidental duplication
    ///
    /// # Behavior
    ///
    /// This method is fully non-fatal:
    /// - If the legacy file doesn't exist, returns silently (success)
    /// - If the legacy file can't be read, logs a warning and returns (failure is acceptable)
    /// - If any write operation fails (save, manifest update, deletion), logs a warning
    ///   but continues - the important part is reading the legacy settings, not cleanup
    ///
    /// Never propagates errors because migration is opportunistic, not required for
    /// the app to function.
    ///
    /// # Diagnostic Output
    ///
    /// This function uses `println!` and `eprintln!` for diagnostic messages
    /// instead of `tracing::*` macros because logging/tracing is not yet
    /// configured during the settings loading phase (called from `load()`).
    /// Tracing is initialized *after* settings are fully loaded, so any
    /// tracing calls here would be silently discarded.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), ret(level = tracing::Level::TRACE)))]
    async fn migrate_legacy_settings(&self) {
        let legacy_path = self.root_dir.join(LEGACY_SETTINGS_FILE);

        if !tokio::fs::try_exists(&legacy_path).await.unwrap_or(false) {
            return;
        }

        println!(
            "Migrating legacy settings from {} to versioned format",
            legacy_path.display()
        );

        let settings = match crate::helpers::read_toml::<Settings, _>(&legacy_path).await {
            Ok(s) => {
                report_unsupported_tables(&legacy_path).await;
                s
            }
            Err(e) => {
                eprintln!(
                    "failed to load legacy settings file {}: {}; skipping migration",
                    legacy_path.display(),
                    e
                );
                return;
            }
        };

        let filename = format!("Settings-{}.toml", self.current_version);
        let file_path = self.settings_dir.join(&filename);

        if let Err(e) = crate::helpers::save_toml(&settings, &file_path).await {
            eprintln!(
                "Failed to save migrated settings file {}: {}; continuing with legacy",
                file_path.display(),
                e
            );
            return;
        }

        let mut manifest = self.read_manifest().await.unwrap_or_default();

        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

        manifest
            .entries
            .retain(|e| e.version != self.current_version);

        let new_entry = SettingsEntry {
            version: self.current_version.clone(),
            uuid: self.build_uuid.clone(),
            file: filename,
            saved_at: Some(now),
        };

        manifest.entries.push(new_entry);

        if let Err(e) = self.write_manifest(&manifest).await {
            eprintln!(
                "Failed to update manifest after migration: {}; continuing",
                e
            );
        }

        let removal = if legacy_delete_should_fail() {
            Err(std::io::Error::other(
                "injected legacy settings deletion failure",
            ))
        } else {
            tokio::fs::remove_file(&legacy_path).await
        };

        if let Err(e) = removal {
            eprintln!(
                "Failed to delete legacy {} after migration: {}; continuing",
                legacy_path.display(),
                e
            );
        }

        println!(
            "Successfully migrated legacy settings to version {} (file: {})",
            self.current_version,
            file_path.display()
        );
    }

    /// Reads the settings manifest from disk.
    ///
    /// The manifest file (`.cadmus-index.toml`) tracks all known settings versions
    /// and their metadata. This method loads the current manifest or returns a default
    /// empty manifest if the file doesn't exist.
    ///
    /// # Returns
    ///
    /// `Ok(SettingsManifest)` containing:
    /// - All known settings file entries in order
    /// - Version information and timestamps for each entry
    ///
    /// `Err` if the manifest file exists but cannot be read or parsed.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), ret(level = tracing::Level::TRACE)))]
    async fn read_manifest(&self) -> Result<SettingsManifest, Error> {
        if tokio::fs::try_exists(&self.manifest_path)
            .await
            .context("failed to probe settings manifest")?
        {
            crate::helpers::read_toml::<SettingsManifest, _>(&self.manifest_path)
                .await
                .context("failed to read settings manifest")
        } else {
            Ok(SettingsManifest::default())
        }
    }

    /// Writes the settings manifest to disk.
    ///
    /// Persists the manifest file (`.cadmus-index.toml`) with all settings version
    /// entries and their metadata. This is called after any changes to the manifest
    /// (migration, version updates, cleanup).
    ///
    /// # Arguments
    ///
    /// * `manifest` - The manifest to write to disk
    ///
    /// # Returns
    ///
    /// `Ok(())` if the manifest was successfully written.
    ///
    /// `Err` if the manifest file cannot be written or serialized.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, manifest), ret(level = tracing::Level::TRACE)))]
    async fn write_manifest(&self, manifest: &SettingsManifest) -> Result<(), Error> {
        crate::helpers::save_toml(manifest, &self.manifest_path)
            .await
            .context("failed to write settings manifest")
    }

    /// Updates the manifest with a new settings version entry and cleans up old files.
    ///
    /// This is called during `save()` when settings are persisted to a new versioned file.
    /// Combines manifest update and cleanup into a single I/O pass to minimize filesystem
    /// operations on embedded devices with slow storage.
    ///
    /// The process:
    /// 1. Reads the current manifest (single read)
    /// 2. Creates a new entry for the current version with timestamp
    /// 3. Removes any existing entry for the same version (deduplication)
    /// 4. Appends the new entry
    /// 5. Partitions entries to protect current version from cleanup
    /// 6. Removes old files exceeding retention limit (only from other versions)
    /// 7. Writes the updated manifest once (single write)
    ///
    /// # Data Integrity
    ///
    /// The current version's entry is **never removed**, regardless of its UUID.
    /// This prevents silent data loss during version downgrades where an older build
    /// UUID would sort to the front and be considered "oldest" for cleanup purposes.
    ///
    /// # Arguments
    ///
    /// * `filename` - The filename of the new settings file (relative to Settings directory)
    /// * `settings` - The settings containing the `settings_retention` configuration
    ///
    /// # Returns
    ///
    /// `Ok(())` if the manifest was successfully updated and written.
    ///
    /// `Err` if reading, updating, or writing the manifest fails.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, settings), fields(filename = filename), ret(level = tracing::Level::TRACE)))]
    async fn update_manifest_and_cleanup(
        &self,
        filename: &str,
        settings: &Settings,
    ) -> Result<(), Error> {
        let mut manifest = self.read_manifest().await?;
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

        manifest
            .entries
            .retain(|e| e.version != self.current_version);

        let new_entry = SettingsEntry {
            version: self.current_version.clone(),
            uuid: self.build_uuid.clone(),
            file: filename.to_string(),
            saved_at: Some(now),
        };

        manifest.entries.push(new_entry);

        let retention = settings.settings_retention;

        if retention > 0 && manifest.entries.len() > retention {
            let (current, mut others): (Vec<_>, Vec<_>) = manifest
                .entries
                .drain(..)
                .partition(|e| e.version == self.current_version);

            others.sort_by(|a, b| a.uuid.cmp(&b.uuid));

            let max_others = retention.saturating_sub(current.len());
            let entries_to_remove = others.len().saturating_sub(max_others);
            let candidates: Vec<_> = others.drain(..entries_to_remove).collect();

            for entry in candidates {
                let file_path = self.settings_dir.join(&entry.file);

                if tokio::fs::try_exists(&file_path).await.unwrap_or(false) {
                    if let Err(e) = tokio::fs::remove_file(&file_path).await {
                        tracing::warn!(
                            version = %entry.version,
                            file = %entry.file,
                            error = %e,
                            "Failed to remove old settings file, will retry on next cleanup"
                        );
                        others.push(entry);
                    } else {
                        tracing::debug!(
                            version = %entry.version,
                            file = %entry.file,
                            "Removed old settings file"
                        );
                    }
                }
            }

            manifest.entries = others;
            manifest.entries.extend(current);
        }

        self.write_manifest(&manifest).await
    }
}

/// Reports settings tables present on disk that this build cannot represent.
///
/// A build without an application's feature drops that application's settings
/// table on the next save. Saying so at load time keeps the loss visible
/// instead of silent.
async fn report_unsupported_tables(path: &Path) {
    let Ok(contents) = tokio::fs::read_to_string(path).await else {
        return;
    };

    for table in unsupported_tables(&contents) {
        eprintln!(
            "ignoring [{table}] settings in {}: this build does not support them",
            path.display()
        );
    }
}

/// Tables in `contents` that [`UNSUPPORTED_SETTINGS_TABLES`] lists.
fn unsupported_tables(contents: &str) -> Vec<&'static str> {
    let Ok(document) = toml::from_str::<toml::Table>(contents) else {
        return Vec::new();
    };

    UNSUPPORTED_SETTINGS_TABLES
        .iter()
        .copied()
        .filter(|table| document.contains_key(*table))
        .collect()
}

/// Arms the legacy settings deletion to fail.
///
/// No portable filesystem state makes removing a readable regular file fail
/// (a directory at the path cannot be read as TOML, and permissions do not stop
/// root), so the migration test that covers the tolerant deletion branch injects
/// the I/O error instead.
#[cfg(test)]
mod legacy_delete_fail_point {
    use std::cell::Cell;

    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
    }

    pub struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            ARMED.with(|armed| armed.set(false));
        }
    }

    pub fn arm() -> Guard {
        ARMED.with(|armed| armed.set(true));
        Guard
    }

    pub fn is_armed() -> bool {
        ARMED.with(Cell::get)
    }
}

/// Whether the legacy settings deletion should report an injected failure.
///
/// Always `false` outside unit tests, so production builds take only the real
/// `remove_file` path.
fn legacy_delete_should_fail() -> bool {
    #[cfg(test)]
    {
        legacy_delete_fail_point::is_armed()
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    impl SettingsManager {
        fn clone_with_version(&self, version: GitVersion) -> Self {
            SettingsManager {
                settings_dir: self.settings_dir.clone(),
                manifest_path: self.manifest_path.clone(),
                current_version: version,
                build_uuid: self.build_uuid.clone(),
                root_dir: self.root_dir.clone(),
            }
        }
    }

    fn create_test_manager(temp_dir: &TempDir) -> SettingsManager {
        let root_dir = temp_dir.path().to_path_buf();
        let settings_dir = root_dir.join(SETTINGS_DIR);
        let manifest_path = settings_dir.join(MANIFEST_FILE);

        SettingsManager {
            settings_dir,
            manifest_path,
            current_version: "v0.1.0".parse::<GitVersion>().unwrap(),
            build_uuid: "018e1234567890abcdef".to_string(),
            root_dir,
        }
    }

    fn create_test_manager_with_root(temp_dir: &TempDir) -> (SettingsManager, PathBuf) {
        let manager = create_test_manager(temp_dir);
        (manager.clone(), manager.root_dir.clone())
    }

    /// A manager sharing `base`'s directories, pinned to `version` and `uuid`.
    fn manager_for_version(base: &SettingsManager, version: &str, uuid: &str) -> SettingsManager {
        SettingsManager {
            settings_dir: base.settings_dir.clone(),
            manifest_path: base.manifest_path.clone(),
            current_version: version.parse::<GitVersion>().unwrap(),
            build_uuid: uuid.to_string(),
            root_dir: base.root_dir.clone(),
        }
    }

    /// Saves `settings` as `version`, built by `uuid`.
    async fn save_version(base: &SettingsManager, version: &str, uuid: &str, settings: &Settings) {
        manager_for_version(base, version, uuid)
            .save(settings)
            .await
            .expect("failed to save settings version");
    }

    /// Replaces the `version` settings file with a directory so removing it fails.
    fn obstruct_settings_file(manager: &SettingsManager, version: &str) {
        let path = manager
            .settings_dir
            .join(format!("Settings-{version}.toml"));
        std::fs::remove_file(&path).expect("remove settings file before obstructing it");
        std::fs::create_dir(&path).expect("create a directory at the settings file path");
    }

    #[tokio::test]
    async fn test_creates_settings_directory() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let settings = manager.load().await;
        assert!(manager.settings_dir.exists());
        assert_eq!(settings.selected_library, 0);
    }

    #[tokio::test]
    async fn test_manifest_is_created_on_save() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let settings = Settings::default();
        manager.save(&settings).await.unwrap();

        assert!(manager.manifest_path.exists());

        let manifest = manager.read_manifest().await.unwrap();
        assert_eq!(manifest.entries.len(), 1);
        assert_eq!(manifest.entries[0].version.to_string(), "v0.1.0");
    }

    #[tokio::test]
    async fn test_settings_file_is_created() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let settings = Settings::default();
        manager.save(&settings).await.unwrap();

        let expected_file = manager.settings_dir.join("Settings-v0.1.0.toml");
        assert!(expected_file.exists());
    }

    #[tokio::test]
    async fn test_load_existing_file_same_version() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let saved = Settings {
            selected_library: 4,
            inverted: true,
            ..Settings::default()
        };
        manager.save(&saved).await.unwrap();

        let loaded = manager.load().await;
        assert_eq!(
            loaded.selected_library, 4,
            "a same-version load must return the saved value"
        );
        assert!(
            loaded.inverted,
            "a same-version load must return the saved value"
        );
    }

    #[tokio::test]
    async fn test_legacy_migration_preserves_manifest_history() {
        let temp_dir = TempDir::new().unwrap();
        let (mut manager, root) = create_test_manager_with_root(&temp_dir);

        let legacy_settings = Settings {
            selected_library: 1,
            ..Settings::default()
        };
        let legacy_path = root.join(LEGACY_SETTINGS_FILE);
        crate::helpers::save_toml(&legacy_settings, &legacy_path)
            .await
            .unwrap();

        let settings = manager.load().await;

        manager.current_version = "v0.1.1".parse::<GitVersion>().unwrap();
        manager.save(&settings).await.unwrap();

        let loaded = manager.load().await;
        assert_eq!(
            loaded.selected_library, 1,
            "Second load should still work correctly"
        );
    }

    #[tokio::test]
    async fn test_same_version_multiple_saves_updates_entry() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let mut settings = Settings {
            selected_library: 1,
            ..Settings::default()
        };

        manager.save(&settings).await.unwrap();

        let file_path = manager
            .settings_dir
            .join(format!("Settings-{}.toml", manager.current_version));

        assert!(
            file_path.exists(),
            "Settings file should exist after first save"
        );

        let manifest = manager.read_manifest().await.unwrap();
        assert_eq!(
            manifest.entries.len(),
            1,
            "Manifest should have 1 entry after first save"
        );
        assert_eq!(manifest.entries[0].version.to_string(), "v0.1.0");

        settings.selected_library = 2;
        manager.save(&settings).await.unwrap();

        assert!(
            file_path.exists(),
            "Settings file should still exist after second save with same version"
        );

        let manifest = manager.read_manifest().await.unwrap();
        assert_eq!(
            manifest.entries.len(),
            1,
            "Manifest should still have 1 entry (same version replaces previous)"
        );
        assert_eq!(manifest.entries[0].version.to_string(), "v0.1.0");

        let loaded = manager.load().await;
        assert_eq!(
            loaded.selected_library, 2,
            "Settings should reflect the second save"
        );
    }

    #[tokio::test]
    async fn test_load_falls_back_to_most_recent_by_uuid() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let settings_v1 = Settings {
            selected_library: 1,
            ..Settings::default()
        };
        save_version(&manager, "v0.1.0", "018e0000000000000000", &settings_v1).await;

        let settings_v2 = Settings {
            selected_library: 2,
            ..Settings::default()
        };
        save_version(&manager, "v0.2.0", "018effffffffffffffff", &settings_v2).await;

        let manager_v3 = manager_for_version(&manager, "v0.3.0", "018eaaaaaaaaaaaaaaaa");
        let loaded = manager_v3.load().await;

        assert_eq!(
            loaded.selected_library, 2,
            "v0.3.0 should load settings from v0.2.0 (most recent by UUID)"
        );
    }

    #[tokio::test]
    async fn test_load_falls_back_to_older_entry_when_current_file_is_corrupt() {
        let temp_dir = TempDir::new().unwrap();
        let manager_v1 = create_test_manager(&temp_dir);

        let settings_v1 = Settings {
            selected_library: 1,
            ..Settings::default()
        };
        manager_v1.save(&settings_v1).await.unwrap();

        let manager_v2 = manager_v1.clone_with_version("v0.2.0".parse::<GitVersion>().unwrap());
        let settings_v2 = Settings {
            selected_library: 2,
            ..Settings::default()
        };
        manager_v2.save(&settings_v2).await.unwrap();

        let corrupt_path = manager_v2
            .settings_dir
            .join(format!("Settings-{}.toml", manager_v2.current_version));
        std::fs::write(&corrupt_path, "not valid toml {{{").unwrap();

        let loaded = manager_v2.load().await;
        assert_eq!(
            loaded.selected_library, 1,
            "corrupt current-version file should fall back to the older manifest entry"
        );
    }

    #[tokio::test]
    async fn test_load_uses_exact_version_match_when_available() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let settings_v1 = Settings {
            selected_library: 1,
            ..Settings::default()
        };
        save_version(&manager, "v0.1.0", "018e0000000000000000", &settings_v1).await;

        let settings_v2 = Settings {
            selected_library: 2,
            ..Settings::default()
        };
        save_version(&manager, "v0.2.0", "018effffffffffffffff", &settings_v2).await;

        let loaded = manager.load().await;

        assert_eq!(
            loaded.selected_library, 1,
            "v0.1.0 should load its own settings (exact match), not v0.2.0"
        );
    }

    #[tokio::test]
    async fn test_migration_succeeds_even_if_legacy_deletion_fails() {
        let temp_dir = TempDir::new().unwrap();
        let (manager, root) = create_test_manager_with_root(&temp_dir);

        let legacy_settings = Settings {
            selected_library: 5,
            ..Settings::default()
        };
        let legacy_path = root.join(LEGACY_SETTINGS_FILE);
        crate::helpers::save_toml(&legacy_settings, &legacy_path)
            .await
            .unwrap();

        assert!(legacy_path.exists(), "Legacy settings file should exist");

        let _failing_delete = legacy_delete_fail_point::arm();
        let loaded = manager.load().await;

        assert_eq!(
            loaded.selected_library, 5,
            "migration must still load and save the legacy settings when the deletion fails"
        );

        let versioned_file = manager.settings_dir.join("Settings-v0.1.0.toml");
        assert!(
            versioned_file.exists(),
            "the versioned settings file must be written before the deletion is attempted"
        );

        let manifest = manager.read_manifest().await.unwrap();
        assert_eq!(
            manifest.entries.len(),
            1,
            "the manifest must record the migrated entry"
        );
        assert_eq!(manifest.entries[0].version.to_string(), "v0.1.0");
        assert!(
            legacy_path.exists(),
            "a failed deletion must leave the legacy file so a later load retries it"
        );
    }

    #[tokio::test]
    async fn test_load_returns_defaults_on_all_failures() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let loaded = manager.load().await;

        assert_eq!(loaded.selected_library, 0, "Should return defaults");
        assert_eq!(
            loaded.keyboard_layout, "English",
            "Should return default keyboard layout"
        );
    }

    #[tokio::test]
    async fn test_migration_deduplicated_on_retry() {
        let temp_dir = TempDir::new().unwrap();
        let (manager, root) = create_test_manager_with_root(&temp_dir);

        let legacy_settings = Settings {
            selected_library: 3,
            ..Settings::default()
        };
        let legacy_path = root.join(LEGACY_SETTINGS_FILE);
        crate::helpers::save_toml(&legacy_settings, &legacy_path)
            .await
            .unwrap();

        let loaded1 = manager.load().await;
        assert_eq!(
            loaded1.selected_library, 3,
            "First load should get legacy settings"
        );

        let manifest = manager.read_manifest().await.unwrap();
        let first_entry_count = manifest.entries.len();

        let loaded2 = manager.load().await;
        assert_eq!(
            loaded2.selected_library, 3,
            "Second load should still get correct settings"
        );

        let manifest = manager.read_manifest().await.unwrap();
        assert_eq!(
            manifest.entries.len(),
            first_entry_count,
            "Manifest should not have duplicates on retry"
        );
    }

    #[tokio::test]
    async fn test_save_and_load_roundtrip() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);

        let settings = Settings {
            selected_library: 5,
            inverted: true,
            ..Settings::default()
        };

        manager.save(&settings).await.unwrap();

        let loaded = manager.load().await;
        assert_eq!(
            loaded.selected_library, 5,
            "Should save and load selected_library"
        );
        assert!(loaded.inverted, "Should save and load inverted");
    }

    #[tokio::test]
    async fn test_load_sanitizes_unsupported_calendar_intermissions() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);
        let mut settings = Settings::default();

        settings.intermissions[crate::settings::IntermKind::PowerOff] =
            crate::settings::IntermissionDisplay::Calendar;
        settings.intermissions[crate::settings::IntermKind::Share] =
            crate::settings::IntermissionDisplay::Calendar;

        manager.save(&settings).await.unwrap();

        let loaded = manager.load().await;

        assert_eq!(
            loaded.intermissions[crate::settings::IntermKind::PowerOff],
            crate::settings::IntermissionDisplay::Logo
        );
        assert_eq!(
            loaded.intermissions[crate::settings::IntermKind::Share],
            crate::settings::IntermissionDisplay::Logo
        );
    }

    #[tokio::test]
    async fn test_retention_cleanup_removes_oldest_by_uuid() {
        let temp_dir = TempDir::new().unwrap();
        let (manager, root) = create_test_manager_with_root(&temp_dir);

        let settings = Settings {
            settings_retention: 2,
            ..Settings::default()
        };

        let managers = [
            ("v0.1.0", "018e0000000000000000"),
            ("v0.1.1", "018e5555555555555555"),
            ("v0.1.2", "018effffffffffffffff"),
        ];

        for (version, uuid) in managers {
            let mgr = SettingsManager {
                settings_dir: manager.settings_dir.clone(),
                manifest_path: manager.manifest_path.clone(),
                current_version: version.parse::<GitVersion>().unwrap(),
                build_uuid: uuid.to_string(),
                root_dir: root.clone(),
            };

            mgr.save(&settings).await.unwrap();
        }

        let manifest_path = manager.manifest_path.clone();
        let manifest_content = std::fs::read_to_string(&manifest_path).unwrap();

        assert!(
            manifest_content.contains("v0.1.1"),
            "Oldest entry (v0.1.0) should be removed, v0.1.1 should remain"
        );
        assert!(
            manifest_content.contains("v0.1.2"),
            "Newest entry (v0.1.2) should be kept"
        );
        assert!(
            !manifest_content.contains("018e0000000000000000"),
            "Settings file for oldest UUID should be deleted"
        );
    }

    #[tokio::test]
    async fn test_retention_cleanup_protects_current_version_during_downgrade() {
        let temp_dir = TempDir::new().unwrap();
        let (manager, root) = create_test_manager_with_root(&temp_dir);

        let settings = Settings {
            settings_retention: 2,
            ..Settings::default()
        };

        let managers = [
            ("v0.2.0", "018f0000000000000000"),
            ("v0.3.0", "018f1111111111111111"),
        ];

        for (version, uuid) in managers {
            let mgr = SettingsManager {
                settings_dir: manager.settings_dir.clone(),
                manifest_path: manager.manifest_path.clone(),
                current_version: version.parse::<GitVersion>().unwrap(),
                build_uuid: uuid.to_string(),
                root_dir: root.clone(),
            };

            mgr.save(&settings).await.unwrap();
        }

        let downgrade_mgr = SettingsManager {
            settings_dir: manager.settings_dir.clone(),
            manifest_path: manager.manifest_path.clone(),
            current_version: "v0.1.0".parse::<GitVersion>().unwrap(),
            build_uuid: "018e0000000000000000".to_string(),
            root_dir: root.clone(),
        };

        downgrade_mgr.save(&settings).await.unwrap();

        let manifest = downgrade_mgr.read_manifest().await.unwrap();

        assert_eq!(
            manifest.entries.len(),
            2,
            "Manifest should have 2 entries (retention=2, oldest v0.2.0 should be removed)"
        );

        let current_entry = manifest
            .entries
            .iter()
            .find(|e| e.version.to_string() == "v0.1.0")
            .expect("Current version v0.1.0 must be in manifest");

        assert_eq!(current_entry.uuid, "018e0000000000000000");

        let remaining_versions: Vec<String> = manifest
            .entries
            .iter()
            .map(|e| e.version.to_string())
            .collect();

        assert!(
            remaining_versions.contains(&"v0.1.0".to_string()),
            "Current version v0.1.0 must be protected from deletion"
        );
        assert!(
            remaining_versions.contains(&"v0.3.0".to_string()),
            "Newer version v0.3.0 should be kept (less old than v0.2.0)"
        );
        assert!(
            !remaining_versions.contains(&"v0.2.0".to_string()),
            "Oldest non-current version v0.2.0 should be removed"
        );

        let v010_file = downgrade_mgr.settings_dir.join("Settings-v0.1.0.toml");
        assert!(
            v010_file.exists(),
            "Current version file Settings-v0.1.0.toml must not be deleted"
        );

        let v020_file = downgrade_mgr.settings_dir.join("Settings-v0.2.0.toml");
        assert!(
            !v020_file.exists(),
            "Oldest version file Settings-v0.2.0.toml should be deleted"
        );
    }

    #[tokio::test]
    async fn test_retention_cleanup_continues_on_file_removal_failure() {
        let temp_dir = TempDir::new().unwrap();
        let (manager, _root) = create_test_manager_with_root(&temp_dir);

        let settings = Settings {
            settings_retention: 2,
            ..Settings::default()
        };

        save_version(&manager, "v0.1.0", "018e0000000000000000", &settings).await;
        save_version(&manager, "v0.1.1", "018e5555555555555555", &settings).await;
        obstruct_settings_file(&manager, "v0.1.0");

        save_version(&manager, "v0.1.2", "018effffffffffffffff", &settings).await;

        let manifest = manager.read_manifest().await.unwrap();
        let versions: Vec<String> = manifest
            .entries
            .iter()
            .map(|e| e.version.to_string())
            .collect();

        assert_eq!(
            manifest.entries.len(),
            3,
            "a failed removal must keep its entry for the next cleanup, got {versions:?}"
        );
        assert!(
            versions.contains(&"v0.1.0".to_string()),
            "the entry whose file could not be removed must stay, got {versions:?}"
        );
        assert!(
            versions.contains(&"v0.1.1".to_string()),
            "the next-oldest entry must be kept, got {versions:?}"
        );
        assert!(
            versions.contains(&"v0.1.2".to_string()),
            "the current version must be kept, got {versions:?}"
        );
        assert!(
            manager.settings_dir.join("Settings-v0.1.0.toml").is_dir(),
            "the obstructed path must still exist after the failed removal"
        );
    }

    #[tokio::test]
    async fn test_save_succeeds_even_if_cleanup_cant_remove_files() {
        let temp_dir = TempDir::new().unwrap();
        let (manager, _root) = create_test_manager_with_root(&temp_dir);

        let settings = Settings {
            settings_retention: 1,
            ..Settings::default()
        };

        save_version(&manager, "v0.1.0", "018e0000000000000000", &settings).await;
        save_version(&manager, "v0.1.1", "018e5555555555555555", &settings).await;
        obstruct_settings_file(&manager, "v0.1.1");

        let v3_mgr = manager_for_version(&manager, "v0.1.2", "018effffffffffffffff");
        let save_result = v3_mgr.save(&settings).await;

        assert!(
            save_result.is_ok(),
            "cleanup failure must not fail the save: {save_result:?}"
        );

        let manifest_final = v3_mgr.read_manifest().await.unwrap();
        let versions: Vec<String> = manifest_final
            .entries
            .iter()
            .map(|e| e.version.to_string())
            .collect();
        assert_eq!(
            versions.len(),
            2,
            "the entry whose file could not be removed stays for the next cleanup, got {versions:?}"
        );
        assert!(
            versions.contains(&"v0.1.1".to_string()),
            "the obstructed entry must still be in the manifest, got {versions:?}"
        );
        assert_eq!(
            versions.last().map(String::as_str),
            Some("v0.1.2"),
            "the current version must be in the manifest, got {versions:?}"
        );
    }

    async fn save_raw_settings(manager: &SettingsManager, content: &str) {
        std::fs::create_dir_all(&manager.settings_dir).unwrap();
        let file = manager
            .settings_dir
            .join(format!("Settings-{}.toml", manager.current_version));
        std::fs::write(&file, content).unwrap();
        let manifest = SettingsManifest {
            entries: vec![SettingsEntry {
                version: manager.current_version.clone(),
                uuid: manager.build_uuid.clone(),
                file: file.file_name().unwrap().to_string_lossy().into_owned(),
                saved_at: None,
            }],
        };
        manager.write_manifest(&manifest).await.unwrap();
    }

    #[tokio::test]
    async fn load_drops_terminal_settings_when_the_app_is_not_built() {
        let temp_dir = TempDir::new().unwrap();
        let manager = create_test_manager(&temp_dir);
        save_raw_settings(
            &manager,
            "selected-library = 3\n\n[terminal]\nfont-size = 18.0\n",
        )
        .await;

        let settings = manager.load().await;

        assert_eq!(settings.selected_library, 3, "other values must still load");
        let saved = manager.save(&settings).await.and_then(|()| {
            std::fs::read_to_string(
                manager
                    .settings_dir
                    .join(format!("Settings-{}.toml", manager.current_version)),
            )
            .map_err(Into::into)
        });

        let saved = saved.unwrap();
        assert!(
            saved.contains("selected-library = 3"),
            "unrelated settings must survive the round trip: {saved}"
        );
        assert_eq!(
            saved.contains("[terminal]"),
            cfg!(feature = "terminal"),
            "terminal settings survive only in builds that support them: {saved}"
        );
    }

    #[test]
    fn unsupported_tables_reports_only_tables_this_build_lacks() {
        let contents = "selected-library = 3\n\n[terminal]\nfont-size = 18.0\n";

        assert_eq!(
            unsupported_tables(contents),
            if cfg!(feature = "terminal") {
                Vec::new()
            } else {
                vec!["terminal"]
            }
        );
        assert!(unsupported_tables("selected-library = 3\n").is_empty());
        assert!(unsupported_tables("not = valid = toml").is_empty());
    }
}
