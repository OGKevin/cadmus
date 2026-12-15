//! External power Kernel sleep inhibition lease for devices that cannot sleep
//! safely on External power.
//!
//! The Kobo lifecycle owns one `"usb-power"` [`Kind::KernelSleep`] guard in
//! [`Context`]. The guard follows cable events and [`Battery::external_power`],
//! read at start-up, after every wake from kernel sleep and right before a
//! Classic suspend. That reading can lag the cable or be unknown at start-up,
//! so it is checked again later. Devices whose
//! [`DeviceIdentity::sleeps_safely_on_external_power`] is true are left alone.
//!
//! [`Context::plugged`] stays owned by cable events: this module does not
//! change it because `handle_plug` ignores a `Plug` event while `plugged` is
//! already true, which would drop the File sharing prompt when the cable was
//! missed during sleep.

use crate::device::battery::Battery;
use crate::device::inhibitor::Kind;
use crate::device::{AppContext, DeviceHardware as _, DeviceIdentity as _};

const EXTERNAL_POWER_HOLDER: &str = "usb-power";

/// Acquires the External power Kernel sleep lease when this device needs it.
///
/// No-op for devices that sleep safely on External power and when the lease is
/// already held, so repeated plug events never stack holders.
pub(crate) async fn hold_external_power_lease(context: &mut AppContext) {
    if context.device.sleeps_safely_on_external_power() || context.external_power_lease.is_some() {
        return;
    }
    match context
        .inhibitor
        .acquire(Kind::KernelSleep, EXTERNAL_POWER_HOLDER)
        .await
    {
        Ok(guard) => context.external_power_lease = Some(guard),
        Err(error) => tracing::error!(
            error = %error,
            holder = EXTERNAL_POWER_HOLDER,
            "failed to acquire External power Kernel sleep lease"
        ),
    }
}

/// Releases the External power Kernel sleep lease if it is held.
pub(crate) fn release_external_power_lease(context: &mut AppContext) {
    context.external_power_lease = None;
}

/// Reads whether External power is connected when Cadmus starts.
///
/// An unreadable or unknown state counts as battery power. Assuming External
/// power instead would keep a device whose state never becomes readable awake
/// until its battery is empty. If the state recovers,
/// [`recheck_external_power_lease`] takes the lease.
pub(crate) async fn external_power_at_startup(context: &AppContext) -> bool {
    external_power_or_battery(context.device.battery()).await
}

/// Reads whether External power is connected, assuming battery power when the
/// state cannot be determined.
pub(super) async fn external_power_or_battery<B: Battery>(battery: &B) -> bool {
    match battery.external_power().await {
        Ok(Some(connected)) => connected,
        Ok(None) => {
            tracing::warn!("could not determine the power state, assuming battery power");
            false
        }
        Err(error) => {
            tracing::warn!(
                error = %error,
                "could not read the power state, assuming battery power"
            );
            false
        }
    }
}

/// Reconciles the External power lease with the current power state.
///
/// Runs after a wake from kernel sleep so a cable event missed while asleep
/// cannot let the device sleep again on External power. Devices that sleep
/// safely on External power skip the read. An unreadable or unknown state leaves
/// the lease as it is because dropping it would permit the unsafe sleep it
/// exists to prevent.
pub(crate) async fn sync_external_power_lease(context: &mut AppContext) {
    if context.device.sleeps_safely_on_external_power() {
        return;
    }
    match context.device.battery().external_power().await {
        Ok(Some(true)) => hold_external_power_lease(context).await,
        Ok(Some(false)) => release_external_power_lease(context),
        Ok(None) => tracing::warn!(
            holder = EXTERNAL_POWER_HOLDER,
            "power state unknown, leaving External power lease unchanged"
        ),
        Err(error) => tracing::warn!(
            error = %error,
            holder = EXTERNAL_POWER_HOLDER,
            "power state unreadable, leaving External power lease unchanged"
        ),
    }
}

/// Reconciles the lease with the power state unless cable events say plugged.
///
/// Covers a cable that was connected before Cadmus started while the state was
/// unknown: no `Plug` event follows, so only a later reading can take the lease.
/// While plugged, a lagging reading must not permit the unsafe sleep.
pub(crate) async fn recheck_external_power_lease(context: &mut AppContext) {
    if context.plugged {
        return;
    }
    sync_external_power_lease(context).await;
}

/// Releases the lease once the power state confirms the cable is gone.
///
/// A reading that lags the cable can make [`sync_external_power_lease`] take the
/// lease back after an unplug. No further `Unplug` follows, so without this
/// check the device would stay awake on battery.
///
/// Never takes the lease: right after an unplug the reading can still be wired,
/// and taking the lease back would park the device again.
pub(crate) async fn release_stale_external_power_lease(context: &mut AppContext) {
    if context.external_power_lease.is_none() {
        return;
    }
    recheck_external_power_lease(context).await;
}
