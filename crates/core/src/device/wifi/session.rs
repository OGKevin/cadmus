//! WiFi session: named leases over [`LeaseTracker`] plus radio bring-up.

use crate::device::inhibitor::{Inhibitor, InhibitorGuard, Kind, SoftSuspendName};
use crate::device::wifi::{WifiError, WifiManager};
use crate::input::DeviceEvent;
use crate::lease::{Lease, LeaseName, LeaseObserver, LeaseTracker, WeakLeaseTracker};
use crate::settings::WifiMode;
use crate::view::{Event, Hub};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Notify;

/// Default wait for association / DHCP after enabling the radio.
pub const DEFAULT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(60);

/// Errors from [`WifiSession::acquire`].
#[derive(Error, Debug)]
pub enum WifiSessionError {
    /// WiFi mode is [`WifiMode::Off`].
    #[error("WiFi is turned off")]
    ModeOff,

    /// Underlying radio operation failed.
    #[error(transparent)]
    Wifi(#[from] WifiError),

    /// Timed out waiting for the network to come up.
    #[error("timed out waiting for WiFi to come online")]
    Timeout,

    /// Internal lock poisoned.
    #[error("WiFi session lock poisoned")]
    Lock,
}

struct SessionState {
    mode: WifiMode,
    online: bool,
    /// Whether the radio was last successfully enabled (cleared by [`WifiSession::disable_radio`]).
    radio_on: bool,
    /// Hardware target under the radio lock; last writer wins across racing spawns.
    desired_radio_on: bool,
    idle_since: Option<Instant>,
    /// Fired when the last lease is released into idle, so the idle-disable
    /// check can run without waiting for the next poll tick.
    idle_wake: Arc<Notify>,
    hub: Option<Hub>,
    inhibitor: Option<Arc<Inhibitor>>,
    inhibitor_lease: Option<InhibitorGuard>,
}

struct IdleArmer {
    state: Arc<Mutex<SessionState>>,
    tracker: OnceLock<WeakLeaseTracker>,
}

impl IdleArmer {
    fn has_holders(&self) -> bool {
        self.tracker
            .get()
            .is_some_and(|tracker| !tracker.is_empty())
    }
}

fn wants_inhibitor_lease(state: &SessionState, has_holders: bool) -> bool {
    state.radio_on && (state.mode == WifiMode::AlwaysOn || has_holders)
}

/// Drops the SoftSuspend lease once the session no longer needs it.
///
/// Release is synchronous so it can run from [`LeaseObserver`] callbacks, which
/// fire from `Drop`. Acquiring needs the wake-lock confirmation and lives in
/// [`sync_inhibitor_lease`].
fn release_unneeded_inhibitor_lease(state: &mut SessionState, has_holders: bool) {
    if !wants_inhibitor_lease(state, has_holders) {
        state.inhibitor_lease = None;
    }
}

/// Brings the SoftSuspend lease in line with the session state.
///
/// Releases synchronously when the lease is unneeded. When one is needed but
/// missing, acquires it with the state lock released, since confirming the wake
/// lock awaits. The need is re-checked under the lock before the guard is
/// stored, and an unneeded or duplicate guard is dropped outside the lock. A
/// racing release or state change therefore never leaves a stale lease behind.
async fn sync_inhibitor_lease(state: &Mutex<SessionState>, tracker: &LeaseTracker) {
    let inhibitor = {
        let mut locked = state.lock().unwrap_or_else(|e| e.into_inner());
        if !wants_inhibitor_lease(&locked, !tracker.is_empty()) {
            locked.inhibitor_lease = None;
            return;
        }
        match (&locked.inhibitor_lease, &locked.inhibitor) {
            (None, Some(inhibitor)) => Arc::clone(inhibitor),
            _ => return,
        }
    };
    match inhibitor
        .acquire(Kind::SoftSuspend, SoftSuspendName::Wifi)
        .await
    {
        Ok(guard) => {
            let mut locked = state.lock().unwrap_or_else(|e| e.into_inner());
            if locked.inhibitor_lease.is_none()
                && wants_inhibitor_lease(&locked, !tracker.is_empty())
            {
                locked.inhibitor_lease = Some(guard);
            }
        }
        Err(error) => {
            tracing::error!(
                error = %error,
                soft_suspend_lease = %SoftSuspendName::Wifi,
                "failed to acquire soft-suspend lease for WiFi radio"
            );
        }
    }
}

/// Observer callbacks run synchronously (including from `Drop`), so they only
/// release the SoftSuspend lease. Acquisition runs from the async paths via
/// [`sync_inhibitor_lease`]: [`WifiSession::acquire_with_timeout`] covers the
/// first holder, and radio enable, mode, and inhibitor changes cover the rest.
impl LeaseObserver for IdleArmer {
    fn on_first_acquire(&self, name: &LeaseName) {
        tracing::debug!(name = %name, "wifi lease first holder");
        if let Ok(mut state) = self.state.lock() {
            state.idle_since = None;
        }
    }

    fn on_last_release(&self, name: &LeaseName) {
        tracing::debug!(name = %name, "wifi lease last holder released");
        if let Ok(mut state) = self.state.lock() {
            let has_holders = self.has_holders();
            release_unneeded_inhibitor_lease(&mut state, has_holders);
            if !has_holders && state.mode == WifiMode::Auto {
                state.idle_since = Some(Instant::now());
                state.idle_wake.notify_one();
            }
        }
    }
}

/// Coordinates named WiFi leases, radio power, and online waiters.
pub struct WifiSession {
    tracker: LeaseTracker,
    wifi: Arc<dyn WifiManager>,
    state: Arc<Mutex<SessionState>>,
    /// Latest owned radio-reconcile generation; completions must match this to
    /// reach consumers, even if they were queued before invalidation.
    reconcile_generation: AtomicU64,
    /// Wakes [`WifiSession::acquire`] waiters to re-read [`SessionState::online`].
    ///
    /// `notify_waiters` runs after online flips to `true` ([`Self::notify_online`],
    /// enable bookkeeping) and after it flips to `false` while waiters may still
    /// be parked ([`Self::mark_offline_pending`], disable bookkeeping). Waiters
    /// loop until `online` is `true` or their acquire timeout expires; the notify
    /// is not an "online only" signal, it means session connectivity state changed.
    ///
    /// Tokio [`Notify`] replaces the old `std::sync::Condvar`: waiters
    /// `.await` without parking an OS thread, and `notify_waiters` fans
    /// out to every pending acquire. A Condvar still needs a Mutex and
    /// a blocking wait, which does not fit the async lease path.
    online: Arc<Notify>,
    /// Serialises radio transitions.
    ///
    /// Enable and disable can be requested from different tasks (a resume
    /// spawn and a suspend path, say). Without this, a disable can interleave
    /// with an enable and leave the interface up with no `wpa_supplicant`,
    /// after which `is_enabled()` reports true and every lease times out.
    ///
    /// Shared so the *spawned* transition can hold it. A caller-held guard
    /// would be dropped when that caller is cancelled, releasing the lock while
    /// the hardware sequence is still mid-flight.
    radio: Arc<tokio::sync::Mutex<()>>,
    /// Fires as an acquire waiter is about to park on the online notification,
    /// after it has armed [`Notify::notified`] and seen the session offline.
    ///
    /// Test-only: a test can notify only once the waiter has provably taken the
    /// notification path instead of reading a flag that was set earlier.
    #[cfg(test)]
    online_waiter_armed: Arc<Notify>,
}

/// Applies [`SessionState::desired_radio_on`] under the radio lock.
///
/// Bookkeeping runs inside the detached task so a cancelled caller cannot skip
/// `radio_on` / online state updates while the hardware transition still
/// finishes. The desired flag is re-read after acquiring the lock so a quick
/// enable→disable sequence applies the latest intent, not spawn order.
///
/// Returns the state that was actually applied: `true` if the radio was enabled,
/// `false` if it was disabled. Callers use this instead of assuming their request
/// won, because a concurrently recorded intent is what gets applied.
async fn apply_desired_radio_power(session: &WifiSession) -> Result<bool, WifiError> {
    let radio = Arc::clone(&session.radio);
    let state = Arc::clone(&session.state);
    let tracker = session.tracker.clone();
    let wifi = Arc::clone(&session.wifi);
    let online = session.online.clone();
    let task = tokio::spawn(async move {
        let _held = radio.lock().await;
        let desired = state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .desired_radio_on;
        let result = if desired {
            wifi.enable().await
        } else {
            wifi.disable().await
        };
        if result.is_ok() {
            if desired {
                finish_enable_bookkeeping(&state, &tracker, &wifi, &online).await;
            } else {
                finish_disable_bookkeeping(&state, &tracker, &online);
            }
        }
        result.map(|()| desired)
    });
    match task.await {
        Ok(result) => result,
        Err(join) => {
            tracing::error!(error = %join, "wifi radio transition task panicked");
            Err(WifiError::Ioctl(join.to_string()))
        }
    }
}

/// Session bookkeeping after a successful radio enable.
///
/// When the manager already reports an association, sets `online` and wakes
/// [`WifiSession::acquire`] loops awaiting [`Notify::notified`].
async fn finish_enable_bookkeeping(
    state: &Arc<Mutex<SessionState>>,
    tracker: &LeaseTracker,
    wifi: &Arc<dyn WifiManager>,
    online: &Arc<Notify>,
) {
    {
        let mut locked = state.lock().unwrap_or_else(|e| e.into_inner());
        locked.radio_on = true;
    }
    sync_inhibitor_lease(state, tracker).await;
    if wifi.is_enabled().await && matches!(wifi.network_info().await, Ok(Some(_))) {
        {
            let mut locked = state.lock().unwrap_or_else(|e| e.into_inner());
            locked.online = true;
            if locked.mode == WifiMode::Auto && tracker.is_empty() {
                locked.idle_since = Some(Instant::now());
            } else {
                locked.idle_since = None;
            }
        }
        online.notify_waiters();
    }
}

fn finish_disable_bookkeeping(
    state: &Arc<Mutex<SessionState>>,
    tracker: &LeaseTracker,
    online: &Arc<Notify>,
) {
    {
        let mut locked = state.lock().unwrap_or_else(|e| e.into_inner());
        locked.radio_on = false;
        release_unneeded_inhibitor_lease(&mut locked, !tracker.is_empty());
        locked.online = false;
        locked.idle_since = None;
    }
    online.notify_waiters();
}

/// Fallback manager when the device cannot provide WiFi.
struct UnavailableWifi;

#[async_trait::async_trait]
impl WifiManager for UnavailableWifi {
    async fn enable(&self) -> Result<(), WifiError> {
        Err(WifiError::Disabled)
    }

    async fn disable(&self) -> Result<(), WifiError> {
        Ok(())
    }

    async fn is_enabled(&self) -> bool {
        false
    }

    async fn network_info(&self) -> Result<Option<crate::device::wifi::NetworkInfo>, WifiError> {
        Err(WifiError::Disabled)
    }
}

impl WifiSession {
    /// Creates a session that cannot enable WiFi (device has no manager).
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(fields(mode = %mode), level = tracing::Level::TRACE)
    )]
    pub fn unavailable(mode: WifiMode) -> Arc<Self> {
        tracing::debug!(mode = %mode, "creating unavailable wifi session");
        Self::new(Arc::new(UnavailableWifi), mode)
    }

    /// Creates a session wrapping `wifi`, starting in `mode`.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(wifi), fields(mode = %mode), level = tracing::Level::TRACE)
    )]
    pub fn new(wifi: Arc<dyn WifiManager>, mode: WifiMode) -> Arc<Self> {
        tracing::debug!(mode = %mode, "creating wifi session");
        let state = Arc::new(Mutex::new(SessionState {
            mode,
            online: false,
            radio_on: false,
            desired_radio_on: mode.wants_radio_at_rest(),
            idle_since: None,
            idle_wake: Arc::new(Notify::new()),
            hub: None,
            inhibitor: None,
            inhibitor_lease: None,
        }));
        let observer = Arc::new(IdleArmer {
            state: Arc::clone(&state),
            tracker: OnceLock::new(),
        });
        let tracker = LeaseTracker::with_observer(observer.clone());
        observer
            .tracker
            .set(tracker.downgrade())
            .expect("wifi IdleArmer tracker already set");
        Arc::new(Self {
            tracker,
            wifi,
            state,
            online: Arc::new(Notify::new()),
            radio: Arc::new(tokio::sync::Mutex::new(())),
            #[cfg(test)]
            online_waiter_armed: Arc::new(Notify::new()),
            reconcile_generation: AtomicU64::new(0),
        })
    }

    /// Advances the radio-reconcile generation, invalidating a stale job even
    /// when its completion has already been queued.
    pub fn next_reconcile_generation(&self) -> u64 {
        self.reconcile_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether a tagged radio completion still carries the latest intent.
    #[cfg(any(feature = "kobo", docsrs))]
    pub(crate) fn is_current_reconcile_generation(&self, generation: u64) -> bool {
        self.reconcile_generation.load(Ordering::SeqCst) == generation
    }

    /// Handle that fires when the last lease is released into idle, so the
    /// Kobo idle poller can check without waiting for the next tick.
    ///
    /// Returns the shared [`Notify`] rather than a future so a repeating poller
    /// can re-arm it each pass; [`Notify::notified`] borrows, and a resolved
    /// future cannot be reused.
    #[cfg(feature = "kobo")]
    pub(crate) fn idle_wake_notify(&self) -> Arc<Notify> {
        Arc::clone(
            &self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .idle_wake,
        )
    }

    /// Stores the app event hub for emitting device events from lease paths.
    pub fn set_hub(&self, hub: Hub) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).hub = Some(hub);
    }

    /// Links the inhibitor so AlwaysOn or WiFi holders keep SoftSuspend armed.
    pub async fn set_inhibitor(&self, inhibitor: Arc<Inhibitor>) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .inhibitor = Some(inhibitor);
        sync_inhibitor_lease(&self.state, &self.tracker).await;
    }

    /// Records the radio state the session should settle on.
    ///
    /// Call this before handing the transition to a detached task, so the
    /// recorded intent follows call order rather than task start order.
    /// [`apply_desired_radio_power`] re-reads the flag under the radio lock, so
    /// a later call wins even if an earlier transition is still in flight.
    pub fn set_desired_radio_on(&self, desired: bool) {
        let mut locked = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if locked.desired_radio_on != desired {
            tracing::debug!(desired, "recorded desired wifi radio state");
        }
        locked.desired_radio_on = desired;
    }

    /// Updates the configured WiFi mode (from settings).
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(mode = %mode), level = tracing::Level::TRACE)
    )]
    pub async fn set_mode(&self, mode: WifiMode) {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let previous = state.mode;
            state.mode = mode;
            state.desired_radio_on =
                mode.wants_radio_at_rest() || (mode != WifiMode::Off && !self.tracker.is_empty());
            if mode != WifiMode::Auto {
                state.idle_since = None;
            } else if self.tracker.is_empty() && state.online {
                state.idle_since = Some(Instant::now());
            }
            tracing::debug!(
                previous = %previous,
                mode = %mode,
                online = state.online,
                holders = self.tracker.len(),
                "wifi mode updated"
            );
        }
        sync_inhibitor_lease(&self.state, &self.tracker).await;
    }

    /// Returns the current mode snapshot.
    pub fn mode(&self) -> WifiMode {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).mode
    }

    /// Returns whether the session believes the network is up.
    pub fn is_online(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).online
    }

    /// Called when DHCP / association reports the network is up.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn notify_online(&self) {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.online = true;
            if state.mode == WifiMode::Auto && self.tracker.is_empty() {
                state.idle_since = Some(Instant::now());
            } else {
                state.idle_since = None;
            }
            tracing::info!(
                mode = %state.mode,
                holders = self.tracker.len(),
                idle = state.idle_since.is_some(),
                "wifi session online"
            );
        }
        self.online.notify_waiters();
    }

    /// Marks the session offline without clearing the idle timer (pending disable).
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn mark_offline_pending(&self) {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.online = false;
            tracing::info!(
                mode = %state.mode,
                holders = self.tracker.len(),
                "wifi session marked offline pending disable"
            );
        }
        self.online.notify_waiters();
    }

    /// Marks the session offline (after disable / suspend).
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn notify_offline(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.online = false;
        state.idle_since = None;
        tracing::info!(
            mode = %state.mode,
            holders = self.tracker.len(),
            "wifi session offline"
        );
    }

    /// Returns named holders currently leasing WiFi.
    pub fn holders(&self) -> Vec<LeaseName> {
        self.tracker.holders()
    }

    /// Returns whether any lease is held.
    pub fn has_holders(&self) -> bool {
        !self.tracker.is_empty()
    }

    /// Whether the radio is up, according to this session's own bookkeeping.
    ///
    /// Read without touching the device, so it is safe from the synchronous
    /// event handlers. Use [`WifiManager::is_enabled`] when a fresh probe of the
    /// kernel module and interface is required.
    pub fn is_radio_on(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .radio_on
    }

    /// Instant when idle started after the last Auto-mode lease dropped.
    pub fn idle_since(&self) -> Option<Instant> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .idle_since
    }

    /// Clears the idle deadline (e.g. after disabling or leaving Auto).
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), level = tracing::Level::TRACE)
    )]
    pub fn clear_idle(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let had_idle = state.idle_since.take().is_some();
        if had_idle {
            tracing::debug!(mode = %state.mode, "wifi idle deadline cleared");
        }
    }

    /// Acquires a named lease with [`DEFAULT_ACQUIRE_TIMEOUT`].
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(
            skip(self, name),
            fields(name = tracing::field::Empty),
            err,
            level = tracing::Level::TRACE,
        )
    )]
    pub async fn acquire(&self, name: impl Into<LeaseName>) -> Result<WifiLease, WifiSessionError> {
        let name = name.into();
        #[cfg(feature = "tracing")]
        tracing::Span::current().record("name", tracing::field::display(&name));
        self.acquire_with_timeout(name, DEFAULT_ACQUIRE_TIMEOUT)
            .await
    }

    /// Acquires a named lease, enabling WiFi and waiting until online if needed.
    ///
    /// When the wait times out, the association is queried once more before
    /// failing, so a missed online signal does not fail a connected lease.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(
            skip(self, name),
            fields(
                name = tracing::field::Empty,
                mode = tracing::field::Empty,
                already_online = tracing::field::Empty,
            ),
            err,
            level = tracing::Level::TRACE,
        )
    )]
    pub async fn acquire_with_timeout(
        &self,
        name: impl Into<LeaseName>,
        timeout: Duration,
    ) -> Result<WifiLease, WifiSessionError> {
        let name = name.into();
        let mode = self.mode();
        #[cfg(feature = "tracing")]
        {
            tracing::Span::current().record("name", tracing::field::display(&name));
            tracing::Span::current().record("mode", tracing::field::display(&mode));
        }

        if mode == WifiMode::Off {
            tracing::debug!(name = %name, "wifi acquire rejected: mode off");
            return Err(WifiSessionError::ModeOff);
        }

        tracing::debug!(
            name = %name,
            mode = %mode,
            timeout_secs = timeout.as_secs_f32(),
            "wifi lease acquire started"
        );

        let inner = self.tracker.acquire(name.clone());
        sync_inhibitor_lease(&self.state, &self.tracker).await;

        if self.is_online() {
            #[cfg(feature = "tracing")]
            tracing::Span::current().record("already_online", true);
            tracing::debug!(name = %name, "wifi lease acquired while online");
            return Ok(WifiLease { inner: Some(inner) });
        }

        #[cfg(feature = "tracing")]
        tracing::Span::current().record("already_online", false);

        {
            let mut locked = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if locked.mode != WifiMode::Off {
                locked.desired_radio_on = true;
            }
        }
        let applied_on = if !self.is_radio_on() {
            tracing::info!(name = %name, "enabling wifi radio for lease");
            match apply_desired_radio_power(self).await {
                Ok(applied_on) => applied_on,
                Err(error) => {
                    tracing::error!(name = %name, error = %error, "failed to enable wifi radio");
                    return Err(error.into());
                }
            }
        } else {
            true
        };

        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .radio_on = applied_on;
        sync_inhibitor_lease(&self.state, &self.tracker).await;

        if self.mark_online_if_associated().await {
            tracing::debug!(name = %name, "wifi lease acquired; already associated");
            return Ok(WifiLease { inner: Some(inner) });
        }

        let deadline = Instant::now() + timeout;
        loop {
            let notified = self.online.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self
                .state
                .lock()
                .map_err(|_| WifiSessionError::Lock)?
                .online
            {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            #[cfg(test)]
            self.online_waiter_armed.notify_one();
            let timed_out =
                remaining.is_zero() || tokio::time::timeout(remaining, notified).await.is_err();
            let online = self
                .state
                .lock()
                .map_err(|_| WifiSessionError::Lock)?
                .online;
            if timed_out && !online {
                if self.mark_online_if_associated().await {
                    tracing::warn!(
                        name = %name,
                        timeout_secs = timeout.as_secs_f32(),
                        "wifi associated at lease timeout without an online signal"
                    );
                    break;
                }
                if self.is_online() {
                    tracing::debug!(name = %name, "wifi came online during the timeout re-query");
                    break;
                }
                tracing::warn!(
                    name = %name,
                    timeout_secs = timeout.as_secs_f32(),
                    "timed out waiting for wifi online"
                );
                drop(inner);
                return Err(WifiSessionError::Timeout);
            }
        }

        tracing::debug!(name = %name, "wifi lease acquired after wait");
        Ok(WifiLease { inner: Some(inner) })
    }

    /// Queries [`WifiManager::network_info`] and, when it reports an
    /// association, marks the session online and emits
    /// [`DeviceEvent::NetUp`] so the lifecycle records connectivity too.
    ///
    /// Returns whether an association was found.
    async fn mark_online_if_associated(&self) -> bool {
        if !matches!(self.wifi.network_info().await, Ok(Some(_))) {
            return false;
        }
        self.notify_online();
        if let Some(hub) = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hub
            .as_ref()
        {
            hub.send((Event::Device(DeviceEvent::NetUp)).into()).ok();
        }
        true
    }

    /// Enables the radio without taking a lease (AlwaysOn / resume).
    ///
    /// Returns `Ok(true)` when the radio is enabled and
    /// [`WifiManager::network_info`] already reports an association (so the
    /// caller can emit [`crate::input::DeviceEvent::NetUp`] without waiting for
    /// a dhcpcd signal).
    ///
    /// Records `true` as the desired state before applying it. A detached caller
    /// that can race another transition must record the intent itself and call
    /// [`Self::apply_radio`] instead, or a late task start would clobber a newer
    /// intent.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), err, level = tracing::Level::TRACE)
    )]
    pub async fn enable_radio(&self) -> Result<bool, WifiError> {
        tracing::info!("enabling wifi radio");
        self.set_desired_radio_on(true);
        let enabled = apply_desired_radio_power(self).await;
        match enabled {
            Ok(_) => {
                let connected = self.wifi.is_enabled().await
                    && matches!(self.wifi.network_info().await, Ok(Some(_)));
                tracing::debug!(connected, "wifi radio enabled");
                Ok(connected)
            }
            Err(error) => {
                tracing::error!(error = %error, "failed to enable wifi radio");
                Err(error)
            }
        }
    }

    /// Applies the recorded radio intent without recording a new one.
    ///
    /// Detached transitions call this after their caller records the intent, so
    /// a task that starts late applies the latest intent instead of overwriting
    /// it. Returns whether the radio is enabled and associated, matching
    /// [`Self::enable_radio`].
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), err, level = tracing::Level::TRACE)
    )]
    pub async fn apply_radio(&self) -> Result<bool, WifiError> {
        apply_desired_radio_power(self).await?;
        Ok(self.wifi.is_enabled().await && matches!(self.wifi.network_info().await, Ok(Some(_))))
    }

    /// Disables the radio and marks the session offline.
    ///
    /// Records `false` as the desired state before applying it. A detached
    /// caller that can race another transition must record the intent itself and
    /// call [`Self::apply_radio`] instead, so a late task start cannot clobber a
    /// newer intent.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), err, level = tracing::Level::TRACE)
    )]
    pub async fn disable_radio(&self) -> Result<(), WifiError> {
        tracing::info!("disabling wifi radio");
        self.set_desired_radio_on(false);
        let result = apply_desired_radio_power(self).await.map(|_| ());
        if let Err(error) = &result {
            tracing::error!(error = %error, "failed to disable wifi radio");
        } else {
            tracing::debug!("wifi radio disabled");
        }
        result
    }

    /// Returns the underlying manager (tests / direct queries).
    pub fn wifi_manager(&self) -> &Arc<dyn WifiManager> {
        &self.wifi
    }
}

/// RAII guard that keeps a WiFi lease (and thus the radio demand) alive.
#[must_use = "WiFi lease is released immediately if unused"]
#[derive(Debug)]
pub struct WifiLease {
    inner: Option<Lease>,
}

impl Drop for WifiLease {
    fn drop(&mut self) {
        self.inner.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::inhibitor::Inhibitor;
    use crate::device::soft_suspend::SoftSuspendBackend as _;
    use crate::device::test_device::TestWifiManager;
    use std::thread;

    fn session(mode: WifiMode) -> (Arc<WifiSession>, Arc<TestWifiManager>) {
        let wifi = Arc::new(TestWifiManager::new());
        let session = WifiSession::new(wifi.clone(), mode);
        (session, wifi)
    }

    /// Polls `condition` until it holds, returning `false` once `budget` runs
    /// out. Callers assert on the result, so a regression fails with the
    /// assertion's own message rather than hanging the test.
    async fn wait_for(budget: Duration, mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + budget;
        loop {
            if condition() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn set_mode_records_the_radio_intent_it_implies() {
        for (mode, expected) in [
            (WifiMode::AlwaysOn, true),
            (WifiMode::Auto, false),
            (WifiMode::Off, false),
        ] {
            let (session, _wifi) = session(mode);
            session.set_mode(mode).await;
            let recorded = session
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .desired_radio_on;
            assert_eq!(recorded, expected, "mode {mode:?}");
        }
    }

    #[test]
    fn later_intent_wins_regardless_of_transition_order() {
        let (session, _wifi) = session(WifiMode::AlwaysOn);
        session.set_desired_radio_on(true);
        session.set_desired_radio_on(false);
        let recorded = session
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .desired_radio_on;
        assert!(!recorded, "a disable recorded after an enable must win");
    }

    /// A manager whose `enable` blocks until released, so a test can record a
    /// newer intent while an older transition is still mid-flight.
    ///
    /// `entered` fires once `enable` holds the radio lock and is parked on
    /// `gate`, so a test can act on a provably started transition.
    struct BlockingEnableWifi {
        entered: tokio::sync::Notify,
        gate: tokio::sync::Notify,
        enabled: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl WifiManager for BlockingEnableWifi {
        async fn enable(&self) -> Result<(), WifiError> {
            self.entered.notify_one();
            self.gate.notified().await;
            self.enabled
                .store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        async fn disable(&self) -> Result<(), WifiError> {
            self.enabled
                .store(false, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        async fn is_enabled(&self) -> bool {
            self.enabled.load(std::sync::atomic::Ordering::SeqCst)
        }

        async fn network_info(
            &self,
        ) -> Result<Option<crate::device::wifi::NetworkInfo>, WifiError> {
            Ok(None)
        }
    }

    /// A detached transition that starts late must apply the latest intent, not
    /// the one its task was spawned with.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_late_transition_applies_the_latest_intent() {
        let wifi = Arc::new(BlockingEnableWifi {
            entered: tokio::sync::Notify::new(),
            gate: tokio::sync::Notify::new(),
            enabled: std::sync::atomic::AtomicBool::new(false),
        });
        let session = WifiSession::new(wifi.clone(), WifiMode::AlwaysOn);
        session.set_desired_radio_on(true);

        let first = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.apply_radio().await })
        };
        tokio::time::timeout(Duration::from_secs(5), wifi.entered.notified())
            .await
            .expect("the first transition must be mid-enable before the intent changes");

        session.set_desired_radio_on(false);
        let second = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.apply_radio().await })
        };
        wifi.gate.notify_one();

        tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("the first transition must finish")
            .expect("the first transition task must not panic")
            .expect("the first transition must apply");
        tokio::time::timeout(Duration::from_secs(5), second)
            .await
            .expect("the second transition must finish")
            .expect("the second transition task must not panic")
            .expect("the second transition must apply");

        assert!(
            !session.is_radio_on() && !wifi.is_enabled().await,
            "the latest recorded intent (off) must win over the enqueued enable"
        );
    }

    /// Ordered record of the transitions a fake executed, so a test can prove
    /// that one finished before the other started.
    #[derive(Default)]
    struct TransitionLog(std::sync::Mutex<Vec<&'static str>>);

    impl TransitionLog {
        fn record(&self, transition: &'static str) {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(transition);
        }

        fn entries(&self) -> Vec<&'static str> {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
        }
    }

    /// A manager that finishes `enable` only after `gate` is signalled, so a
    /// test can drop the caller while the sequence is still in flight.
    ///
    /// `entered` fires once `enable` holds the radio lock and is parked on
    /// `gate`, so a test can act on a provably started sequence.
    struct SlowWifi {
        finished: std::sync::Arc<std::sync::atomic::AtomicBool>,
        entered: tokio::sync::Notify,
        gate: tokio::sync::Notify,
        log: std::sync::Arc<TransitionLog>,
    }

    #[async_trait::async_trait]
    impl WifiManager for SlowWifi {
        async fn enable(&self) -> Result<(), WifiError> {
            self.entered.notify_one();
            self.gate.notified().await;
            self.finished
                .store(true, std::sync::atomic::Ordering::SeqCst);
            self.log.record("enable");
            Ok(())
        }

        async fn disable(&self) -> Result<(), WifiError> {
            self.log.record("disable");
            Ok(())
        }

        async fn is_enabled(&self) -> bool {
            self.finished.load(std::sync::atomic::Ordering::SeqCst)
        }

        async fn network_info(
            &self,
        ) -> Result<Option<crate::device::wifi::NetworkInfo>, WifiError> {
            Ok(None)
        }
    }

    /// Slow disable used to test bookkeeping when the caller is cancelled.
    ///
    /// `entered` fires once `disable` holds the radio lock and is parked on
    /// `gate`, so a test can drop the caller while the disable is in flight.
    struct SlowDisableWifi {
        entered: tokio::sync::Notify,
        gate: tokio::sync::Notify,
        enabled: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl WifiManager for SlowDisableWifi {
        async fn enable(&self) -> Result<(), WifiError> {
            self.enabled
                .store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        async fn disable(&self) -> Result<(), WifiError> {
            self.entered.notify_one();
            self.gate.notified().await;
            self.enabled
                .store(false, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        async fn is_enabled(&self) -> bool {
            self.enabled.load(std::sync::atomic::Ordering::SeqCst)
        }

        async fn network_info(
            &self,
        ) -> Result<Option<crate::device::wifi::NetworkInfo>, WifiError> {
            Ok(None)
        }
    }

    /// A cancelled disable caller must still clear online/radio bookkeeping once
    /// the detached hardware transition finishes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancelled_disable_still_updates_session_state() {
        let wifi = Arc::new(SlowDisableWifi {
            entered: tokio::sync::Notify::new(),
            gate: tokio::sync::Notify::new(),
            enabled: std::sync::atomic::AtomicBool::new(true),
        });
        let session = WifiSession::new(wifi.clone(), WifiMode::AlwaysOn);
        session.enable_radio().await.expect("enable radio");
        session.notify_online();
        assert!(session.is_online());
        assert!(session.is_radio_on());

        let caller = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.disable_radio().await })
        };
        tokio::time::timeout(Duration::from_secs(5), wifi.entered.notified())
            .await
            .expect("the disable must reach the hardware transition before it is cancelled");
        caller.abort();
        let _ = caller.await;
        wifi.gate.notify_one();

        assert!(
            wait_for(Duration::from_secs(5), || !session.is_online()
                && !session.is_radio_on())
            .await,
            "session state must reflect a completed disable after caller cancellation"
        );
    }

    /// A dropped caller must detach the enable sequence, not abort it halfway.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dropping_the_caller_does_not_abort_the_enable_sequence() {
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let wifi = Arc::new(SlowWifi {
            finished: std::sync::Arc::clone(&finished),
            entered: tokio::sync::Notify::new(),
            gate: tokio::sync::Notify::new(),
            log: std::sync::Arc::new(TransitionLog::default()),
        });
        let session = WifiSession::new(wifi.clone(), WifiMode::AlwaysOn);

        let caller = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.enable_radio().await })
        };
        tokio::time::timeout(Duration::from_secs(5), wifi.entered.notified())
            .await
            .expect("the enable sequence must reach the hardware transition before it is dropped");
        caller.abort();
        let _ = caller.await;

        wifi.gate.notify_one();
        assert!(
            wait_for(Duration::from_secs(5), || session.is_radio_on()).await,
            "the detached enable sequence must finish its bookkeeping after its caller is dropped"
        );
        assert!(
            finished.load(std::sync::atomic::Ordering::SeqCst),
            "the enable must complete even though its caller was dropped"
        );
    }

    /// A caller-held lock would be released when that caller is dropped, letting
    /// a disable interleave with an enable that is still mid-sequence. The lock
    /// must belong to the sequence, not the caller.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dropped_caller_does_not_release_the_transition_lock() {
        use std::sync::atomic::AtomicBool;

        let finished = Arc::new(AtomicBool::new(false));
        let log = Arc::new(TransitionLog::default());
        let wifi = Arc::new(SlowWifi {
            finished: Arc::clone(&finished),
            entered: tokio::sync::Notify::new(),
            gate: tokio::sync::Notify::new(),
            log: Arc::clone(&log),
        });
        let session = WifiSession::new(wifi.clone(), WifiMode::AlwaysOn);

        let caller = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.enable_radio().await })
        };
        tokio::time::timeout(Duration::from_secs(5), wifi.entered.notified())
            .await
            .expect("the enable must hold the radio lock before its caller is dropped");
        caller.abort();
        let _ = caller.await;

        assert!(
            session.radio.try_lock().is_err(),
            "the detached enable must keep the radio lock after its caller is dropped"
        );

        let disable = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.disable_radio().await })
        };
        wifi.gate.notify_one();
        tokio::time::timeout(Duration::from_secs(5), disable)
            .await
            .expect("disable must finish once the enable sequence completes")
            .expect("the disable task must not panic")
            .expect("disable radio");
        assert_eq!(
            log.entries(),
            vec!["enable", "disable"],
            "the enable sequence must hold the radio lock until it finishes"
        );
    }

    /// Enable and disable are serialised, so they cannot interleave.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn enable_and_disable_are_serialised() {
        let (session, wifi) = session(WifiMode::AlwaysOn);
        let (up, down) = tokio::join!(session.enable_radio(), session.disable_radio());
        assert!(up.is_ok() && down.is_ok());
        assert_eq!(
            wifi.enable_call_count() + wifi.disable_call_count(),
            2,
            "both transitions must run, one after the other"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn off_rejects_acquire() {
        let (session, _) = session(WifiMode::Off);
        let err = session.acquire("x").await.unwrap_err();
        assert!(matches!(err, WifiSessionError::ModeOff));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acquire_when_already_online() {
        let (session, _) = session(WifiMode::Auto);
        session.notify_online();
        let lease = session.acquire("a").await.unwrap();
        assert!(session.has_holders());
        drop(lease);
        assert!(!session.has_holders());
        assert!(session.idle_since().is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_holders_idle_only_after_last() {
        let (session, _) = session(WifiMode::Auto);
        session.notify_online();
        let a = session.acquire("a").await.unwrap();
        let b = session.acquire("b").await.unwrap();
        drop(a);
        assert!(session.idle_since().is_none());
        drop(b);
        assert!(session.idle_since().is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn always_on_does_not_arm_idle() {
        let (session, _) = session(WifiMode::AlwaysOn);
        session.notify_online();
        let lease = session.acquire("a").await.unwrap();
        drop(lease);
        assert!(session.idle_since().is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn set_mode_auto_keeps_radio_intent_while_a_lease_is_held() {
        let (session, _wifi) = session(WifiMode::AlwaysOn);
        session.notify_online();
        let lease = session.acquire("hold").await.unwrap();
        assert!(session.has_holders());

        session.set_mode(WifiMode::Auto).await;
        let recorded = session
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .desired_radio_on;
        assert!(
            recorded,
            "a held lease must keep the radio intent on in Auto mode"
        );

        drop(lease);
        session.set_mode(WifiMode::Auto).await;
        let recorded = session
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .desired_radio_on;
        assert!(!recorded, "Auto with no holders must drop the radio intent");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn notify_online_unblocks_waiter() {
        let (session, wifi) = session(WifiMode::Auto);
        wifi.set_network_info(Ok(None));

        let waiter = {
            let session = Arc::clone(&session);
            tokio::spawn(async move {
                session
                    .acquire_with_timeout("wait", Duration::from_secs(30))
                    .await
            })
        };
        tokio::time::timeout(
            Duration::from_secs(5),
            session.online_waiter_armed.notified(),
        )
        .await
        .expect("the waiter must arm the online notification before it is notified");

        session.notify_online();

        let lease = tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("notify_online must wake the parked waiter, not a later flag read")
            .expect("acquire task must not panic")
            .expect("notify_online must grant the waiting lease");
        drop(lease);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acquire_enables_radio_when_disabled() {
        let (session, wifi) = session(WifiMode::Auto);
        assert!(!wifi.is_enabled().await);
        let (enabled_tx, enabled_rx) = tokio::sync::oneshot::channel();
        wifi.set_on_enable(move || {
            enabled_tx.send(()).expect("enable signal receiver");
        });

        let waiter = {
            let session = Arc::clone(&session);
            tokio::spawn(async move {
                session
                    .acquire_with_timeout("en", Duration::from_secs(30))
                    .await
            })
        };
        tokio::time::timeout(Duration::from_secs(5), enabled_rx)
            .await
            .expect("acquire must enable the radio")
            .expect("enable signal");
        assert!(
            wifi.is_enabled().await,
            "acquire must enable the radio before waiting for the network"
        );

        session.notify_online();

        let lease = waiter
            .await
            .expect("acquire task must not panic")
            .expect("acquire must succeed once the network is online");
        drop(lease);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acquire_timeout_releases_lease_without_deadlock() {
        let (session, wifi) = session(WifiMode::Auto);
        wifi.set_network_info(Ok(None));
        let err = session
            .acquire_with_timeout("t", Duration::from_millis(100))
            .await
            .unwrap_err();
        assert!(matches!(err, WifiSessionError::Timeout));
        assert!(!session.has_holders());
        assert!(session.idle_since().is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn enable_radio_reports_connected_when_associated() {
        let (session, wifi) = session(WifiMode::AlwaysOn);
        wifi.set_network_info(Ok(Some(crate::device::wifi::NetworkInfo {
            ip: "192.168.1.1".parse().unwrap(),
            essid: crate::device::wifi::Essid::new("test"),
        })));
        assert!(session.enable_radio().await.unwrap());
        assert!(session.is_online());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acquire_skips_wait_when_already_associated() {
        let (session, wifi) = session(WifiMode::Auto);
        wifi.set_network_info(Ok(Some(crate::device::wifi::NetworkInfo {
            ip: "192.168.1.1".parse().unwrap(),
            essid: crate::device::wifi::Essid::new("test"),
        })));
        let lease = session
            .acquire_with_timeout("fast", Duration::from_millis(50))
            .await
            .unwrap();
        assert!(session.is_online());
        drop(lease);
    }

    /// Reports no association on the first query and an association after,
    /// like dhcpcd before and after the `[CURRENT]` network flag appears.
    ///
    /// `is_enabled` reports `false` so radio-enable bookkeeping skips its own
    /// query and the first query is the one [`WifiSession::acquire_with_timeout`]
    /// makes before waiting.
    struct LateAssociationWifi {
        network_info_calls: std::sync::atomic::AtomicU32,
    }

    #[async_trait::async_trait]
    impl WifiManager for LateAssociationWifi {
        async fn enable(&self) -> Result<(), WifiError> {
            Ok(())
        }

        async fn disable(&self) -> Result<(), WifiError> {
            Ok(())
        }

        async fn is_enabled(&self) -> bool {
            false
        }

        async fn network_info(
            &self,
        ) -> Result<Option<crate::device::wifi::NetworkInfo>, WifiError> {
            let call = self
                .network_info_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok((call > 0).then(|| crate::device::wifi::NetworkInfo {
                ip: "192.168.1.128".parse().unwrap(),
                essid: crate::device::wifi::Essid::new("test"),
            }))
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acquire_requeries_association_when_online_signal_never_arrives() {
        let session = WifiSession::new(
            Arc::new(LateAssociationWifi {
                network_info_calls: std::sync::atomic::AtomicU32::new(0),
            }),
            WifiMode::Auto,
        );
        let timeout = Duration::from_millis(50);
        let started = Instant::now();

        let lease = session
            .acquire_with_timeout("late", timeout)
            .await
            .expect("association found at timeout must grant the lease");

        assert!(
            started.elapsed() >= timeout,
            "lease must wait out the timeout"
        );
        assert!(session.is_online());
        drop(lease);
    }

    /// Reports no association, and holds every query after the first until
    /// released, so a test can deliver `notify_online` while the timeout
    /// re-query is still pending.
    ///
    /// `is_enabled` reports `false` for the same reason as
    /// [`LateAssociationWifi`].
    struct PendingFinalQueryWifi {
        network_info_calls: std::sync::atomic::AtomicU32,
        final_query_started: tokio::sync::Notify,
        release_final_query: tokio::sync::Notify,
    }

    #[async_trait::async_trait]
    impl WifiManager for PendingFinalQueryWifi {
        async fn enable(&self) -> Result<(), WifiError> {
            Ok(())
        }

        async fn disable(&self) -> Result<(), WifiError> {
            Ok(())
        }

        async fn is_enabled(&self) -> bool {
            false
        }

        async fn network_info(
            &self,
        ) -> Result<Option<crate::device::wifi::NetworkInfo>, WifiError> {
            let call = self
                .network_info_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if call > 0 {
                self.final_query_started.notify_one();
                self.release_final_query.notified().await;
            }
            Ok(None)
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acquire_observes_online_signal_during_final_query() {
        let wifi = Arc::new(PendingFinalQueryWifi {
            network_info_calls: std::sync::atomic::AtomicU32::new(0),
            final_query_started: tokio::sync::Notify::new(),
            release_final_query: tokio::sync::Notify::new(),
        });
        let session = WifiSession::new(wifi.clone(), WifiMode::Auto);
        let acquire = {
            let session = Arc::clone(&session);
            tokio::spawn(async move {
                session
                    .acquire_with_timeout("racing", Duration::from_millis(50))
                    .await
            })
        };

        tokio::time::timeout(Duration::from_secs(5), wifi.final_query_started.notified())
            .await
            .expect("timeout re-query must start");
        session.notify_online();
        wifi.release_final_query.notify_one();

        let lease = acquire
            .await
            .expect("acquire task must not panic")
            .expect("online signal during the final query must grant the lease");
        assert!(session.is_online());
        drop(lease);
    }

    fn soft_suspend_inhibitor() -> Arc<Inhibitor> {
        Inhibitor::noop()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn always_on_holds_soft_suspend_only_while_radio_on() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::Auto);
        session.set_inhibitor(Arc::clone(&soft)).await;
        assert!(soft.is_empty());

        session.set_mode(WifiMode::AlwaysOn).await;
        assert!(
            soft.is_empty(),
            "AlwaysOn without radio must not pin soft-suspend"
        );

        session.enable_radio().await.unwrap();
        assert!(!soft.is_empty());

        session.disable_radio().await.unwrap();
        assert!(
            soft.is_empty(),
            "disable_radio must drop soft-suspend wifi lease"
        );

        session.set_mode(WifiMode::Off).await;
        assert!(soft.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn entering_always_on_with_radio_up_acquires_soft_suspend() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::Auto);
        session.set_inhibitor(Arc::clone(&soft)).await;
        session.enable_radio().await.unwrap();
        assert!(
            soft.is_empty(),
            "Auto without holders must not pin soft-suspend"
        );

        session.set_mode(WifiMode::AlwaysOn).await;
        assert!(
            !soft.is_empty(),
            "set_mode must acquire the soft-suspend lease once AlwaysOn applies"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn linking_inhibitor_with_radio_up_acquires_soft_suspend() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::AlwaysOn);
        session.enable_radio().await.unwrap();
        assert!(soft.is_empty());

        session.set_inhibitor(Arc::clone(&soft)).await;
        assert!(
            !soft.is_empty(),
            "set_inhibitor must acquire the soft-suspend lease when the radio is already up"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn always_on_keeps_soft_suspend_after_last_wifi_holder() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::AlwaysOn);
        session.set_inhibitor(Arc::clone(&soft)).await;
        session.enable_radio().await.unwrap();
        session.notify_online();
        assert!(!soft.is_empty());

        let lease = session.acquire("a").await.unwrap();
        drop(lease);
        assert!(!soft.is_empty());
        assert!(!session.has_holders());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn leaving_always_on_keeps_soft_suspend_while_holders_remain() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::AlwaysOn);
        session.set_inhibitor(Arc::clone(&soft)).await;
        session.enable_radio().await.unwrap();
        session.notify_online();
        let lease = session.acquire("a").await.unwrap();

        session.set_mode(WifiMode::Auto).await;
        assert!(!soft.is_empty());

        drop(lease);
        assert!(soft.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn disable_radio_drops_always_on_soft_suspend_lease() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::AlwaysOn);
        session.set_inhibitor(Arc::clone(&soft)).await;
        session.enable_radio().await.unwrap();
        assert!(!soft.is_empty());

        session.disable_radio().await.unwrap();
        assert!(soft.is_empty());
        assert_eq!(session.mode(), WifiMode::AlwaysOn);

        session.enable_radio().await.unwrap();
        assert!(!soft.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn auto_holder_pins_soft_suspend_while_radio_on() {
        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::Auto);
        session.set_inhibitor(Arc::clone(&soft)).await;
        session.enable_radio().await.unwrap();
        session.notify_online();

        let lease = session.acquire("ntp").await.unwrap();
        assert!(
            !soft.is_empty(),
            "Auto-mode WiFi holder must pin soft-suspend while radio is on"
        );
        drop(lease);
        assert!(soft.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn soft_suspend_stays_pinned_while_holder_active_under_churn() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let soft = soft_suspend_inhibitor();
        let (session, _) = session(WifiMode::Auto);
        session.set_inhibitor(Arc::clone(&soft)).await;
        session.enable_radio().await.unwrap();
        session.notify_online();

        let failed = Arc::new(AtomicBool::new(false));
        let runtime = tokio::runtime::Handle::current();
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let session = Arc::clone(&session);
                let soft = Arc::clone(&soft);
                let failed = Arc::clone(&failed);
                let runtime = runtime.clone();
                thread::spawn(move || {
                    for n in 0..250 {
                        if failed.load(Ordering::Relaxed) {
                            break;
                        }
                        let lease = runtime
                            .block_on(session.acquire(format!("t{i}-{n}")))
                            .unwrap();
                        if session.has_holders() && soft.is_empty() {
                            failed.store(true, Ordering::Relaxed);
                            break;
                        }
                        drop(lease);
                    }
                })
            })
            .collect();

        for handle in handles {
            handle.join().expect("churn thread panicked");
        }
        assert!(
            !failed.load(Ordering::Relaxed),
            "soft-suspend wifi lease dropped while a WiFi holder was still active"
        );
    }
}
