//! Device input event handling for suspend, power, cover, and USB plug events.

use super::super::input::BATTERY_REFRESH_INTERVAL;
use super::KOBO_UPDATE_BUNDLE;
use super::usb_share::disable_usb_share;
use crate::device::DeviceHardware as _;
use crate::device::DeviceRotation as _;
use crate::device::reschedule_auto_suspend_alarm;
use crate::device::schedule_device_task;
use crate::device::suspend::{
    cancel_suspend_if_pending, hold_external_power_lease, is_suspend_active,
    is_suspend_rtc_pending, release_external_power_lease, start_cycle,
};
use crate::device::wifi::WifiManager;
use crate::device::{AppContext, DeviceRuntime, DeviceTaskId, EventOutcome, Orientation};
use crate::fl;
use crate::framebuffer::UpdateMode;
use crate::input::{ButtonCode, ButtonStatus, DeviceEvent, PowerSource};
use crate::view::dialog::Dialog;
use crate::view::{EntryId, Event, Hub, NotificationEvent, RenderData, RenderQueue, View, ViewId};
use std::path::Path;

/// Dispatches a lifecycle [`Event`] to the appropriate device-input handler.
pub(super) async fn handle_event(
    event: &Event,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    let Event::Device(device_event) = event else {
        return EventOutcome::Unhandled;
    };
    match device_event {
        DeviceEvent::Button {
            code: ButtonCode::Power,
            status: ButtonStatus::Released,
            ..
        } => handle_power_button_released(hub, bus, rq, context, runtime).await,
        DeviceEvent::Button {
            code: ButtonCode::Light,
            status: ButtonStatus::Pressed,
            ..
        } => handle_light_button_pressed(hub),
        DeviceEvent::RotateScreen(n) => handle_rotate_screen(*n, hub, context, runtime).await,
        DeviceEvent::NetUp => handle_net_up(hub, context, runtime).await,
        DeviceEvent::CoverOn => handle_cover_on(hub, bus, rq, context, runtime).await,
        DeviceEvent::CoverOff => handle_cover_off(hub, rq, context, runtime).await,
        DeviceEvent::UserActivity => handle_user_activity(context, runtime).await,
        DeviceEvent::Plug(source) => handle_plug(*source, hub, rq, context, runtime).await,
        DeviceEvent::Unplug(..) => handle_unplug(hub, rq, context, runtime).await,
        _ => EventOutcome::Unhandled,
    }
}

/// Handles a power-button release to begin or cancel suspend.
///
/// Ignored when USB sharing is active or the cover is closed. Toggles between
/// starting suspend via [`start_cycle`] and cancelling a pending suspend task.
async fn handle_power_button_released(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if context.shared || context.covered {
        return EventOutcome::Handled;
    }

    if is_suspend_active(context, runtime.tasks).await {
        cancel_suspend_if_pending(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
    } else {
        start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks).await;
    }

    EventOutcome::Handled
}

/// Forwards a light-button press as [`Event::ToggleFrontlight`].
fn handle_light_button_pressed(hub: &Hub) -> EventOutcome {
    hub.send((Event::ToggleFrontlight).into()).ok();
    EventOutcome::Handled
}

/// Handles a screen-rotation request from the input pipeline.
///
/// Blocked during USB share, active suspend, or when rotation lock forbids the
/// target orientation. Forwards [`Event::Select(EntryId::Rotate)`] on success.
async fn handle_rotate_screen(
    n: i8,
    hub: &Hub,
    context: &AppContext,
    runtime: &DeviceRuntime<'_>,
) -> EventOutcome {
    let suspend_active = is_suspend_active(context, runtime.tasks).await;
    tracing::debug!(
        rotation = n,
        current_rotation = context.display.rotation,
        current_dims = ?context.display.dims,
        target_orientation = ?context.device.orientation(n),
        rotation_lock = ?context.settings.rotation_lock,
        shared = context.shared,
        suspend_active,
        "Gyro rotation"
    );

    if context.shared || suspend_active {
        tracing::debug!(
            rotation = n,
            "ignoring gyro rotation while shared or suspended"
        );
        return EventOutcome::Handled;
    }

    if let Some(rotation_lock) = context.settings.rotation_lock {
        let orientation = context.device.orientation(n);
        if rotation_lock == crate::settings::RotationLock::Current
            || (rotation_lock == crate::settings::RotationLock::Portrait
                && orientation == Orientation::Landscape)
            || (rotation_lock == crate::settings::RotationLock::Landscape
                && orientation == Orientation::Portrait)
        {
            tracing::debug!(
                rotation = n,
                ?orientation,
                ?rotation_lock,
                "ignoring gyro rotation blocked by rotation lock"
            );
            return EventOutcome::Handled;
        }
    }

    tracing::debug!(rotation = n, "forwarding gyro rotation to main loop");
    hub.send((Event::Select(EntryId::Rotate(n))).into()).ok();
    EventOutcome::Handled
}

/// Marks the device online when the network interface comes up.
///
/// Shows a connectivity notification and sets `context.online`. Returns
/// [`EventOutcome::Continue`] so the main loop can dispatch the event to views
/// (including background [`Home`] fetchers when another view is active).
async fn handle_net_up(
    hub: &Hub,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if is_suspend_active(context, runtime.tasks).await || context.online {
        return EventOutcome::Handled;
    }

    if let Ok(wifi) = context.device.wifi_manager() {
        match wifi.network_info().await {
            Ok(Some(info)) => {
                let msg = fl!(
                    "notification-network-up",
                    ip = info.ip.to_string(),
                    essid = info.essid.to_string()
                );
                hub.send((Event::Notification(NotificationEvent::Show(msg))).into())
                    .ok();
            }
            Ok(None) => {
                tracing::debug!("network up but Wi-Fi has no current association");
            }
            Err(e) => {
                tracing::warn!(error = %e, "failed to query network info on NetUp");
            }
        }
    }

    context.online = true;
    context.wifi_session.notify_online();
    EventOutcome::Continue
}

/// Handles the sleep cover closing.
///
/// Sets `context.covered` and begins suspend when sleep-cover is enabled and
/// USB sharing is off. A start while a cycle is already in flight is ignored by
/// [`start_cycle`].
async fn handle_cover_on(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if context.covered {
        return EventOutcome::Handled;
    }

    context.covered = true;
    if !context.settings.sleep_cover || context.shared {
        return EventOutcome::Handled;
    }

    start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks).await;

    EventOutcome::Handled
}

/// Handles the sleep cover opening.
///
/// Clears `context.covered` and cancels a pending suspend when sleep-cover
/// suspend was active. A cancel already reschedules Auto Suspend and clears any
/// deferred intent; the reschedule here covers a deferred replay queued after
/// the cycle ended, so an opened cover cannot start one.
async fn handle_cover_off(
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if !context.covered {
        return EventOutcome::Handled;
    }

    context.covered = false;
    if context.shared || !context.settings.sleep_cover {
        return EventOutcome::Handled;
    }

    if !cancel_suspend_if_pending(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await {
        reschedule_auto_suspend_alarm(context).await;
    }

    EventOutcome::Handled
}

/// Reschedules the Auto Suspend RTC deadline when auto-suspend is enabled.
///
/// Ignored while a suspend cycle is active: input during sleep, such as the
/// touchscreen report that follows a resume, is not User activity and
/// re-arming the deadline would keep the device awake.
async fn handle_user_activity(
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if is_suspend_active(context, runtime.tasks).await {
        tracing::debug!("ignoring user activity during a suspend cycle");
        return EventOutcome::Handled;
    }
    if context.settings.auto_suspend > 0.0 {
        reschedule_auto_suspend_alarm(context).await;
    }
    EventOutcome::Handled
}

/// Handles a charger or USB-host plug event.
async fn handle_plug(
    power_source: PowerSource,
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    hold_external_power_lease(context).await;
    if context.plugged {
        return EventOutcome::Handled;
    }

    context.plugged = true;
    runtime
        .tasks
        .retain(|task| task.id != DeviceTaskId::CheckBattery);

    if context.covered {
        return EventOutcome::Handled;
    }

    match power_source {
        PowerSource::Wall => {
            if is_suspend_rtc_pending(context).await {
                return EventOutcome::Handled;
            }
        }
        PowerSource::Host => handle_plug_host(hub, rq, context, runtime).await,
    }

    hub.send((Event::BatteryTick).into()).ok();

    EventOutcome::Handled
}

/// Handles USB-host plug: cancels suspend, prompts or auto-starts USB share.
async fn handle_plug_host(
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    cancel_suspend_if_pending(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;

    if context.settings.auto_share {
        hub.send((Event::PrepareShare).into()).ok();
    } else {
        let dialog = Dialog::builder(ViewId::ShareDialog, "Share storage via USB?".to_string())
            .add_button("Cancel", Event::Close(ViewId::ShareDialog))
            .add_button("Share", Event::PrepareShare)
            .build(context);
        rq.add(RenderData::new(
            dialog.id(),
            *dialog.rect(),
            UpdateMode::Gui,
        ));
        runtime.view.children_mut().push(Box::new(dialog));
    }
}

/// Handles charger or USB-host unplug.
///
/// When a USB share session is active, ends it and returns the resulting exit
/// status directly; otherwise reschedules battery checks and may cancel
/// suspend on wall-power removal.
async fn handle_unplug(
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    let parked = context
        .suspend
        .as_ref()
        .is_some_and(|cycle| cycle.is_parked());
    release_external_power_lease(context);
    if !context.plugged {
        return EventOutcome::Handled;
    }

    if context.shared {
        let status = disable_usb_share(
            context,
            runtime.startup_cwd.and_then(|cwd| cwd.as_deref()),
            &context.settings.logging,
            Path::new(KOBO_UPDATE_BUNDLE),
        )
        .await;
        return EventOutcome::Exit(status);
    }

    context.plugged = false;
    schedule_device_task(
        DeviceTaskId::CheckBattery,
        Event::CheckBattery,
        BATTERY_REFRESH_INTERVAL,
        hub,
        runtime.tasks,
    );
    if is_suspend_rtc_pending(context).await {
        if !context.covered && !parked {
            crate::device::suspend::cancel_suspend_if_pending(
                context,
                runtime.tasks,
                runtime.view.as_mut(),
                hub,
                rq,
            )
            .await;
        }
    } else {
        hub.send((Event::BatteryTick).into()).ok();
    }

    EventOutcome::Handled
}

#[cfg(all(test, feature = "kobo"))]
mod tests {
    use super::*;
    use crate::AlarmType;
    use crate::device::ExitStatus;
    use crate::device::inhibitor::Kind;
    use crate::device::suspend::DeferredSuspend;
    use crate::device::suspend::has_task;
    use crate::device::suspend::test_support::{install_armed_soft_suspend, lock_alarms};
    use crate::device::test_harness::DeviceRuntimeHarness;
    use crate::device::wifi::{Essid, NetworkInfo};
    use crate::input::PowerSource;
    use crate::view::EntryId;

    /// Async handlers return a future from the `with_parts` closure; the harness
    /// runs it on the test runtime.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_power_button_ignored_when_shared() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.shared = true;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_power_button_released(hub, bus, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(harness.tasks.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_power_button_begins_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_power_button_released(hub, bus, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_power_button_cancels_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.push_task(DeviceTaskId::PrepareSuspend);
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_power_button_released(hub, bus, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(!has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_light_button_forwards_toggle() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let outcome = handle_light_button_pressed(&harness.hub_tx);
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            harness
                .drain_hub()
                .iter()
                .any(|e| matches!(e, Event::ToggleFrontlight))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_rotate_screen_blocked_during_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        {
            let mut alarms = harness.context.alarm_manager.as_ref().unwrap().lock().await;
            alarms
                .schedule_in(
                    crate::AlarmType::Suspend,
                    crate::chrono::Duration::seconds(15),
                )
                .await
                .unwrap();
        }
        let hub = harness.hub_tx.clone();
        let outcome = crate::poll_runtime_only!(harness, |context, runtime| {
            handle_rotate_screen(0, &hub, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            !harness
                .drain_hub()
                .iter()
                .any(|event| matches!(event, Event::Select(EntryId::Rotate(_)))),
            "rotation must not be forwarded while a suspend is pending"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_rotate_screen_forwards_select() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let hub = harness.hub_tx.clone();
        let outcome = crate::poll_runtime_only!(harness, |context, runtime| {
            handle_rotate_screen(1, &hub, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            harness
                .drain_hub()
                .iter()
                .any(|e| matches!(e, Event::Select(EntryId::Rotate(1))))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_net_up_sets_online_and_shows_notification() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness
            .context
            .device
            .wifi_manager_for_test()
            .set_network_info(Ok(Some(NetworkInfo {
                ip: "192.168.1.1".parse().unwrap(),
                essid: Essid::new("test"),
            })));
        let outcome = crate::poll_parts!(harness, |hub, _bus, _rq, context, runtime| {
            handle_net_up(hub, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Continue);
        assert!(harness.context.online);

        let expected = fl!(
            "notification-network-up",
            ip = "192.168.1.1".to_string(),
            essid = "test".to_string()
        );
        let events = harness.drain_hub();
        assert!(events.iter().any(|event| {
            matches!(
                event,
                Event::Notification(NotificationEvent::Show(msg)) if msg == &expected
            )
        }));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_net_up_online_without_notification_when_no_association() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness
            .context
            .device
            .wifi_manager_for_test()
            .set_network_info(Ok(None));
        let outcome = crate::poll_parts!(harness, |hub, _bus, _rq, context, runtime| {
            handle_net_up(hub, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Continue);
        assert!(harness.context.online);
        assert!(
            !harness
                .drain_hub()
                .iter()
                .any(|e| matches!(e, Event::Notification(_)))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_net_up_online_without_notification_when_disabled() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness
            .context
            .device
            .wifi_manager_for_test()
            .set_network_info(Err(crate::device::wifi::WifiError::Disabled));
        let outcome = crate::poll_parts!(harness, |hub, _bus, _rq, context, runtime| {
            handle_net_up(hub, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Continue);
        assert!(harness.context.online);
        assert!(
            !harness
                .drain_hub()
                .iter()
                .any(|e| matches!(e, Event::Notification(_)))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_net_up_noop_when_online() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.online = true;
        let outcome = crate::poll_parts!(harness, |hub, _bus, _rq, context, runtime| {
            handle_net_up(hub, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(harness.drain_hub().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_cover_on_sets_covered_and_begins_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_cover_on(hub, bus, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(harness.context.covered);
        assert!(has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_cover_off_cancels_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.covered = true;
        harness.push_task(DeviceTaskId::PrepareSuspend);
        let hub = harness.hub_tx.clone();
        let outcome = crate::poll_runtime_only!(harness, |context, runtime| async {
            handle_cover_off(&hub, &mut RenderQueue::new(), context, runtime).await
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(!harness.context.covered);
        assert!(!has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_cover_off_drops_a_deferred_replay() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.covered = true;
        harness.context.settings.sleep_cover = true;
        harness.context.deferred_suspend = Some(DeferredSuspend::Explicit);
        let hub = harness.hub_tx.clone();
        let outcome = crate::poll_runtime_only!(harness, |context, runtime| async {
            handle_cover_off(&hub, &mut RenderQueue::new(), context, runtime).await
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(harness.context.deferred_suspend.is_none());

        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            crate::device::suspend::handle_event(
                &Event::InhibitCleared(Kind::Full),
                hub,
                bus,
                rq,
                context,
                runtime,
            )
        });

        assert!(
            harness.context.suspend.is_none(),
            "an opened cover must drop the queued replay"
        );
        assert!(!has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_user_activity_reschedules_auto_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.auto_suspend = 60.0;
        let outcome = crate::poll_runtime_only!(harness, |context, runtime| {
            handle_user_activity(context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            lock_alarms(&mut harness)
                .await
                .is_alarm_scheduled(AlarmType::AutoSuspend)
                .await
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_user_activity_ignored_during_suspend_cycle() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let (_dir, _paths) = install_armed_soft_suspend(&mut harness).await;
        harness.context.settings.auto_suspend = 30.0;
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks)
        });
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            crate::device::suspend::handle_event(
                &Event::PrepareSuspend,
                hub,
                bus,
                rq,
                context,
                runtime,
            )
        });
        assert!(
            harness.context.suspend.is_some(),
            "precondition: a sleep cycle must be active"
        );

        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_event(
                &Event::Device(DeviceEvent::UserActivity),
                hub,
                bus,
                rq,
                context,
                runtime,
            )
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(
            !lock_alarms(&mut harness)
                .await
                .is_alarm_scheduled(AlarmType::AutoSuspend)
                .await,
            "input during sleep must not restart the Auto Suspend delay"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_plug_host_does_not_restart_auto_suspend() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.auto_suspend = 30.0;
        harness.context.settings.auto_share = true;
        {
            let mut alarms = lock_alarms(&mut harness).await;
            alarms
                .schedule_in(AlarmType::AutoSuspend, crate::chrono::Duration::hours(2))
                .await
                .unwrap();
        }
        let outcome = crate::poll_parts!(harness, |hub, _bus, rq, context, runtime| {
            handle_plug(PowerSource::Host, hub, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        let until = lock_alarms(&mut harness)
            .await
            .time_until_alarm(AlarmType::AutoSuspend)
            .await
            .unwrap();
        assert!(
            until > 60 * 60,
            "plugging a cable is not User activity and must not restart the Auto Suspend delay, got {until}s"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_plug_host_auto_share() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.auto_share = true;
        let outcome = crate::poll_parts!(harness, |hub, _bus, rq, context, runtime| {
            handle_plug(PowerSource::Host, hub, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(harness.context.plugged);
        assert!(
            harness
                .drain_hub()
                .iter()
                .any(|e| matches!(e, Event::PrepareShare))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_unplug_reschedules_battery_check() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.plugged = true;
        let outcome = crate::poll_parts!(harness, |hub, _bus, rq, context, runtime| {
            handle_unplug(hub, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(has_task(&harness.tasks, DeviceTaskId::CheckBattery));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_unplug_when_shared_disables_usb() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.plugged = true;
        harness.context.shared = true;
        let outcome = crate::poll_parts!(harness, |hub, _bus, rq, context, runtime| {
            handle_unplug(hub, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Exit(ExitStatus::Restart));
        let usb = harness.context.device.usb_manager_for_test();
        assert_eq!(usb.disable_call_count(), 1);
        assert_eq!(usb.enabled(), Some(false));
        let events = harness.drain_hub();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::Select(EntryId::Restart)))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_unplug_when_shared_and_disable_fails_reboots() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.plugged = true;
        harness.context.shared = true;
        harness
            .context
            .device
            .usb_manager_for_test()
            .set_fail_disable(true);
        let outcome = crate::poll_parts!(harness, |hub, _bus, rq, context, runtime| {
            handle_unplug(hub, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Exit(ExitStatus::Reboot));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_unplug_when_shared_exits_while_full_lease_held() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.plugged = true;
        harness.context.shared = true;
        let _guard = harness
            .context
            .inhibitor
            .acquire(Kind::Full, "ota")
            .await
            .unwrap();
        let outcome = crate::poll_parts!(harness, |hub, _bus, rq, context, runtime| {
            handle_unplug(hub, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Exit(ExitStatus::Restart));
    }
}
