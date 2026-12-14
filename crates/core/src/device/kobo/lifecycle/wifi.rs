//! WiFi mode and idle-disable event handling.

use crate::device::wifi::session::WifiSession;
use crate::device::{AppContext, DeviceTask, DeviceTaskId, EventOutcome};
use crate::settings::{WIFI_IDLE_TIMEOUT_MIN_MINUTES, WifiMode};
use crate::view::{EntryId, Event, Hub};
use std::sync::Arc;
use std::time::Duration;

/// Spawns a task that periodically sends [`Event::MightDisableWifi`].
///
/// Polls every [`WIFI_IDLE_TIMEOUT_MIN_MINUTES`] (converted to a duration).
/// Positive idle timeouts below that minimum are clamped when settings are
/// loaded or edited. The session's idle wake allows an immediate check when the
/// last Auto-mode lease is released.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip(hub, session),
        fields(wifi_idle_timeout, poll_interval_secs = tracing::field::Empty),
        level = tracing::Level::TRACE,
    )
)]
pub(super) fn spawn_wifi_idle_poller(
    hub: &Hub,
    wifi_idle_timeout: f32,
    session: &Arc<WifiSession>,
) -> Option<crate::runtime::Job> {
    if wifi_idle_timeout < 0.0 {
        tracing::debug!(wifi_idle_timeout, "wifi idle poller not started");
        return None;
    }

    let hub = hub.clone();
    let idle_wake = session.idle_wake_notify();
    let poll_interval = Duration::from_secs_f32(WIFI_IDLE_TIMEOUT_MIN_MINUTES * 60.0);
    #[cfg(feature = "tracing")]
    tracing::Span::current().record("poll_interval_secs", poll_interval.as_secs_f32());
    tracing::info!(
        wifi_idle_timeout,
        poll_interval_secs = poll_interval.as_secs_f32(),
        "starting wifi idle poller"
    );

    Some(crate::runtime::Job::spawn(move |cancel| async move {
        tracing::debug!("wifi idle poller running");
        loop {
            tokio::select! {
                () = cancel.cancelled() => {
                    tracing::debug!("wifi idle poller cancelled");
                    break;
                }
                () = tokio::time::sleep(poll_interval) => {
                    tracing::trace!("wifi idle poll tick");
                }
                () = idle_wake.notified() => {
                    tracing::trace!("wifi idle wake");
                }
            }
            if cancel.is_cancelled() {
                break;
            }
            if hub.send((Event::MightDisableWifi).into()).is_err() {
                tracing::debug!("wifi idle poller stopping: hub closed");
                break;
            }
        }
    }))
}

/// Dispatches WiFi-related lifecycle events.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip(event, hub, context, tasks),
        fields(event = ?event),
        ret(level = tracing::Level::TRACE),
        level = tracing::Level::TRACE,
    )
)]
pub(super) async fn handle_event(
    event: &Event,
    hub: &Hub,
    context: &mut AppContext,
    tasks: &mut Vec<DeviceTask>,
) -> EventOutcome {
    match event {
        Event::SetWifiMode(mode) => handle_set_wifi_mode(*mode, hub, context, tasks).await,
        Event::Select(EntryId::SetWifiMode(mode)) => {
            handle_set_wifi_mode(*mode, hub, context, tasks).await
        }
        Event::MightDisableWifi => handle_might_disable_wifi(context, tasks),
        _ => EventOutcome::Unhandled,
    }
}

/// Invalidates an in-flight reconcile and drops its owned task.
///
/// A completion from the invalidated job may already be queued; advancing the
/// generation makes the main loop discard it at its FIFO slot even then. The
/// task is dropped as well so a transition that has not started yet stops
/// instead of fighting the mode that has just been applied.
fn supersede_wifi_reconcile(session: &WifiSession, tasks: &mut Vec<DeviceTask>) {
    session.next_reconcile_generation();
    tasks.retain(|task| task.id != DeviceTaskId::WifiReconcile);
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip(hub, context, tasks),
        fields(mode = %mode, previous = tracing::field::Empty),
        ret(level = tracing::Level::TRACE),
        level = tracing::Level::TRACE,
    )
)]
async fn handle_set_wifi_mode(
    mode: WifiMode,
    hub: &Hub,
    context: &mut AppContext,
    tasks: &mut Vec<DeviceTask>,
) -> EventOutcome {
    if context.settings.wifi == mode {
        tracing::trace!(mode = %mode, "wifi mode unchanged");
        return EventOutcome::Handled;
    }

    let previous = context.settings.wifi;
    #[cfg(feature = "tracing")]
    tracing::Span::current().record("previous", tracing::field::display(&previous));
    tracing::info!(previous = %previous, mode = %mode, "setting wifi mode");

    context.settings.wifi = mode;
    context.wifi_session.set_mode(mode).await;

    match mode {
        WifiMode::AlwaysOn => {
            crate::device::spawn_wifi_reconcile(hub, &context.wifi_session, true, tasks);
        }
        WifiMode::Off => {
            supersede_wifi_reconcile(&context.wifi_session, tasks);
            let session = context.wifi_session.clone();
            crate::runtime::current_handle().spawn(async move {
                if let Err(error) = session.apply_radio().await {
                    tracing::error!(error = %error, "Failed to disable WiFi");
                }
            });
            context.online = false;
        }
        WifiMode::Auto => {
            if !context.wifi_session.has_holders() {
                supersede_wifi_reconcile(&context.wifi_session, tasks);
                let session = context.wifi_session.clone();
                crate::runtime::current_handle().spawn(async move {
                    if let Err(error) = session.apply_radio().await {
                        tracing::error!(
                            error = %error,
                            "Failed to disable WiFi for Auto mode"
                        );
                    }
                });
                context.online = false;
            } else {
                tracing::debug!(
                    holders = context.wifi_session.holders().len(),
                    "auto mode with active holders; leaving radio up"
                );
            }
        }
    }

    EventOutcome::Handled
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip(context, tasks),
        fields(
            mode = tracing::field::Empty,
            holders = tracing::field::Empty,
            idle_secs = tracing::field::Empty,
            timeout_secs = tracing::field::Empty,
        ),
        ret(level = tracing::Level::TRACE),
        level = tracing::Level::TRACE,
    )
)]
fn handle_might_disable_wifi(
    context: &mut AppContext,
    tasks: &mut Vec<DeviceTask>,
) -> EventOutcome {
    let mode = context.settings.wifi;
    #[cfg(feature = "tracing")]
    {
        tracing::Span::current().record("mode", tracing::field::display(&mode));
        tracing::Span::current().record("holders", context.wifi_session.holders().len());
    }

    if mode != WifiMode::Auto {
        tracing::trace!(mode = %mode, "might-disable skipped: not auto");
        return EventOutcome::Handled;
    }

    if context.wifi_session.has_holders() {
        tracing::trace!("might-disable skipped: active holders");
        return EventOutcome::Handled;
    }

    let Some(idle_since) = context.wifi_session.idle_since() else {
        tracing::trace!("might-disable skipped: idle not armed");
        return EventOutcome::Handled;
    };

    let timeout_secs = 60.0 * context.settings.wifi_idle_timeout;
    let elapsed = idle_since.elapsed();
    #[cfg(feature = "tracing")]
    {
        tracing::Span::current().record("idle_secs", elapsed.as_secs_f32());
        tracing::Span::current().record("timeout_secs", timeout_secs);
    }

    if elapsed < Duration::try_from_secs_f32(timeout_secs.max(0.0)).unwrap_or(Duration::MAX) {
        tracing::trace!(
            idle_secs = elapsed.as_secs_f32(),
            timeout_secs,
            "might-disable skipped: idle deadline not reached"
        );
        return EventOutcome::Handled;
    }

    if !context.online && !context.wifi_session.is_radio_on() {
        tracing::debug!("might-disable: radio already down; clearing idle");
        context.wifi_session.clear_idle();
        return EventOutcome::Handled;
    }

    tracing::info!(
        elapsed_secs = elapsed.as_secs_f32(),
        timeout_secs,
        "Disabling WiFi after idle timeout"
    );

    supersede_wifi_reconcile(&context.wifi_session, tasks);
    context.wifi_session.mark_offline_pending();
    context.wifi_session.set_desired_radio_on(false);
    context.online = false;

    let session = context.wifi_session.clone();
    crate::runtime::current_handle().spawn(async move {
        if let Err(error) = session.apply_radio().await {
            tracing::error!(error = %error, "Failed to disable WiFi after idle");
        }
    });

    EventOutcome::Handled
}

#[cfg(all(test, feature = "kobo"))]
mod tests {
    use super::*;
    use crate::device::test_harness::DeviceRuntimeHarness;
    use std::time::Duration;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_set_wifi_mode_noop_on_duplicate() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.wifi = WifiMode::AlwaysOn;
        harness
            .context
            .wifi_session
            .set_mode(WifiMode::AlwaysOn)
            .await;
        let outcome = handle_event(
            &Event::SetWifiMode(WifiMode::AlwaysOn),
            &harness.hub_tx,
            &mut harness.context,
            &mut harness.tasks,
        )
        .await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            harness
                .tasks
                .iter()
                .all(|task| task.id != DeviceTaskId::WifiReconcile),
            "a duplicate mode must not own a reconcile task"
        );
        assert!(
            harness.drain_hub().is_empty(),
            "a duplicate mode must not queue a reconcile completion"
        );
        assert_eq!(
            harness
                .context
                .device
                .wifi_manager_for_test()
                .enable_call_count(),
            0
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_set_wifi_mode_enable_always_on() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.wifi = WifiMode::Off;
        let outcome = handle_event(
            &Event::SetWifiMode(WifiMode::AlwaysOn),
            &harness.hub_tx,
            &mut harness.context,
            &mut harness.tasks,
        )
        .await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert_eq!(harness.context.settings.wifi, WifiMode::AlwaysOn);
        assert!(
            matches!(
                super::super::join_device_task(&mut harness.tasks, DeviceTaskId::WifiReconcile)
                    .await,
                crate::runtime::JobOutcome::Finished(())
            ),
            "AlwaysOn must reconcile the radio to completion"
        );
        let wifi = harness.context.device.wifi_manager_for_test();
        assert_eq!(wifi.enable_call_count(), 1);
        assert_eq!(wifi.enabled(), Some(true));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_set_wifi_mode_disable_clears_online() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.wifi = WifiMode::AlwaysOn;
        harness.context.online = true;
        let outcome = handle_event(
            &Event::SetWifiMode(WifiMode::Off),
            &harness.hub_tx,
            &mut harness.context,
            &mut harness.tasks,
        )
        .await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert_eq!(harness.context.settings.wifi, WifiMode::Off);
        assert!(!harness.context.online);
        tokio::time::timeout(Duration::from_secs(5), async {
            while harness
                .context
                .device
                .wifi_manager_for_test()
                .disable_call_count()
                == 0
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Off must disable the radio");
        assert_eq!(
            harness
                .context
                .device
                .wifi_manager_for_test()
                .disable_call_count(),
            1
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_set_wifi_mode_always_on_sends_netup_when_connected() {
        use crate::device::wifi::{Essid, NetworkInfo};
        use crate::input::DeviceEvent;

        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.wifi = WifiMode::Off;
        harness
            .context
            .device
            .wifi_manager_for_test()
            .set_network_info(Ok(Some(NetworkInfo {
                ip: "192.168.1.1".parse().unwrap(),
                essid: Essid::new("test"),
            })));
        let outcome = handle_event(
            &Event::SetWifiMode(WifiMode::AlwaysOn),
            &harness.hub_tx,
            &mut harness.context,
            &mut harness.tasks,
        )
        .await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            harness
                .tasks
                .iter()
                .any(|task| task.id == DeviceTaskId::WifiReconcile),
            "AlwaysOn must own a radio reconcile task"
        );
        assert!(
            matches!(
                super::super::join_device_task(&mut harness.tasks, DeviceTaskId::WifiReconcile)
                    .await,
                crate::runtime::JobOutcome::Finished(())
            ),
            "AlwaysOn must finish its radio reconcile"
        );
        let events = harness.drain_hub();
        let reconciled = events
            .iter()
            .find(|event| matches!(event, Event::WifiReconciled(_)))
            .cloned()
            .unwrap_or_else(|| panic!("expected a tagged association completion, got {events:?}"));
        let net_up =
            crate::device::kobo::Device::normalize_main_loop_event(&harness.context, reconciled)
                .expect("the reconcile generation must be current");
        assert!(matches!(net_up, Event::Device(DeviceEvent::NetUp)));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn spawn_wifi_idle_poller_skips_negative_timeout() {
        let harness = DeviceRuntimeHarness::new().await;
        assert!(
            spawn_wifi_idle_poller(&harness.hub_tx, -1.0, &harness.context.wifi_session).is_none(),
            "a negative timeout must not start a poller"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn spawn_wifi_idle_poller_starts_for_zero_and_positive_timeout() {
        let harness = DeviceRuntimeHarness::new().await;
        for timeout in [0.0, 5.0] {
            assert!(
                spawn_wifi_idle_poller(&harness.hub_tx, timeout, &harness.context.wifi_session)
                    .is_some(),
                "timeout {timeout} must start the poller"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn zero_idle_timeout_poller_disables_on_last_lease_release() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.wifi = WifiMode::Auto;
        harness.context.settings.wifi_idle_timeout = 0.0;
        harness.context.wifi_session.set_mode(WifiMode::Auto).await;
        harness.context.online = true;
        harness.context.wifi_session.notify_online();
        let _job = spawn_wifi_idle_poller(&harness.hub_tx, 0.0, &harness.context.wifi_session)
            .expect("a zero timeout must start the poller");

        let lease = harness.context.wifi_session.acquire("test").await.unwrap();
        drop(lease);

        tokio::time::timeout(Duration::from_secs(5), async {
            while !harness
                .drain_hub()
                .iter()
                .any(|event| matches!(event, Event::MightDisableWifi))
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the poller must emit MightDisableWifi on the last-lease idle wake");

        let outcome = handle_event(
            &Event::MightDisableWifi,
            &harness.hub_tx,
            &mut harness.context,
            &mut harness.tasks,
        )
        .await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            !harness.context.online,
            "zero idle timeout must disable WiFi as soon as the last lease is released"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn might_disable_wifi_after_idle() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.wifi = WifiMode::Auto;
        harness.context.settings.wifi_idle_timeout = 0.0;
        harness.context.wifi_session.set_mode(WifiMode::Auto).await;
        harness.context.online = true;
        harness.context.wifi_session.notify_online();
        let lease = harness.context.wifi_session.acquire("t").await.unwrap();
        drop(lease);
        assert!(harness.context.wifi_session.idle_since().is_some());
        let stale_generation = harness.context.wifi_session.next_reconcile_generation();
        harness.push_task(DeviceTaskId::WifiReconcile);

        let outcome = handle_event(
            &Event::MightDisableWifi,
            &harness.hub_tx,
            &mut harness.context,
            &mut harness.tasks,
        )
        .await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(!harness.context.online);
        assert!(
            harness
                .tasks
                .iter()
                .all(|task| task.id != DeviceTaskId::WifiReconcile),
            "idle switch-off must drop the in-flight reconcile task"
        );
        assert!(
            crate::device::kobo::Device::normalize_main_loop_event(
                &harness.context,
                Event::WifiReconciled(stale_generation)
            )
            .is_none(),
            "a reconnect started before idle switch-off must not reach consumers"
        );
    }
}
