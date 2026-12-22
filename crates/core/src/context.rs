use crate::api::ApiSession;
use crate::db::Database;
use crate::device::Device;
use crate::device::DeviceHardware;
use crate::device::inhibitor::{Inhibitor, InhibitorGuard, Kind, SoftSuspendName};
use crate::device::leds::StatusLed;
use crate::device::rtc::AlarmManager;
use crate::device::soft_suspend::SoftSuspendBackend as _;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
use crate::device::suspend::{DeferredSuspend, SuspendCycle};
use crate::device::wifi::WifiSession;
use crate::dictionary::{
    Dictionary, DictionaryDb, DictionaryId, dictionary_id_from_relative_path,
    load_dictionary_from_db,
};
use crate::encryption::Encryption;
use crate::font::Fonts;
use crate::framebuffer::{Display, Framebuffer};
use crate::frontlight::Frontlight as _;
use crate::geom::Rectangle;
use crate::helpers::{Fingerprint, IsHidden};
use crate::library::Library;
use crate::mdns::MdnsSession;
use crate::settings::Settings;
use crate::view::ViewId;
use crate::view::keyboard::{Layout, bundled};
use chrono::Local;
use globset::Glob;
use rand_core::SeedableRng;
use rand_xoshiro::Xoroshiro128Plus;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, VecDeque};
#[cfg(test)]
use std::env;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::error;
use walkdir::WalkDir;

use sqlx::SqlitePool;

#[cfg(feature = "bench")]
pub const DICTIONARIES_DIRNAME: &str = "dictionaries";
#[cfg(not(feature = "bench"))]
pub(crate) const DICTIONARIES_DIRNAME: &str = "dictionaries";
const INPUT_HISTORY_SIZE: usize = 32;

/// Parses every keyboard layout compiled into the binary, keyed by name.
fn bundled_keyboard_layouts() -> BTreeMap<String, Layout> {
    bundled::Layout::all()
        .iter()
        .copied()
        .filter_map(|variant| match variant.parse() {
            Ok(layout) => Some((layout.name.clone(), layout)),
            Err(error) => {
                error!(layout = variant.name(), error = %error, "bundled keyboard layout is invalid");
                None
            }
        })
        .collect()
}
pub struct LoadedDictionary {
    pub(crate) dictionary: Dictionary,
    /// Name from the dictionary file; it can contain the version.
    pub(crate) name: String,
    /// Name shown to the user, different for every loaded dictionary.
    pub(crate) label: String,
    pub(crate) languages: Vec<String>,
}

fn dictionary_label_suffix(id: &DictionaryId) -> String {
    match id {
        DictionaryId::Source { source, .. } => source.info().name.to_owned(),
        DictionaryId::Manual { path } => path.clone(),
    }
}

pub struct Context<D: Device> {
    pub device: D,
    pub alarm_manager: Option<std::sync::Arc<tokio::sync::Mutex<AlarmManager<D::Rtc>>>>,
    pub display: Display,
    pub settings: Settings,
    pub library: Library,
    pub database: Database,
    pub encryption: Encryption,
    /// Rebuildable word index. Dictionary reloads read this file.
    dictionary_db: DictionaryDb,
    pub fonts: Fonts,
    pub dictionaries: BTreeMap<DictionaryId, LoadedDictionary>,
    pub keyboard_layouts: BTreeMap<String, Layout>,
    pub input_history: FxHashMap<ViewId, VecDeque<String>>,
    pub notification_index: u8,
    pub kb_rect: Rectangle,
    pub rng: Xoroshiro128Plus,
    pub plugged: bool,
    pub covered: bool,
    pub shared: bool,
    pub online: bool,
    /// SoftSuspend lease held from [`Self::new`] until [`Self::release_startup_lease`].
    ///
    /// Enabling autosleep while no wake lock is held lets the kernel suspend
    /// the still-initialising process, so this must be taken before the
    /// inhibitor applies settings.
    startup_lease: Option<InhibitorGuard>,
    /// Active explicit suspend cycle; `None` means interactive.
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    pub(crate) suspend: Option<crate::device::suspend::SuspendCycle>,
    /// KernelSleep lease held while the device has External power and cannot
    /// sleep safely on it; owned by the Kobo lifecycle.
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    pub(crate) external_power_lease: Option<InhibitorGuard>,
    /// Queued when [`crate::device::suspend::start_cycle`] was refused while
    /// [`crate::device::inhibitor::Kind::Full`] was active, or when Auto Suspend
    /// was refused while [`crate::device::inhibitor::Kind::Full`] or
    /// [`crate::device::inhibitor::Kind::Sleep`] was active.
    ///
    /// Flushed on [`Event::InhibitCleared`](crate::view::Event::InhibitCleared)
    /// unless [`Event::ClearDeferredSuspend`](crate::view::Event::ClearDeferredSuspend)
    /// or [`crate::device::reschedule_auto_suspend_alarm`] cleared it first.
    /// Auto origin runs on either kind's last release; Explicit waits for Full.
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    pub(crate) deferred_suspend: Option<DeferredSuspend>,
    pub wifi_session: std::sync::Arc<crate::device::wifi::WifiSession>,
    /// In-memory public API listener for this boot. A reboot leaves it off.
    pub(crate) api: crate::api::ApiSession,
    /// Process-wide mDNS responder.
    pub mdns: MdnsSession,
    /// Top-level inhibitor: SoftSuspend settings, Full and Sleep holders, wake locks, LED.
    pub inhibitor: Arc<Inhibitor>,
    /// Shared status-LED arbiter used by suspend and inhibition indications.
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    pub(crate) status_led: Arc<StatusLed>,
    /// Test-only hook run after a Classic wake-lock pause, before the sleep check.
    #[cfg(all(test, feature = "kobo"))]
    pub(crate) after_classic_pause_hook: Option<Box<dyn FnOnce() + Send>>,
    /// Test-only inject queue for deep-idle wait outcomes.
    #[cfg(all(test, feature = "kobo"))]
    pub(crate) deep_idle_poll_inject:
        std::collections::VecDeque<crate::device::suspend::PollResult>,
    /// Test-only `/proc/interrupts` snapshots consumed by DeepIdle telemetry.
    #[cfg(all(test, feature = "kobo", target_os = "linux"))]
    pub(crate) deep_idle_interrupts_inject: std::collections::VecDeque<Option<String>>,
}

impl<D: Device> Context<D> {
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn new(
        mut device: D,
        library: Library,
        database: Database,
        encryption: Encryption,
        dictionary_db: DictionaryDb,
        settings: Settings,
        fonts: Fonts,
        status_led: Arc<StatusLed>,
    ) -> Context<D> {
        device.refresh_framebuffer_from_kernel();
        let fb = device.framebuffer();
        let fb_rotation = fb.rotation();
        let dims = fb.dims();
        let rotation = device.transformed_rotation(fb_rotation);
        tracing::trace!(
            fb_rotation,
            transformed_rotation = rotation,
            dims = ?dims,
            "Context::new framebuffer state"
        );
        let rng = Xoroshiro128Plus::seed_from_u64(Local::now().timestamp_subsec_nanos() as u64);
        let alarm_manager = match device.rtc() {
            Ok(rtc) => Some(std::sync::Arc::new(tokio::sync::Mutex::new(
                AlarmManager::new(rtc),
            ))),
            Err(e) => {
                tracing::warn!(error = %e, "RTC init failed, alarm manager unavailable");
                None
            }
        };
        if let (Ok(time_manager), Some(alarms)) = (device.time_manager(), alarm_manager.as_ref())
            && let Err(error) = time_manager.reconcile_at_startup(alarms).await
        {
            tracing::warn!(error = %error, "startup clock reconciliation failed");
        }
        if let Err(error) = crate::dictionary::reconcile_installed_dictionaries(
            &database,
            &device.data_path(DICTIONARIES_DIRNAME),
        )
        .await
        {
            tracing::warn!(error = %error, "dictionary install reconciliation failed");
        } else {
            tracing::debug!("dictionary install reconciliation finished");
        }
        let wifi_mode = settings.wifi;
        let wifi_session = match device.wifi_manager() {
            Ok(wifi) => WifiSession::new(wifi, wifi_mode),
            Err(e) => {
                tracing::warn!(error = %e, "WiFi manager unavailable");
                WifiSession::unavailable(wifi_mode)
            }
        };
        #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
        let inhibitor = <D as DeviceHardware>::inhibitor(&device, Arc::clone(&status_led));
        #[cfg(not(any(feature = "kobo", all(docsrs, target_os = "linux"))))]
        let inhibitor = <D as DeviceHardware>::inhibitor(&device, status_led);
        let startup_lease = inhibitor
            .acquire(Kind::SoftSuspend, SoftSuspendName::Startup)
            .await
            .ok();
        if let Err(error) = inhibitor
            .apply_settings(
                settings.autosleep_mode,
                settings.indicate_autosleep_led,
                settings.autosleep_grace_duration(),
            )
            .await
        {
            tracing::warn!(error = %error, "failed to apply soft-suspend settings");
        }
        wifi_session
            .set_inhibitor(std::sync::Arc::clone(&inhibitor))
            .await;
        Context {
            device,
            alarm_manager,
            display: Display { dims, rotation },
            library,
            database,
            encryption,
            dictionary_db,
            settings,
            fonts,
            dictionaries: BTreeMap::new(),
            keyboard_layouts: bundled_keyboard_layouts(),
            input_history: FxHashMap::default(),
            notification_index: 0,
            kb_rect: Rectangle::default(),
            rng,
            plugged: false,
            covered: false,
            shared: false,
            online: false,
            startup_lease,
            #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
            suspend: None,
            #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
            external_power_lease: None,
            #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
            deferred_suspend: None,
            wifi_session,
            api: ApiSession::new(),
            mdns: MdnsSession::new(),
            inhibitor,
            #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
            status_led,
            #[cfg(all(test, feature = "kobo"))]
            after_classic_pause_hook: None,
            #[cfg(all(test, feature = "kobo"))]
            deep_idle_poll_inject: std::collections::VecDeque::new(),
            #[cfg(all(test, feature = "kobo", target_os = "linux"))]
            deep_idle_interrupts_inject: std::collections::VecDeque::new(),
        }
    }

    /// Returns a handle to the rebuildable dictionary word-index database.
    pub(crate) fn dictionary_pool(&self) -> SqlitePool {
        self.dictionary_db.pool().clone()
    }

    /// Releases the startup SoftSuspend lease taken by [`Self::new`].
    ///
    /// Call once the main loop is running and taking a lease for every hub
    /// event; afterwards the wake lock is never unheld again. Releasing twice
    /// is a no-op.
    pub fn release_startup_lease(&mut self) {
        self.startup_lease.take();
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn load_dictionaries(&mut self) {
        #[cfg(test)]
        let path = Path::new(
            env::var("TEST_ROOT_DIR")
                .expect("Please set TEST_ROOT_DIR for tests that need dictionaries")
                .as_str(),
        )
        .join(DICTIONARIES_DIRNAME);

        #[cfg(not(test))]
        let path = self.device.data_path(DICTIONARIES_DIRNAME);

        self.load_dictionaries_at(path).await;
    }

    async fn load_dictionaries_at(&mut self, path: PathBuf) {
        self.dictionaries.clear();
        let pool = self.dictionary_db.pool().clone();
        let meta_by_path = crate::dictionary::index_meta_by_path(&pool).await;
        let root = path.clone();

        let entries = match crate::runtime::spawn_blocking(move || {
            let glob = Glob::new("**/*.index").unwrap().compile_matcher();
            let mut entries = Vec::new();
            for entry in WalkDir::new(path)
                .min_depth(1)
                .into_iter()
                .filter_entry(|e| !e.is_hidden())
            {
                let Ok(entry) = entry else { continue };
                if !glob.is_match(entry.path()) {
                    continue;
                }
                let index_path = entry.path().to_path_buf();
                let mut content_path = index_path.clone();
                content_path.set_extension("dict.dz");
                if !content_path.exists() {
                    content_path.set_extension("");
                }
                let stamp = index_path.stamp().ok();
                entries.push((index_path, content_path, stamp));
            }
            entries
        })
        .await
        {
            Ok(entries) => entries,
            Err(e) => {
                tracing::error!(error = %e, "dictionary index walk failed");
                return;
            }
        };

        for (index_path, content_path, stamp) in entries {
            let Ok(relative) = index_path.strip_prefix(&root) else {
                continue;
            };
            let id = dictionary_id_from_relative_path(relative);
            let path_key = index_path.to_string_lossy().into_owned();
            let fp = match meta_by_path.get(&path_key) {
                Some((stored_fp, stored))
                    if stamp.is_some_and(|current| current.is_unchanged_from(stored)) =>
                {
                    *stored_fp
                }
                Some(_) | None => match index_path.fingerprint().await {
                    Ok(fp) => fp,
                    Err(e) => {
                        tracing::warn!(
                            path = %path_key,
                            error = %e,
                            "failed to fingerprint index file, skipping dictionary"
                        );
                        continue;
                    }
                },
            };

            let dict_result = load_dictionary_from_db(&content_path, &pool, fp).await;

            if let Ok(mut dict) = dict_result {
                let name = match dict.short_name().await {
                    Ok(name) => name,
                    Err(_) => index_path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                };
                let languages = match &id {
                    DictionaryId::Source { source, key } => (source.info().languages)(key)
                        .map(|(from, _)| vec![from])
                        .unwrap_or_default(),
                    DictionaryId::Manual { .. } => Vec::new(),
                };
                self.dictionaries.insert(
                    id,
                    LoadedDictionary {
                        dictionary: dict,
                        label: name.clone(),
                        name,
                        languages,
                    },
                );
            }
        }

        self.disambiguate_dictionary_labels();
    }

    fn disambiguate_dictionary_labels(&mut self) {
        let mut counts: FxHashMap<String, usize> = FxHashMap::default();
        for entry in self.dictionaries.values() {
            *counts.entry(entry.label.clone()).or_default() += 1;
        }
        let mut used: FxHashSet<String> = FxHashSet::default();
        for (id, entry) in self.dictionaries.iter_mut() {
            let mut candidate = if counts.get(&entry.label).copied().unwrap_or(0) > 1 {
                format!("{} ({})", entry.label, dictionary_label_suffix(id))
            } else {
                entry.label.clone()
            };
            while used.contains(&candidate) {
                candidate = format!("{candidate} ({id})");
            }
            used.insert(candidate.clone());
            entry.label = candidate;
        }
    }

    pub fn record_input(&mut self, text: &str, id: ViewId) {
        if text.is_empty() {
            return;
        }

        let history = self.input_history.entry(id).or_insert_with(VecDeque::new);

        if history.front().map(String::as_str) != Some(text) {
            history.push_front(text.to_string());
        }

        if history.len() > INPUT_HISTORY_SIZE {
            history.pop_back();
        }
    }

    /// Enables or disables the device frontlight and keeps the persisted
    /// frontlight settings in sync.
    ///
    /// When automatic frontlight is enabled and coordinates are available,
    /// turning the light on recomputes the effective levels for the current
    /// time before applying them.
    pub async fn set_frontlight(&mut self, enable: bool) {
        self.settings.frontlight = enable;

        if enable {
            let levels = if self.settings.auto_frontlight {
                if let Some(coords) = crate::settings::resolve_coordinates(&self.settings) {
                    let night_brightness = self
                        .settings
                        .auto_frontlight_night_brightness
                        .unwrap_or_default();
                    crate::frontlight::auto::compute_auto_frontlight_levels(
                        Local::now(),
                        coords,
                        night_brightness,
                        self.settings.frontlight_levels.intensity,
                    )
                } else {
                    self.settings.frontlight_levels
                }
            } else {
                self.settings.frontlight_levels
            };
            if let Err(error) = self.device.frontlight_mut().set_warmth(levels.warmth).await {
                tracing::error!(error = %error, "failed to set frontlight warmth");
            }
            if let Err(error) = self
                .device
                .frontlight_mut()
                .set_intensity(levels.intensity)
                .await
            {
                tracing::error!(error = %error, "failed to set frontlight intensity");
            }
            self.settings.frontlight_levels = levels;
        } else {
            self.settings.frontlight_levels = self.device.frontlight().levels();
            if let Err(error) = self.device.frontlight_mut().turn_off().await {
                tracing::error!(error = %error, "failed to turn off frontlight");
            }
        }
    }

    pub fn framebuffer_with_dpi(&mut self) -> (&mut dyn Framebuffer, u16) {
        let dpi = self.device.dpi();
        let fb = self.device.framebuffer_mut();
        (fb, dpi)
    }

    pub fn framebuffer_and_fonts(&mut self) -> (&mut dyn Framebuffer, &mut Fonts, u16) {
        let dpi = self.device.dpi();
        let Context { device, fonts, .. } = self;
        let fb = device.framebuffer_mut();
        (fb, fonts, dpi)
    }

    /// Sets rotation at runtime using the same index for framebuffer and display.
    ///
    /// Writes `rotation` to the framebuffer and sets [`Display::rotation`](crate::framebuffer::Display::rotation)
    /// to the same value. [`crate::device::DeviceRotation::transformed_rotation`] applies only when
    /// reading the boot framebuffer state in [`Self::new`], not on runtime writes.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), level = tracing::Level::TRACE))]
    pub fn set_rotation(&mut self, rotation: i8) -> anyhow::Result<(u32, u32)> {
        set_rotation(&mut self.device, &mut self.display, rotation)
    }

    /// Borrows out the slice of the context that platform teardown needs.
    ///
    /// `rtc_shutdown_clean` is the outcome of
    /// [`crate::device::rtc::shutdown_rtc`]: when it is `false`, the alarm
    /// manager may still be held by a hung ioctl, so teardown must not wait on
    /// it.
    pub fn shutdown(&mut self, rtc_shutdown_clean: bool) -> ShutdownContext<'_, D> {
        ShutdownContext {
            device: &mut self.device,
            display: &mut self.display,
            settings: &mut self.settings,
            inhibitor: &self.inhibitor,
            wifi_session: &self.wifi_session,
            alarm_manager: self.alarm_manager.as_ref(),
            rtc_shutdown_clean,
            #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
            suspend: self.suspend.as_ref(),
        }
    }
}

/// The slice of a [`Context`] that platform teardown reads.
///
/// Excludes `fonts`, `library` and `dictionaries`: shutdown does not read them,
/// and `fonts` is the only field that is not `Send`, because it holds freetype
/// and harfbuzz pointers. Leaving it out is what lets
/// [`DeviceLifecycle::on_shutdown`](crate::device::DeviceLifecycle::on_shutdown)
/// return a `Send` future.
pub struct ShutdownContext<'a, D: Device> {
    pub device: &'a mut D,
    pub display: &'a mut Display,
    pub settings: &'a mut Settings,
    pub inhibitor: &'a Arc<Inhibitor>,
    pub wifi_session: &'a Arc<WifiSession>,
    pub alarm_manager: Option<&'a Arc<tokio::sync::Mutex<AlarmManager<D::Rtc>>>>,
    /// Whether [`crate::device::rtc::shutdown_rtc`] finished its RTC waits.
    /// `false` means the alarm manager may still be locked by a hung ioctl.
    pub rtc_shutdown_clean: bool,
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    pub(crate) suspend: Option<&'a SuspendCycle>,
}

impl<D: Device> ShutdownContext<'_, D> {
    /// Writes `rotation` to the framebuffer and to [`Display::rotation`].
    ///
    /// Shares its implementation with [`Context::set_rotation`] so the two
    /// cannot drift.
    pub fn set_rotation(&mut self, rotation: i8) -> anyhow::Result<(u32, u32)> {
        set_rotation(self.device, self.display, rotation)
    }

    /// Whether a suspend cycle is pending, over the same signals as
    /// [`is_suspend_active`](crate::device::suspend::is_suspend_active).
    ///
    /// The local signals (a pending `PrepareSuspend` task and an active cycle)
    /// are always read. When [`Self::rtc_shutdown_clean`] is `false`, the
    /// alarm-manager signal is unknown and is not queried; callers must treat
    /// that part as unknown, not as "no suspend".
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    pub async fn is_suspend_active(&mut self, tasks: &[crate::device::DeviceTask]) -> bool {
        if self.is_prepare_suspend_pending(tasks) || self.suspend.is_some() {
            return true;
        }
        if !self.rtc_shutdown_clean {
            return false;
        }
        crate::device::suspend::is_suspend_rtc_pending_in(self.alarm_manager.cloned()).await
    }

    /// Whether a `PrepareSuspend` device task is pending.
    pub fn is_prepare_suspend_pending(&self, tasks: &[crate::device::DeviceTask]) -> bool {
        tasks
            .iter()
            .any(|task| task.id == crate::device::DeviceTaskId::PrepareSuspend)
    }
}

/// Applies `rotation` to the device framebuffer and the display.
fn set_rotation<D: Device>(
    device: &mut D,
    display: &mut Display,
    rotation: i8,
) -> anyhow::Result<(u32, u32)> {
    let fb_rotation = device.framebuffer().rotation();
    let fb_dims = device.framebuffer().dims();
    let result = device.framebuffer_mut().set_rotation(rotation);
    if let Ok(new_dims) = result {
        device.refresh_framebuffer_from_kernel();
        display.rotation = rotation;
        display.dims = new_dims;
        let (context_rotation, context_dims) = (display.rotation, display.dims);
        tracing::debug!(
            rotation,
            fb_rotation_before = fb_rotation,
            fb_dims_before = ?fb_dims,
            context_rotation,
            context_dims = ?context_dims,
            new_fb_dims = ?new_dims,
            fb_rotation_after = device.framebuffer().rotation(),
            "set_rotation"
        );
        Ok(new_dims)
    } else {
        result
    }
}

#[cfg(test)]
pub mod test_helpers {
    use super::*;
    use crate::db::Database;
    use crate::device::AppContext;
    use crate::device::battery::Battery as _;
    use crate::device::test_device::TestDevice;
    use crate::frontlight::LightLevels;

    /// Async because [`Context::new`] is: the in-memory database, its
    /// migrations, and the library all have to be built on the runtime.
    pub async fn create_test_context() -> AppContext {
        create_test_context_from_device(TestDevice::new()).await
    }

    /// Installs a Linux soft-suspend inhibitor backed by temporary writable sysfs files.
    #[cfg(all(test, target_os = "linux"))]
    pub async fn install_linux_soft_suspend(context: &mut AppContext) -> tempfile::TempDir {
        use crate::device::inhibitor::Inhibitor;
        use crate::device::linux::soft_suspend::paths::SoftSuspendPaths;
        use crate::device::soft_suspend::SoftSuspendBackend as _;
        use std::sync::Arc;

        let (dir, paths) = SoftSuspendPaths::test_fixture();
        let inhibitor = Inhibitor::with_paths(
            paths,
            None,
            std::sync::Arc::new(crate::device::battery::FakeBattery::new()),
        );
        inhibitor
            .apply_settings(
                context.settings.autosleep_mode,
                context.settings.indicate_autosleep_led,
                context.settings.autosleep_grace_duration(),
            )
            .await
            .expect("apply soft-suspend settings");
        context
            .wifi_session
            .set_inhibitor(Arc::clone(&inhibitor))
            .await;
        context.inhibitor = inhibitor;
        dir
    }

    pub async fn create_test_context_from_device(device: TestDevice) -> AppContext {
        crate::crypto::init_crypto_provider();
        let mut database = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        let mut settings = Settings::default();
        let encryption = Encryption::development();
        database
            .init(&device, 0, &mut settings, &encryption)
            .await
            .expect("failed to run migrations");
        let status_led = StatusLed::new(device.device_leds());
        let dictionary_db = crate::dictionary::DictionaryDb::open(":memory:")
            .await
            .expect("in-memory dictionary database");
        Context::new(
            device,
            Library::new(Path::new("/tmp"), &database, "test")
                .await
                .unwrap(),
            database,
            encryption,
            dictionary_db,
            settings,
            Fonts::load_from(
                Path::new(
                    &env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for this test."),
                )
                .to_path_buf(),
            )
            .expect("Failed to load fonts"),
            status_led,
        )
        .await
    }

    pub async fn load_test_dictionaries(context: &mut AppContext) {
        context.load_dictionaries().await;
    }

    pub(crate) async fn load_dictionaries_at(context: &mut AppContext, path: PathBuf) {
        context.load_dictionaries_at(path).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_create_test_context_defaults() {
        let mut context = create_test_context().await;
        assert_eq!(context.display.dims, (600, 800));
        assert!(!context.plugged);
        assert!(!context.covered);
        assert!(!context.shared);
        assert!(!context.online);
        #[cfg(feature = "kobo")]
        assert!(context.suspend.is_none());
        assert_eq!(context.notification_index, 0);
        assert!(context.dictionaries.is_empty());
        assert!(context.keyboard_layouts.contains_key("English"));
        assert!(context.input_history.is_empty());
        assert_eq!(context.kb_rect, Rectangle::default());
        assert!(!context.inhibitor.is_supported());
        context.release_startup_lease();
        assert!(context.inhibitor.is_empty());
        let _lease = context
            .inhibitor
            .acquire(Kind::SoftSuspend, SoftSuspendName::Test)
            .await
            .unwrap();
        assert!(!context.inhibitor.is_supported());
        assert!(!context.inhibitor.is_empty());
        assert_eq!(context.inhibitor.holders().len(), 1);
        drop(_lease);
        assert!(context.inhibitor.is_empty());
        assert!(context.inhibitor.holders().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn start_mdns_is_best_effort() {
        let mut context = create_test_context().await;
        assert!(!context.mdns.is_live());
        context.mdns.start();
        if context.mdns.is_live() {
            assert!(context.mdns.presence_registered());
        }
        context.mdns.shutdown();
        assert!(!context.mdns.is_live());
    }

    /// A wake lock must already be held when autosleep is enabled, otherwise
    /// the kernel suspends the still-initialising process.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fresh_context_holds_startup_lease_until_released() {
        let mut context = create_test_context().await;
        assert_eq!(
            context.inhibitor.holders(),
            vec![crate::lease::LeaseName::from(SoftSuspendName::Startup)]
        );

        context.release_startup_lease();
        assert!(context.inhibitor.holders().is_empty());

        context.release_startup_lease();
        assert!(context.inhibitor.holders().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_create_test_context_frontlight() {
        let mut context = create_test_context().await;
        let levels = context.device.frontlight().levels();
        assert_eq!(levels.intensity, LightLevels::default().intensity);
        assert_eq!(levels.warmth, LightLevels::default().warmth);

        context.set_frontlight(false).await;
        assert!(!context.settings.frontlight);

        context.set_frontlight(true).await;
        assert!(context.settings.frontlight);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_create_test_context_battery() {
        let context = create_test_context().await;
        let capacity = context
            .device
            .battery()
            .capacity()
            .await
            .expect("battery capacity");
        assert_eq!(capacity, vec![50.0]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_create_test_context_record_input() {
        let mut context = create_test_context().await;
        context.record_input("hello", ViewId::SearchBar);
        context.record_input("world", ViewId::SearchBar);

        let history = context.input_history.get(&ViewId::SearchBar).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history.front(), Some(&"world".to_string()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn set_rotation_updates_display_rotation() {
        let mut context = create_test_context().await;
        context.set_rotation(1).expect("rotation should succeed");
        assert_eq!(context.display.rotation, 1);
        assert_eq!(context.device.framebuffer().rotation(), 0);
    }

    pub(crate) async fn seed_dictionary(
        context: &AppContext,
        root: &Path,
        relative: &str,
        dict_id: i64,
    ) {
        use crate::helpers::Fingerprint as _;
        let pool = context.dictionary_pool();

        let index_path = root.join(format!("{relative}.index"));
        let content_path = root.join(format!("{relative}.dict"));
        tokio::fs::create_dir_all(index_path.parent().expect("dictionary parent"))
            .await
            .expect("create dictionary folder");
        let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/dictionary/testdata");
        tokio::fs::copy(testdata.join("case_insensitive_dict.index"), &index_path)
            .await
            .expect("copy test index");
        tokio::fs::copy(testdata.join("case_insensitive_dict.dict"), &content_path)
            .await
            .expect("copy test dictionary");
        let marker = if relative.starts_with("reader-dict/eng") {
            "ENGLISH!!!"
        } else {
            "GERMAN!!!!"
        };
        let mut content_bytes = tokio::fs::read(&content_path)
            .await
            .expect("read test dictionary");
        content_bytes[428..443].copy_from_slice(format!("foo\n{marker}\n").as_bytes());
        tokio::fs::write(&content_path, content_bytes)
            .await
            .expect("write test dictionary");
        let mut index_bytes = tokio::fs::read(&index_path).await.expect("read test index");
        index_bytes.extend_from_slice(relative.as_bytes());
        tokio::fs::write(&index_path, index_bytes)
            .await
            .expect("write test index");

        let fingerprint = index_path
            .as_path()
            .fingerprint()
            .await
            .expect("fingerprint test index")
            .to_string();
        let path_key = index_path.to_string_lossy().into_owned();
        sqlx::query!(
            "INSERT OR IGNORE INTO dictionary_index_meta (dict_id, fingerprint, dict_path, total_lines, indexed_lines, completed) VALUES (?, ?, ?, 0, 0, 1)",
            dict_id,
            fingerprint,
            path_key,
        )
        .execute(&pool)
        .await
        .expect("insert index meta");

        for (word, offset, size) in [
            ("00-database-allchars", 1, 1),
            ("00-database-short", 47, 14),
            ("foo", 428, 15),
        ] {
            sqlx::query!(
                "INSERT INTO dictionary_index_entry (dict_id, word, offset, size, original) VALUES (?, ?, ?, ?, ?)",
                dict_id,
                word,
                offset,
                size,
                None::<String>,
            )
            .execute(&pool)
            .await
            .expect("insert index entry");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dictionaries_sharing_a_short_name_get_distinct_labels() {
        let mut context = create_test_context().await;
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("dictionaries");
        tokio::fs::create_dir_all(&root)
            .await
            .expect("dictionaries dir");
        seed_dictionary(&context, &root, "reader-dict/eng/eng", 1).await;
        seed_dictionary(&context, &root, "custom/fre", 2).await;

        context.load_dictionaries_at(root).await;

        assert_eq!(context.dictionaries.len(), 2);
        let reader = DictionaryId::Source {
            source: crate::dictionary::SourceId::ReaderDictMonolingual,
            key: "eng".to_owned(),
        };
        let manual = DictionaryId::Manual {
            path: "custom/fre".to_owned(),
        };
        assert_eq!(
            context.dictionaries[&reader].label,
            "Test Dict (Reader-dict)"
        );
        assert_eq!(
            context.dictionaries[&manual].label,
            "Test Dict (custom/fre)"
        );
        assert_eq!(context.dictionaries[&reader].languages, ["eng"]);
        assert!(context.dictionaries[&manual].languages.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn manual_dictionary_is_found_on_disk() {
        let mut context = create_test_context().await;
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("dictionaries");
        tokio::fs::create_dir_all(&root)
            .await
            .expect("dictionaries dir");
        seed_dictionary(&context, &root, "custom/fr", 1).await;

        context.load_dictionaries_at(root).await;

        let id = DictionaryId::Manual {
            path: "custom/fr".to_owned(),
        };
        assert_eq!(context.dictionaries.len(), 1);
        let entry = &context.dictionaries[&id];
        assert_eq!(entry.label, "Test Dict");
        assert!(entry.languages.is_empty());
    }
}
