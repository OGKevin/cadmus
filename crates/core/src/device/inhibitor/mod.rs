//! Cadmus inhibitor subsystem.
//!
//! Named **inhibitor leases** let features tell Cadmus (and, on Linux, the
//! kernel) that critical or in-flight work must not be interrupted. Four kinds
//! exist:
//!
//! | Kind | Wake lock | Blocks Cadmus suspend | Blocks user exits |
//! |------|-----------|----------------------|-------------------|
//! | [`Kind::SoftSuspend`] | Yes (Linux; suppressed during the kernel-sleep window) | No | No |
//! | [`Kind::Sleep`] | Yes (implies SoftSuspend) | Auto Suspend only | No |
//! | [`Kind::Full`] | Yes (implies SoftSuspend) | Yes | Yes |
//! | [`Kind::KernelSleep`] | Yes (implies SoftSuspend) | Kernel sleep step only | No |
//!
//! # API ownership
//!
//! All inhibit acquires go through [`Inhibitor::acquire`]. SoftSuspend is not a
//! parallel public lease API — call sites that need SoftSuspend wake-lock
//! behaviour acquire through [`Inhibitor::acquire`] and handle [`InhibitorError`].
//!
//! # Composition
//!
//! [`Inhibitor`] orchestrates kinds. Platform SoftSuspend implementations are
//! injected as [`SoftSuspendKind`]. Linux wake
//! lock and autosleep live under [`crate::device::linux::soft_suspend`] and are
//! built by device probe code, then passed into [`Inhibitor::new`].
//! Full and Sleep acquire read capacity from the shared [`Battery`] and compare
//! it to [`INHIBIT_MIN_CAPACITY_PERCENT`].
//!
//! [`Kind::Full`] tracking, the nested `"full-inhibit"` wake lock, and the
//! status-LED pulse live in the `full` implementation module.
//! [`Kind::Sleep`] tracking and the nested `"sleep-inhibit"` wake lock live in
//! the `sleep` implementation module. [`Kind::KernelSleep`] tracking and the
//! nested `"kernel-sleep-inhibit"` wake lock live in the `kernel_sleep`
//! implementation module. On Kobo the last drop of any kind posts
//! [`Event::InhibitCleared`](crate::view::Event::InhibitCleared) naming the
//! kind, so the suspend orchestrator can flush a deferred suspend or continue a
//! Parked suspend on the main loop. The last Sleep inhibition lease release
//! flushes a Deferred Auto Suspend; it leaves a deferred Explicit suspend for
//! the Full release.
//!
//! ```ignore
//! match inhibitor.acquire(Kind::SoftSuspend, SoftSuspendName::Wifi).await {
//!     Ok(guard) => { /* … work … */ }
//!     Err(error) => tracing::error!(error = %error, "wifi soft-suspend acquire failed"),
//! }
//! ```

mod error;
mod full;
mod guard;
mod kernel_sleep;
mod kind;
mod sleep;
pub(crate) mod soft_suspend;

pub use error::InhibitorError;
pub use guard::InhibitorGuard;
pub use kind::Kind;
pub use soft_suspend::SoftSuspendName;
#[cfg(any(test, feature = "kobo", docsrs))]
pub(crate) use soft_suspend::{WakeLockPauseOutcome, WakeLockResumeOutcome};

use crate::device::battery::{Battery, FakeBattery};
#[cfg(all(test, target_os = "linux"))]
use crate::device::leds::DeviceLeds;
use crate::device::leds::{NoopLeds, StatusLed};
use crate::device::soft_suspend::SoftSuspendBackend;
use crate::device::soft_suspend::mode::AutosleepMode;
use crate::lease::LeaseName;
use soft_suspend::{NoOpSoftSuspendKind, SoftSuspendKind};
use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::device::linux::soft_suspend::kind::LinuxSoftSuspendKind;
#[cfg(all(test, target_os = "linux"))]
use crate::device::linux::soft_suspend::paths::SoftSuspendPaths;

/// Minimum battery capacity (percent) required to acquire [`Kind::Full`] or
/// [`Kind::Sleep`].
///
/// Matches Kobo firmware: Nickel refuses to install `KoboRoot.tgz` (and similar
/// onboard updates) when capacity is below 20%. Full inhibit is used for work
/// that ends in such an update path (for example OTA), so Cadmus uses the same
/// floor rather than [`BatterySettings::power_off`](crate::settings::BatterySettings::power_off).
/// Sleep uses the same floor because holding the device awake on an almost
/// empty battery has the same problem. [`Kind::KernelSleep`] skips this gate:
/// refusing on a low battery would cause the unsafe system sleep it prevents.
pub(crate) const INHIBIT_MIN_CAPACITY_PERCENT: f32 = 20.0;

/// Top-level inhibitor: Kind orchestration over injected backends.
///
/// Construct with [`Self::new`] after building a SoftSuspend-kind backend, or
/// [`Self::noop`] for emulator / unsupported hosts. Store on
/// [`Context`](crate::context::Context) and acquire via [`Self::acquire`].
///
/// Implements [`SoftSuspendBackend`] by forwarding settings and holder queries
/// to the injected SoftSuspend kind. Full-holder, Sleep-holder, and
/// KernelSleep-holder liveness are separate queries (`full_active` /
/// `sleep_active` / `kernel_sleep_active`, Kobo / tests), not this trait.
pub struct Inhibitor {
    soft_suspend: Arc<dyn SoftSuspendKind>,
    full: full::FullInhibitState,
    sleep: sleep::SleepInhibitState,
    kernel_sleep: kernel_sleep::KernelSleepInhibitState,
    battery: Arc<dyn Battery>,
}

impl Inhibitor {
    /// Composes an inhibitor from SoftSuspend backend, LED arbiter, and shared battery.
    ///
    /// The same [`SoftSuspendKind`] is used for direct SoftSuspend acquires and
    /// for the nested `"full-inhibit"` / `"sleep-inhibit"` /
    /// `"kernel-sleep-inhibit"` leases taken while any Full, Sleep, or
    /// KernelSleep holder is active. [`StatusLed`] multiplexes Full pulse over
    /// soft-indicate.
    pub fn new(
        soft_suspend: Arc<dyn SoftSuspendKind>,
        status_led: Arc<StatusLed>,
        battery: Arc<dyn Battery>,
    ) -> Arc<Self> {
        let full = full::FullInhibitState::new(Arc::clone(&soft_suspend), Arc::clone(&status_led));
        let sleep = sleep::SleepInhibitState::new(Arc::clone(&soft_suspend));
        let kernel_sleep = kernel_sleep::KernelSleepInhibitState::new(Arc::clone(&soft_suspend));
        soft_suspend.set_full_tracker(full.downgrade_tracker());
        soft_suspend.set_kernel_sleep_tracker(kernel_sleep.downgrade_tracker());
        Arc::new(Self {
            soft_suspend,
            full,
            sleep,
            kernel_sleep,
            battery,
        })
    }

    /// Inert inhibitor: NoOp SoftSuspend kind, no LED hardware, shared fake battery.
    pub fn noop() -> Arc<Self> {
        Self::new(
            NoOpSoftSuspendKind::new(),
            StatusLed::new(Arc::new(NoopLeds)),
            Arc::new(FakeBattery::new()),
        )
    }

    /// Builds a Linux SoftSuspend kind when sysfs is available, otherwise an
    /// inert NoOp that never touches `/sys/power`.
    ///
    /// `status_led` is the arbiter created from this device's [`DeviceLeds`](crate::device::leds::DeviceLeds).
    /// It is handed to autosleep and Full-inhibit. The inhibitor does not keep
    /// its own copy.
    #[cfg(target_os = "linux")]
    pub fn from_system(status_led: Arc<StatusLed>, battery: Arc<dyn Battery>) -> Arc<Self> {
        match LinuxSoftSuspendKind::try_from_system(Arc::clone(&status_led)) {
            Some(kind) => Self::new(kind, status_led, battery),
            None => Self::new(NoOpSoftSuspendKind::new(), status_led, battery),
        }
    }

    /// Always constructs a live Linux SoftSuspend inhibitor with injectable paths (tests).
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn with_paths(
        paths: SoftSuspendPaths,
        leds: Option<Arc<dyn DeviceLeds>>,
        battery: Arc<dyn Battery>,
    ) -> Arc<Self> {
        Self::with_paths_and_writer(paths, leds, battery, None)
    }

    /// Installs a deterministic sysfs writer hook before starting the backend.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn with_paths_and_writer(
        paths: SoftSuspendPaths,
        leds: Option<Arc<dyn DeviceLeds>>,
        battery: Arc<dyn Battery>,
        writer: Option<crate::device::linux::soft_suspend::wake::WakeWriteHook>,
    ) -> Arc<Self> {
        let leds = match leds {
            Some(leds) => leds,
            None => {
                tracing::warn!("status LED unavailable, using noop");
                Arc::new(NoopLeds)
            }
        };
        let status_led = StatusLed::new(leds);
        let kind = LinuxSoftSuspendKind::with_paths(paths, Arc::clone(&status_led));
        if let Some(writer) = writer {
            kind.set_write_hook(writer);
        }
        Self::new(kind, status_led, battery)
    }

    /// Registers a callback invoked on the thread that drops the last Full holder.
    ///
    /// Kobo lifecycle posts [`Event::InhibitCleared`](crate::view::Event::InhibitCleared)
    /// with [`Kind::Full`] so a deferred suspend can run when
    /// [`Context::deferred_suspend`](crate::context::Context::deferred_suspend)
    /// is set. The callback is **not** the UI thread; it only enqueues.
    ///
    /// Replacing the notifier drops the previous callback. OTA success should
    /// send [`Event::ClearDeferredSuspend`](crate::view::Event::ClearDeferredSuspend)
    /// *before* dropping `"ota"` so this flush is a no-op across reboot.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn set_full_release_notifier(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.full.set_on_last_release(notify);
    }

    /// Registers a callback invoked on the thread that drops the last Sleep holder.
    ///
    /// Kobo lifecycle posts [`Event::InhibitCleared`](crate::view::Event::InhibitCleared)
    /// with [`Kind::Sleep`] so the suspend orchestrator can flush a Deferred
    /// Auto Suspend; a deferred Explicit suspend stays queued for the Full
    /// release. Every current Sleep holder releases on the main loop, so the
    /// callback must only enqueue. [`Kind::Full`] OTA releases are the off-thread
    /// case; see [`Self::set_full_release_notifier`].
    ///
    /// Replacing the notifier drops the previous callback.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn set_sleep_release_notifier(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.sleep.set_on_last_release(notify);
    }

    /// Registers a callback invoked on the thread that drops the last
    /// KernelSleep holder.
    ///
    /// Kobo lifecycle posts
    /// [`Event::InhibitCleared`](crate::view::Event::InhibitCleared) with
    /// [`Kind::KernelSleep`] so a Parked suspend can continue into sleep on the
    /// main loop. The callback must only enqueue.
    ///
    /// Replacing the notifier drops the previous callback.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn set_kernel_sleep_release_notifier(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.kernel_sleep.set_on_last_release(notify);
    }

    /// Returns whether a [`Kind::Full`] holder is active or a Full request is
    /// waiting to be granted.
    ///
    /// Kobo uses this to defer [`start_cycle`](crate::device::suspend::start_cycle)
    /// and to ignore user exits (menu power-off / restart / quit, long-press
    /// power, live AutoPowerOff). SoftSuspend-only holders do not count.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn full_active(&self) -> bool {
        self.full.full_active()
    }

    /// Locks the gate that serializes suspend entry with Full-holder acquisition.
    #[cfg(any(feature = "kobo", docsrs))]
    pub(crate) async fn lock_full_suspend_gate(&self) -> full::ClassicSuspendGateToken {
        self.full.lock_suspend_gate().await
    }

    /// Returns whether any [`Kind::Sleep`] holder is active.
    ///
    /// The Auto Suspend path defers while this is true. Explicit `start_cycle`
    /// (cover, power button, menu Suspend) still runs; the kernel-sleep window
    /// suppresses the shared `cadmus` lock while the nested `"sleep-inhibit"`
    /// lease remains tracked. User exits and live AutoPowerOff are not blocked.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn sleep_active(&self) -> bool {
        self.sleep.sleep_active()
    }

    /// Returns whether any [`Kind::KernelSleep`] holder is active.
    ///
    /// The suspend orchestrator checks this immediately before the step where
    /// the kernel sleeps (deep-idle arming and the Classic `/sys/power/state`
    /// write); user exits, Auto Suspend start, and Auto Power Off are not
    /// blocked.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn kernel_sleep_active(&self) -> bool {
        self.kernel_sleep.kernel_sleep_active()
    }

    /// Releases the kernel wake lock for a Cadmus suspend sleep window.
    ///
    /// Every SoftSuspend lease, including the nested `"sleep-inhibit"`,
    /// `"full-inhibit"`, and `"kernel-sleep-inhibit"` leases, stays tracked.
    /// The kernel `cadmus` lock is released immediately, bypassing autosleep
    /// grace, and acquire/release transitions do not write the wake-lock nodes
    /// until [`Self::resume_soft_suspend_wake_lock`]. A live Full holder blocks
    /// suppression so critical work keeps kernel wake-lock protection; a live
    /// KernelSleep holder blocks it so autosleep cannot sleep the device on
    /// its own. Full wins when both are held.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) async fn pause_soft_suspend_wake_lock(&self) -> WakeLockPauseOutcome {
        self.soft_suspend.pause_wake_lock().await
    }

    /// Ends a Cadmus suspend sleep window.
    ///
    /// Re-acquires the kernel `cadmus` lock when any SoftSuspend holder is
    /// still alive; otherwise leaves it unlocked.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) async fn resume_soft_suspend_wake_lock(&self) -> WakeLockResumeOutcome {
        self.soft_suspend.resume_wake_lock().await
    }

    /// Checks whether a pause epoch still represents live suppression.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn wake_lock_epoch_is_current(&self, epoch: soft_suspend::SuppressionEpoch) -> bool {
        self.soft_suspend.wake_lock_epoch_is_current(epoch)
    }

    /// Whether only a KernelSleep lease ended the last suppression window, even
    /// if that lease is gone again.
    #[cfg(any(test, feature = "kobo", docsrs))]
    pub(crate) fn interrupted_by_kernel_sleep(&self) -> bool {
        self.soft_suspend.interrupted_by_kernel_sleep()
    }

    /// Stops wake-lock transitions and awaits the final hardware release.
    ///
    /// # Errors
    ///
    /// Returns [`InhibitorError::WakeLockWriteFailed`] when the kernel wake lock
    /// cannot be released, or [`InhibitorError::WorkerFailed`] when the wake-lock
    /// control worker stopped or dropped its reply.
    pub async fn shutdown(&self) -> Result<(), InhibitorError> {
        self.soft_suspend.shutdown().await
    }

    /// Acquires a named inhibitor guard.
    ///
    /// [`Kind::SoftSuspend`] maps to the injected SoftSuspend-kind wake lock.
    /// [`Kind::Sleep`] registers a Sleep holder and nested `"sleep-inhibit"`
    /// wake lock. [`Kind::Full`] also registers a Full holder, nested
    /// `"full-inhibit"` wake lock, and status-LED blink. Both Sleep and Full
    /// read shared battery capacity first and refuse the lease when it is too
    /// low or unreadable. [`Kind::KernelSleep`] registers a KernelSleep holder
    /// and nested `"kernel-sleep-inhibit"` wake lock without a battery gate.
    ///
    /// Drop the returned [`InhibitorGuard`] to release. The last Full, Sleep,
    /// and KernelSleep drops each fire their last-release notifier if one is
    /// installed (Kobo posts [`Event::InhibitCleared`](crate::view::Event::InhibitCleared)
    /// with the released kind).
    ///
    /// # Errors
    ///
    /// Any kind fails with [`InhibitorError::WorkerFailed`] when the
    /// confirmation or control worker stopped, panicked, or was cancelled —
    /// except [`Kind::KernelSleep`], which keeps its lease on confirmation
    /// failure because dropping it would permit the unsafe sleep it prevents.
    /// [`Kind::Sleep`] and [`Kind::Full`] fail with
    /// [`InhibitorError::BatteryTooLow`] when shared battery capacity is below
    /// [`INHIBIT_MIN_CAPACITY_PERCENT`] or cannot be read. A refused acquire
    /// registers no holder and takes no nested wake lock. [`Kind::Full`] also
    /// fails with [`InhibitorError::WakeLockWriteFailed`] when the kernel wake
    /// lock cannot be confirmed. [`Kind::SoftSuspend`] and
    /// [`Kind::KernelSleep`] are never battery-gated.
    pub async fn acquire(
        &self,
        kind: Kind,
        name: impl Into<LeaseName>,
    ) -> Result<InhibitorGuard, InhibitorError> {
        let name = name.into();
        match kind {
            Kind::SoftSuspend => Ok(InhibitorGuard::soft_suspend(
                self.soft_suspend.acquire_lease(name).await?,
            )),
            Kind::Sleep => {
                self.ensure_battery_allows_lease().await?;
                Ok(InhibitorGuard::sleep(self.sleep.acquire(name).await?))
            }
            Kind::Full => {
                self.ensure_battery_allows_lease().await?;
                let lease = self.full.acquire(name).await?;
                Ok(InhibitorGuard::full(lease))
            }
            Kind::KernelSleep => Ok(InhibitorGuard::kernel_sleep(
                self.kernel_sleep.acquire(name).await?,
            )),
        }
    }

    /// Returns whether the shared battery allows a [`Kind::Full`] or
    /// [`Kind::Sleep`] lease, without taking one.
    ///
    /// Uses the same floor as [`Self::ensure_battery_allows_lease`], so a
    /// caller can report the refusal before another screen takes the lease.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn battery_allows_lease(&self) -> bool {
        self.ensure_battery_allows_lease().await.is_ok()
    }

    async fn ensure_battery_allows_lease(&self) -> Result<(), InhibitorError> {
        let capacity = self
            .battery
            .capacity()
            .await
            .ok()
            .and_then(|values| values.into_iter().next())
            .ok_or(InhibitorError::BatteryTooLow)?;
        if capacity < INHIBIT_MIN_CAPACITY_PERCENT {
            return Err(InhibitorError::BatteryTooLow);
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl SoftSuspendBackend for Inhibitor {
    fn is_supported(&self) -> bool {
        self.soft_suspend.is_supported()
    }

    fn mode(&self) -> AutosleepMode {
        self.soft_suspend.mode()
    }

    fn indicate_autosleep_led(&self) -> bool {
        self.soft_suspend.indicate_autosleep_led()
    }

    fn autosleep_grace(&self) -> Duration {
        self.soft_suspend.autosleep_grace()
    }

    fn available_modes(&self) -> Vec<AutosleepMode> {
        self.soft_suspend.available_modes()
    }

    fn sanitize_mode(&self, mode: AutosleepMode) -> AutosleepMode {
        self.soft_suspend.sanitize_mode(mode)
    }

    async fn set_mode(&self, mode: AutosleepMode) -> Result<(), std::io::Error> {
        self.soft_suspend.set_mode(mode).await
    }

    fn set_indicate_autosleep_led(&self, enabled: bool) {
        self.soft_suspend.set_indicate_autosleep_led(enabled);
    }

    fn set_autosleep_grace(&self, grace: Duration) {
        self.soft_suspend.set_autosleep_grace(grace);
    }

    fn len(&self) -> usize {
        self.soft_suspend.len()
    }

    fn holders(&self) -> Vec<LeaseName> {
        self.soft_suspend.holders()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn inhibitor_with_capacity(capacity: f32) -> Arc<Inhibitor> {
        let battery = Arc::new(FakeBattery::new());
        battery.set_capacity(capacity);
        Inhibitor::new(
            NoOpSoftSuspendKind::new(),
            StatusLed::new(Arc::new(NoopLeds)),
            battery,
        )
    }

    struct UnreadableBattery;

    #[async_trait::async_trait]
    impl Battery for UnreadableBattery {
        async fn capacity(&self) -> Result<Vec<f32>, anyhow::Error> {
            Err(anyhow::anyhow!("capacity unreadable"))
        }

        async fn status(&self) -> Result<Vec<crate::device::battery::Status>, anyhow::Error> {
            Err(anyhow::anyhow!("status unreadable"))
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn soft_suspend_acquire_on_noop() {
        let inhibitor = Inhibitor::noop();
        let guard = inhibitor
            .acquire(Kind::SoftSuspend, SoftSuspendName::Wifi)
            .await
            .unwrap();
        assert!(guard.is_active());
        assert_eq!(inhibitor.len(), 1);
        drop(guard);
        assert_eq!(inhibitor.len(), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn noop_second_pause_gets_new_epoch() {
        let inhibitor = Inhibitor::noop();
        let WakeLockPauseOutcome::Paused(first) = inhibitor.pause_soft_suspend_wake_lock().await
        else {
            panic!("NoOp pause must produce a suppression epoch")
        };
        assert!(inhibitor.wake_lock_epoch_is_current(first));
        assert_eq!(
            inhibitor.resume_soft_suspend_wake_lock().await,
            WakeLockResumeOutcome::Unheld
        );
        assert!(!inhibitor.wake_lock_epoch_is_current(first));

        let WakeLockPauseOutcome::Paused(second) = inhibitor.pause_soft_suspend_wake_lock().await
        else {
            panic!("NoOp pause must produce a suppression epoch")
        };
        assert_ne!(first, second);
        assert!(!inhibitor.wake_lock_epoch_is_current(first));
        assert!(inhibitor.wake_lock_epoch_is_current(second));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_tracking_on_noop() {
        let inhibitor = inhibitor_with_capacity(50.0);
        let guard = inhibitor.acquire(Kind::Full, "ota").await.unwrap();
        assert!(inhibitor.full_active());
        drop(guard);
        assert!(!inhibitor.full_active());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_implies_nested_soft_suspend_wake_lock() {
        let inhibitor = inhibitor_with_capacity(50.0);
        let _guard = inhibitor.acquire(Kind::Full, "ota").await.unwrap();
        assert!(
            inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "full-inhibit")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn soft_suspend_only_does_not_block_full() {
        let inhibitor = Inhibitor::noop();
        let _soft = inhibitor
            .acquire(Kind::SoftSuspend, SoftSuspendName::Wifi)
            .await
            .unwrap();
        assert!(!inhibitor.full_active());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_acquire_rejected_below_min_capacity() {
        let inhibitor = inhibitor_with_capacity(INHIBIT_MIN_CAPACITY_PERCENT - 1.0);
        let result = inhibitor.acquire(Kind::Full, "ota").await;
        assert!(matches!(result, Err(InhibitorError::BatteryTooLow)));
        assert!(!inhibitor.full_active());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_acquire_allowed_at_min_capacity() {
        let inhibitor = inhibitor_with_capacity(INHIBIT_MIN_CAPACITY_PERCENT);
        assert!(inhibitor.acquire(Kind::Full, "ota").await.is_ok());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_release_notifier_runs_on_last_drop() {
        let inhibitor = inhibitor_with_capacity(50.0);
        let fired = Arc::new(AtomicU32::new(0));
        let fired_cb = Arc::clone(&fired);
        inhibitor.set_full_release_notifier(Arc::new(move || {
            fired_cb.fetch_add(1, Ordering::SeqCst);
        }));
        let guard = inhibitor.acquire(Kind::Full, "ota").await.unwrap();
        assert_eq!(fired.load(Ordering::SeqCst), 0);
        drop(guard);
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_acquire_rejected_below_min_capacity() {
        let inhibitor = inhibitor_with_capacity(INHIBIT_MIN_CAPACITY_PERCENT - 1.0);
        let result = inhibitor.acquire(Kind::Sleep, "main-menu").await;
        assert!(matches!(result, Err(InhibitorError::BatteryTooLow)));
        assert!(!inhibitor.sleep_active());
        assert!(!inhibitor.full_active());
        assert!(
            !inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "sleep-inhibit")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_acquire_allowed_at_min_capacity() {
        let inhibitor = inhibitor_with_capacity(INHIBIT_MIN_CAPACITY_PERCENT);
        let guard = inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap();
        assert!(guard.is_active());
        assert!(inhibitor.sleep_active());
        assert!(
            inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "sleep-inhibit")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_acquire_rejected_when_capacity_unreadable() {
        let inhibitor = Inhibitor::new(
            NoOpSoftSuspendKind::new(),
            StatusLed::new(Arc::new(NoopLeds)),
            Arc::new(UnreadableBattery),
        );
        let result = inhibitor.acquire(Kind::Sleep, "main-menu").await;
        assert!(matches!(result, Err(InhibitorError::BatteryTooLow)));
        assert!(!inhibitor.sleep_active());
        assert!(inhibitor.holders().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_tracking_on_noop() {
        let inhibitor = Inhibitor::noop();
        let guard = inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap();
        assert!(inhibitor.sleep_active());
        assert!(!inhibitor.full_active());
        drop(guard);
        assert!(!inhibitor.sleep_active());
        assert!(!inhibitor.full_active());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_implies_nested_soft_suspend_wake_lock() {
        let inhibitor = Inhibitor::noop();
        let _guard = inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap();
        assert!(
            inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "sleep-inhibit")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_and_full_coexist() {
        let inhibitor = inhibitor_with_capacity(50.0);
        let sleep = inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap();
        let full = inhibitor.acquire(Kind::Full, "ota").await.unwrap();
        assert!(inhibitor.sleep_active());
        assert!(inhibitor.full_active());
        drop(sleep);
        assert!(!inhibitor.sleep_active());
        assert!(inhibitor.full_active());
        drop(full);
        assert!(!inhibitor.full_active());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_release_notifier_runs_on_last_drop() {
        let inhibitor = Inhibitor::noop();
        let fired = Arc::new(AtomicU32::new(0));
        let fired_cb = Arc::clone(&fired);
        inhibitor.set_sleep_release_notifier(Arc::new(move || {
            fired_cb.fetch_add(1, Ordering::SeqCst);
        }));
        let guard = inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap();
        assert_eq!(fired.load(Ordering::SeqCst), 0);
        drop(guard);
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_release_notifier_waits_for_last_holder() {
        let inhibitor = Inhibitor::noop();
        let fired = Arc::new(AtomicU32::new(0));
        let fired_cb = Arc::clone(&fired);
        inhibitor.set_sleep_release_notifier(Arc::new(move || {
            fired_cb.fetch_add(1, Ordering::SeqCst);
        }));
        let first = inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap();
        let last = inhibitor.acquire(Kind::Sleep, "companion").await.unwrap();
        drop(first);
        assert_eq!(fired.load(Ordering::SeqCst), 0);
        drop(last);
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sleep_release_notifier_replacement_drops_previous() {
        let inhibitor = Inhibitor::noop();
        let previous = Arc::new(AtomicU32::new(0));
        let previous_cb = Arc::clone(&previous);
        inhibitor.set_sleep_release_notifier(Arc::new(move || {
            previous_cb.fetch_add(1, Ordering::SeqCst);
        }));
        let fired = Arc::new(AtomicU32::new(0));
        let fired_cb = Arc::clone(&fired);
        inhibitor.set_sleep_release_notifier(Arc::new(move || {
            fired_cb.fetch_add(1, Ordering::SeqCst);
        }));
        drop(inhibitor.acquire(Kind::Sleep, "main-menu").await.unwrap());
        assert_eq!(previous.load(Ordering::SeqCst), 0);
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_acquire_takes_nested_soft_suspend_lease() {
        let inhibitor = Inhibitor::noop();
        let guard = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        assert!(guard.is_active());
        assert!(inhibitor.kernel_sleep_active());
        assert!(!inhibitor.sleep_active());
        assert!(!inhibitor.full_active());
        assert!(
            inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "kernel-sleep-inhibit")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_second_holder_does_not_reacquire_nested_lease() {
        let inhibitor = Inhibitor::noop();
        let first = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        let second = inhibitor.acquire(Kind::KernelSleep, "test").await.unwrap();
        assert_eq!(
            inhibitor
                .holders()
                .iter()
                .filter(|name| name.as_str() == "kernel-sleep-inhibit")
                .count(),
            1
        );
        drop(first);
        assert!(inhibitor.kernel_sleep_active());
        assert!(
            inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "kernel-sleep-inhibit")
        );
        drop(second);
        assert!(!inhibitor.kernel_sleep_active());
        assert!(
            !inhibitor
                .holders()
                .iter()
                .any(|name| name.as_str() == "kernel-sleep-inhibit")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_acquire_allowed_below_min_capacity() {
        let inhibitor = inhibitor_with_capacity(INHIBIT_MIN_CAPACITY_PERCENT - 1.0);
        let guard = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        assert!(guard.is_active());
        assert!(inhibitor.kernel_sleep_active());
        assert!(matches!(
            inhibitor.acquire(Kind::Sleep, "main-menu").await,
            Err(InhibitorError::BatteryTooLow)
        ));
        assert!(matches!(
            inhibitor.acquire(Kind::Full, "ota").await,
            Err(InhibitorError::BatteryTooLow)
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_acquire_allowed_when_capacity_unreadable() {
        let inhibitor = Inhibitor::new(
            NoOpSoftSuspendKind::new(),
            StatusLed::new(Arc::new(NoopLeds)),
            Arc::new(UnreadableBattery),
        );
        let guard = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        assert!(guard.is_active());
        assert!(inhibitor.kernel_sleep_active());
        assert!(matches!(
            inhibitor.acquire(Kind::Sleep, "main-menu").await,
            Err(InhibitorError::BatteryTooLow)
        ));
        assert!(matches!(
            inhibitor.acquire(Kind::Full, "ota").await,
            Err(InhibitorError::BatteryTooLow)
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_release_notifier_runs_once_on_last_drop() {
        let inhibitor = Inhibitor::noop();
        let fired = Arc::new(AtomicU32::new(0));
        let fired_cb = Arc::clone(&fired);
        inhibitor.set_kernel_sleep_release_notifier(Arc::new(move || {
            fired_cb.fetch_add(1, Ordering::SeqCst);
        }));
        let first = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        let last = inhibitor.acquire(Kind::KernelSleep, "test").await.unwrap();
        drop(first);
        assert_eq!(fired.load(Ordering::SeqCst), 0);
        drop(last);
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_blocks_pause_on_noop_until_last_release() {
        let inhibitor = Inhibitor::noop();
        let first = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        let last = inhibitor.acquire(Kind::KernelSleep, "test").await.unwrap();

        assert_eq!(
            inhibitor.pause_soft_suspend_wake_lock().await,
            WakeLockPauseOutcome::BlockedByKernelSleep
        );
        drop(first);
        assert_eq!(
            inhibitor.pause_soft_suspend_wake_lock().await,
            WakeLockPauseOutcome::BlockedByKernelSleep,
            "one remaining holder keeps suppression refused"
        );
        drop(last);
        assert!(matches!(
            inhibitor.pause_soft_suspend_wake_lock().await,
            WakeLockPauseOutcome::Paused(_)
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_wins_when_full_and_kernel_sleep_hold_noop() {
        let inhibitor = inhibitor_with_capacity(50.0);
        let _full = inhibitor.acquire(Kind::Full, "ota").await.unwrap();
        let _kernel = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();

        assert_eq!(
            inhibitor.pause_soft_suspend_wake_lock().await,
            WakeLockPauseOutcome::BlockedByFull
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kernel_sleep_during_noop_suppression_ends_window() {
        let inhibitor = Inhibitor::noop();
        let WakeLockPauseOutcome::Paused(epoch) = inhibitor.pause_soft_suspend_wake_lock().await
        else {
            panic!("NoOp pause must open a suppression window")
        };
        assert!(inhibitor.wake_lock_epoch_is_current(epoch));

        let guard = inhibitor
            .acquire(Kind::KernelSleep, "usb-power")
            .await
            .unwrap();
        assert!(!inhibitor.wake_lock_epoch_is_current(epoch));
        assert_eq!(
            inhibitor.pause_soft_suspend_wake_lock().await,
            WakeLockPauseOutcome::BlockedByKernelSleep
        );

        drop(guard);
        let WakeLockPauseOutcome::Paused(next) = inhibitor.pause_soft_suspend_wake_lock().await
        else {
            panic!("the next pause must open its own window")
        };
        assert_ne!(epoch, next);
    }
}
