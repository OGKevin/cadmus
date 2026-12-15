//! Kobo lifecycle unit tests: power-button handling during deep-idle suspend.

use crate::AlarmType;
use crate::device::battery::Status;
use crate::device::inhibitor::Kind;
use crate::device::suspend::PollResult;
use crate::device::suspend::has_task;
use crate::device::suspend::test_support::{
    install_armed_soft_suspend, intermission_count, lock_alarms, pump_deep_idle_wake,
};
use crate::device::suspend::{handle_event, start_cycle};
use crate::device::test_harness::DeviceRuntimeHarness;
use crate::device::{DeviceLifecycle, DeviceTaskId, EventOutcome};
use crate::input::PowerSource;
use crate::input::{ButtonCode, ButtonStatus, DeviceEvent};
use crate::view::Event;
use crate::view::common::locate;
use crate::view::dialog::Dialog;
use crate::view::intermission::Intermission;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn power_release_during_wake_debounce_cancels_and_restores_auto_suspend() {
    let mut harness = DeviceRuntimeHarness::new().await;
    let (_dir, _paths) = install_armed_soft_suspend(&mut harness).await;
    harness.context.settings.auto_suspend = 30.0;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks)
    });
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PrepareSuspend, hub, bus, rq, context, runtime)
    });
    pump_deep_idle_wake(&mut harness).await;
    assert!(
        lock_alarms(&mut harness)
            .await
            .is_alarm_scheduled(AlarmType::WakeDebounce)
            .await
    );
    assert!(harness.context.suspend.is_some());
    assert_eq!(intermission_count(harness.view.as_ref()), 1);

    let wake_release = Event::Device(DeviceEvent::Button {
        code: ButtonCode::Power,
        status: ButtonStatus::Released,
        time: 0.0,
    });
    let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&wake_release, hub, bus, rq, context, runtime)
    });
    assert_eq!(outcome, EventOutcome::Handled);
    assert!(
        !lock_alarms(&mut harness)
            .await
            .has_alarm(AlarmType::WakeDebounce)
    );
    assert!(!has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    assert!(harness.context.suspend.is_none());
    assert!(locate::<Intermission>(harness.view.as_ref()).is_none());
    assert!(
        lock_alarms(&mut harness)
            .await
            .is_alarm_scheduled(AlarmType::AutoSuspend)
            .await
    );

    let intentional = Event::Device(DeviceEvent::Button {
        code: ButtonCode::Power,
        status: ButtonStatus::Released,
        time: 1.0,
    });
    let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&intentional, hub, bus, rq, context, runtime)
    });
    assert_eq!(outcome, EventOutcome::Handled);
    assert!(has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
    assert!(harness.context.suspend.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn power_release_after_deep_idle_timeout_retry_finishes_and_restores_auto_suspend() {
    let mut harness = DeviceRuntimeHarness::new().await;
    let (_dir, _paths) = install_armed_soft_suspend(&mut harness).await;
    harness.context.settings.auto_suspend = 30.0;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks)
    });
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PrepareSuspend, hub, bus, rq, context, runtime)
    });
    harness
        .context
        .deep_idle_poll_inject
        .push_back(PollResult::TimedOut);
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PollDeepIdleWait, hub, bus, rq, context, runtime)
    });
    assert!(harness.context.suspend.is_some());
    assert!(has_task(&harness.tasks, DeviceTaskId::PollDeepIdleWait));

    let wake_release = Event::Device(DeviceEvent::Button {
        code: ButtonCode::Power,
        status: ButtonStatus::Released,
        time: 0.0,
    });
    let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&wake_release, hub, bus, rq, context, runtime)
    });
    assert_eq!(outcome, EventOutcome::Handled);
    assert!(harness.context.suspend.is_none());
    assert!(!has_task(&harness.tasks, DeviceTaskId::PollDeepIdleWait));
    assert!(locate::<Intermission>(harness.view.as_ref()).is_none());
    assert!(
        lock_alarms(&mut harness)
            .await
            .is_alarm_scheduled(AlarmType::AutoSuspend)
            .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn on_shutdown_preserves_frontlight_levels_during_deep_idle() {
    use crate::device::DeviceHardware as _;
    use crate::device::ExitStatus;
    use crate::frontlight::{Frontlight as _, LightLevel, LightLevels};

    let mut harness = DeviceRuntimeHarness::new().await;
    let (_dir, _paths) = install_armed_soft_suspend(&mut harness).await;
    let expected = LightLevels {
        intensity: LightLevel::from(42.0),
        warmth: LightLevel::from(17.0),
    };
    harness.context.settings.frontlight = true;
    harness.context.settings.frontlight_levels = expected;
    harness
        .context
        .device
        .frontlight_mut()
        .set_intensity(expected.intensity)
        .await
        .unwrap();
    harness
        .context
        .device
        .frontlight_mut()
        .set_warmth(expected.warmth)
        .await
        .unwrap();

    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks)
    });
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PrepareSuspend, hub, bus, rq, context, runtime)
    });
    assert!(harness.context.suspend.is_some());
    assert_eq!(
        harness.context.device.frontlight().levels().intensity,
        LightLevel::off()
    );
    assert_eq!(
        harness.context.settings.frontlight_levels.intensity,
        expected.intensity
    );

    let markers = tempfile::tempdir().expect("marker temp dir");
    let _redirect = super::marker_override::redirect_to(markers.path()).await;
    harness
        .run_on_shutdown::<super::Device>(ExitStatus::PowerOff, |_| {})
        .await;
    assert_eq!(
        harness.context.settings.frontlight_levels.intensity,
        expected.intensity
    );
    assert_eq!(
        harness.context.settings.frontlight_levels.warmth,
        expected.warmth
    );
}

fn require_external_power_lease(harness: &mut DeviceRuntimeHarness) {
    harness
        .context
        .device
        .set_sleeps_safely_on_external_power(false);
}

fn set_battery_status(harness: &mut DeviceRuntimeHarness, status: Status) {
    harness.context.device.battery_for_test().set_status(status);
}

fn lease_held(context: &crate::device::AppContext) -> bool {
    context.external_power_lease.is_some() && context.inhibitor.kernel_sleep_active()
}

async fn start_up(harness: &mut DeviceRuntimeHarness) {
    crate::poll_parts!(harness, |hub, _bus, _rq, context, runtime| {
        super::Device::on_startup(context, hub, runtime)
    })
    .expect("startup must succeed");
}

async fn start_classic_cycle(harness: &mut DeviceRuntimeHarness) {
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        start_cycle(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks)
    });
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PrepareSuspend, hub, bus, rq, context, runtime)
    });
}

async fn fire_suspend_alarm(harness: &mut DeviceRuntimeHarness) {
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::RtcAlarmFired(AlarmType::Suspend),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
}

async fn send_device_event(harness: &mut DeviceRuntimeHarness, event: DeviceEvent) -> EventOutcome {
    let event = Event::Device(event);
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&event, hub, bus, rq, context, runtime)
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_holds_one_external_power_lease_when_plugged_on_unsafe_device() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;

    assert!(harness.context.plugged);
    assert!(lease_held(&harness.context));
    crate::device::suspend::release_external_power_lease(&mut harness.context);
    assert!(!harness.context.inhibitor.kernel_sleep_active());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_holds_lease_when_battery_is_full() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charged);
    start_up(&mut harness).await;

    assert!(harness.context.plugged);
    assert!(lease_held(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_assumes_battery_when_power_state_is_unknown() {
    let mut unknown = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut unknown);
    set_battery_status(&mut unknown, Status::Unknown);
    start_up(&mut unknown).await;
    assert!(!unknown.context.plugged);
    assert!(!lease_held(&unknown.context));

    let mut unreadable = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut unreadable);
    unreadable
        .context
        .device
        .battery_for_test()
        .set_status_unreadable(true);
    start_up(&mut unreadable).await;
    assert!(!unreadable.context.plugged);
    assert!(!lease_held(&unreadable.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_skips_lease_on_safe_device_or_when_unplugged() {
    let mut safe = DeviceRuntimeHarness::new().await;
    set_battery_status(&mut safe, Status::Charging);
    start_up(&mut safe).await;
    assert!(safe.context.plugged);
    assert!(!lease_held(&safe.context));

    let mut unplugged = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut unplugged);
    set_battery_status(&mut unplugged, Status::Discharging);
    start_up(&mut unplugged).await;
    assert!(!unplugged.context.plugged);
    assert!(!lease_held(&unplugged.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wall_and_host_plugs_hold_one_lease_without_stacking() {
    for source in [PowerSource::Wall, PowerSource::Host] {
        let mut harness = DeviceRuntimeHarness::new().await;
        require_external_power_lease(&mut harness);
        set_battery_status(&mut harness, Status::Discharging);

        let outcome = send_device_event(&mut harness, DeviceEvent::Plug(source)).await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert!(harness.context.plugged);
        assert!(lease_held(&harness.context));

        send_device_event(&mut harness, DeviceEvent::Plug(source)).await;
        crate::device::suspend::release_external_power_lease(&mut harness.context);
        assert!(!harness.context.inhibitor.kernel_sleep_active());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plug_holds_lease_when_covered_or_already_plugged() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    harness.context.covered = true;

    send_device_event(&mut harness, DeviceEvent::Plug(PowerSource::Wall)).await;
    assert!(lease_held(&harness.context));

    harness.context.covered = false;
    send_device_event(&mut harness, DeviceEvent::Plug(PowerSource::Host)).await;
    assert!(lease_held(&harness.context));
    crate::device::suspend::release_external_power_lease(&mut harness.context);
    assert!(!harness.context.inhibitor.kernel_sleep_active());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn safe_device_never_takes_external_power_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    set_battery_status(&mut harness, Status::Charging);

    send_device_event(&mut harness, DeviceEvent::Plug(PowerSource::Wall)).await;
    send_device_event(&mut harness, DeviceEvent::Plug(PowerSource::Host)).await;
    assert!(harness.context.plugged);
    assert!(!harness.context.inhibitor.kernel_sleep_active());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unplug_releases_lease_and_stays_awake() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;

    let outcome = send_device_event(&mut harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    assert_eq!(outcome, EventOutcome::Handled);
    assert!(!harness.context.plugged);
    assert!(!lease_held(&harness.context));
    assert!(harness.context.suspend.is_none());
    assert!(!has_task(&harness.tasks, DeviceTaskId::PrepareSuspend));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unplug_releases_lease_when_plugged_flag_is_already_false() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;
    harness.context.plugged = false;

    send_device_event(&mut harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    assert!(!lease_held(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unplug_outside_parked_still_cancels_pending_suspend() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;
    start_classic_cycle(&mut harness).await;
    assert!(
        lock_alarms(&mut harness)
            .await
            .has_alarm(AlarmType::Suspend)
    );

    send_device_event(&mut harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    assert!(harness.context.suspend.is_none());
    assert!(
        !lock_alarms(&mut harness)
            .await
            .has_alarm(AlarmType::Suspend)
    );
    assert_eq!(
        harness
            .context
            .device
            .power_manager_for_test()
            .suspend_call_count(),
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unplug_while_parked_keeps_cycle_and_cleared_event_resumes_sleep() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;
    start_classic_cycle(&mut harness).await;
    fire_suspend_alarm(&mut harness).await;

    assert!(
        harness
            .context
            .suspend
            .as_ref()
            .is_some_and(|cycle| cycle.is_parked()),
        "plug must park the sleep entry"
    );
    assert!(locate::<Intermission>(harness.view.as_ref()).is_some());

    set_battery_status(&mut harness, Status::Discharging);
    let outcome = send_device_event(&mut harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    assert_eq!(outcome, EventOutcome::Handled);
    assert!(!lease_held(&harness.context));
    assert!(!harness.context.plugged);
    assert!(
        harness
            .context
            .suspend
            .as_ref()
            .is_some_and(|cycle| cycle.is_parked()),
        "unplug must not cancel a Parked suspend"
    );
    assert!(locate::<Intermission>(harness.view.as_ref()).is_some());
    assert!(
        harness
            .drain_hub()
            .iter()
            .any(|event| { matches!(event, Event::InhibitCleared(Kind::KernelSleep)) }),
        "releasing the lease must post its last-release event"
    );

    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::InhibitCleared(Kind::KernelSleep),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(
        harness
            .context
            .suspend
            .as_ref()
            .is_some_and(|cycle| !cycle.is_parked()),
        "clearing the lease must leave Parked and re-enter sleep"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_takes_missed_plug_so_next_entry_parks() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Discharging);
    start_classic_cycle(&mut harness).await;

    set_battery_status(&mut harness, Status::Charging);
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(lease_held(&harness.context));
    assert!(
        !harness.context.plugged,
        "sync must leave cable-event state to Plug/Unplug"
    );

    fire_suspend_alarm(&mut harness).await;
    assert!(
        harness
            .context
            .suspend
            .as_ref()
            .is_some_and(|cycle| cycle.is_parked())
    );
    assert_eq!(
        harness
            .context
            .device
            .power_manager_for_test()
            .suspend_call_count(),
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_releases_missed_unplug_without_changing_plugged() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;

    set_battery_status(&mut harness, Status::Discharging);
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(!lease_held(&harness.context));
    assert!(harness.context.plugged);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_with_unknown_battery_status_keeps_lease_until_unplug() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;

    set_battery_status(&mut harness, Status::Unknown);
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(lease_held(&harness.context));

    send_device_event(&mut harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    assert!(!lease_held(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_with_unreadable_battery_keeps_and_then_releases_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;

    set_battery_status(&mut harness, Status::Discharging);
    harness
        .context
        .device
        .battery_for_test()
        .set_status_unreadable(true);
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(lease_held(&harness.context));

    harness
        .context
        .device
        .battery_for_test()
        .set_status_unreadable(false);
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(!lease_held(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_plug_after_sync_shows_file_sharing_with_lease_held() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Discharging);
    start_classic_cycle(&mut harness).await;

    set_battery_status(&mut harness, Status::Charging);
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(lease_held(&harness.context));
    assert!(!harness.context.plugged);

    let outcome = send_device_event(&mut harness, DeviceEvent::Plug(PowerSource::Host)).await;
    assert_eq!(outcome, EventOutcome::Handled);
    assert!(lease_held(&harness.context));
    assert!(harness.context.plugged);
    assert!(harness.context.suspend.is_none());
    assert!(
        !lock_alarms(&mut harness)
            .await
            .has_alarm(AlarmType::Suspend)
    );
    assert!(
        locate::<Dialog>(harness.view.as_ref()).is_some(),
        "a computer plugged during sleep must still offer File sharing"
    );
}

async fn fire_wake_debounce(harness: &mut DeviceRuntimeHarness) {
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::RtcAlarmFired(AlarmType::WakeDebounce),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classic_wake_with_missed_plug_parks_on_next_entry() {
    use crate::device::DeviceHardware as _;

    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Discharging);
    start_classic_cycle(&mut harness).await;
    assert!(!lease_held(&harness.context));

    let battery = std::sync::Arc::clone(harness.context.device.battery());
    let power = harness.context.device.power_manager_for_test().clone();
    power.set_on_suspend(move || battery.set_status(Status::Charging));
    fire_suspend_alarm(&mut harness).await;
    assert_eq!(power.suspend_call_count(), 1);
    assert!(lease_held(&harness.context));

    fire_wake_debounce(&mut harness).await;
    assert!(
        harness
            .context
            .suspend
            .as_ref()
            .is_some_and(|cycle| cycle.is_parked())
    );
    assert_eq!(power.suspend_call_count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plug_queued_during_classic_preparation_parks_instead_of_sleeping() {
    use crate::device::DeviceHardware as _;

    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Discharging);
    start_classic_cycle(&mut harness).await;
    assert!(!lease_held(&harness.context));

    let battery = std::sync::Arc::clone(harness.context.device.battery());
    harness.context.after_classic_pause_hook =
        Some(Box::new(move || battery.set_status(Status::Charging)));
    fire_suspend_alarm(&mut harness).await;
    let power = harness.context.device.power_manager_for_test().clone();
    assert_eq!(power.suspend_call_count(), 0);
    assert!(lease_held(&harness.context));
    assert!(is_parked(&harness));
    assert!(!harness.context.plugged);

    send_device_event(&mut harness, DeviceEvent::Plug(PowerSource::Wall)).await;
    assert!(harness.context.plugged);
    assert!(is_parked(&harness), "the queued plug must not end the park");

    send_device_event(&mut harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    assert!(!lease_held(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classic_sleeps_when_power_state_is_unreadable_right_before_suspend() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    start_classic_cycle(&mut harness).await;
    harness
        .context
        .device
        .battery_for_test()
        .set_status_unreadable(true);

    fire_suspend_alarm(&mut harness).await;
    assert_eq!(
        harness
            .context
            .device
            .power_manager_for_test()
            .suspend_call_count(),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deep_idle_wake_with_missed_plug_parks_on_next_entry() {
    let mut harness = DeviceRuntimeHarness::new().await;
    let (_dir, _paths) = install_armed_soft_suspend(&mut harness).await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Discharging);
    start_classic_cycle(&mut harness).await;
    assert!(!lease_held(&harness.context));

    set_battery_status(&mut harness, Status::Charging);
    pump_deep_idle_wake(&mut harness).await;
    assert!(lease_held(&harness.context));

    fire_wake_debounce(&mut harness).await;
    assert!(
        harness
            .context
            .suspend
            .as_ref()
            .is_some_and(|cycle| cycle.is_parked())
    );
    assert!(locate::<Intermission>(harness.view.as_ref()).is_some());
}

fn is_parked(harness: &DeviceRuntimeHarness) -> bool {
    harness
        .context
        .suspend
        .as_ref()
        .is_some_and(|cycle| cycle.is_parked())
}

async fn poll_parked(harness: &mut DeviceRuntimeHarness) {
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PollDeepIdleWait, hub, bus, rq, context, runtime)
    });
}

/// Unplugs a parked device, then wakes it while the battery still reports the
/// old wired status, which takes the lease back.
async fn unplug_then_wake_with_stale_status(harness: &mut DeviceRuntimeHarness) {
    require_external_power_lease(harness);
    set_battery_status(harness, Status::Charging);
    start_up(harness).await;
    start_classic_cycle(harness).await;
    fire_suspend_alarm(harness).await;
    assert!(is_parked(harness));

    send_device_event(harness, DeviceEvent::Unplug(PowerSource::Wall)).await;
    crate::device::suspend::sync_external_power_lease(&mut harness.context).await;
    assert!(!harness.context.plugged);
    assert!(lease_held(&harness.context));
    harness.drain_hub();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parked_on_stale_status_releases_lease_once_battery_reports_unplugged() {
    let mut harness = DeviceRuntimeHarness::new().await;
    unplug_then_wake_with_stale_status(&mut harness).await;

    poll_parked(&mut harness).await;
    assert!(
        lease_held(&harness.context),
        "wired status must keep the lease"
    );

    set_battery_status(&mut harness, Status::Discharging);
    poll_parked(&mut harness).await;
    assert!(!lease_held(&harness.context));
    assert!(
        harness
            .drain_hub()
            .iter()
            .any(|event| matches!(event, Event::InhibitCleared(Kind::KernelSleep))),
        "the release must let the parked suspend continue to sleep"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn battery_check_releases_stale_lease_while_awake() {
    let mut harness = DeviceRuntimeHarness::new().await;
    unplug_then_wake_with_stale_status(&mut harness).await;
    harness.context.suspend = None;

    set_battery_status(&mut harness, Status::Discharging);
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&Event::CheckBattery, hub, bus, rq, context, runtime)
    });
    assert!(!lease_held(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn battery_check_takes_lease_once_unknown_startup_status_reads_charging() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Unknown);
    start_up(&mut harness).await;

    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&Event::CheckBattery, hub, bus, rq, context, runtime)
    });
    assert!(
        !lease_held(&harness.context),
        "a status that stays unknown must keep counting as battery power"
    );

    set_battery_status(&mut harness, Status::Charging);
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&Event::CheckBattery, hub, bus, rq, context, runtime)
    });
    assert!(lease_held(&harness.context));
    assert!(
        !harness.context.plugged,
        "cable events must stay the only source of the plugged state"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parked_poll_keeps_lease_while_cable_events_say_plugged() {
    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;
    start_classic_cycle(&mut harness).await;
    fire_suspend_alarm(&mut harness).await;

    set_battery_status(&mut harness, Status::Discharging);
    poll_parked(&mut harness).await;
    assert!(harness.context.plugged);
    assert!(lease_held(&harness.context));
    assert!(is_parked(&harness));
}

/// The levels differ from both the off level and the saved brightness, so the
/// test catches a wrong update whether it runs by day or by night.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_frontlight_update_while_parked_keeps_light_off_and_saved_levels() {
    use crate::device::DeviceHardware as _;
    use crate::frontlight::{Frontlight as _, LightLevel, LightLevels};
    use crate::geolocation::Coordinates;

    let mut harness = DeviceRuntimeHarness::new().await;
    require_external_power_lease(&mut harness);
    set_battery_status(&mut harness, Status::Charging);
    start_up(&mut harness).await;

    let expected = LightLevels {
        intensity: LightLevel::from(42.0),
        warmth: LightLevel::from(17.0),
    };
    harness.context.settings.frontlight = true;
    harness.context.settings.auto_frontlight = true;
    harness.context.settings.auto_frontlight_night_brightness = Some(LightLevel::from(15.0));
    harness.context.settings.auto_frontlight_manual_coordinates =
        Some(Coordinates::new(52.37, 4.9).expect("valid coordinates"));
    let frontlight = harness.context.device.frontlight_mut();
    frontlight.set_intensity(expected.intensity).await.unwrap();
    frontlight.set_warmth(expected.warmth).await.unwrap();

    start_classic_cycle(&mut harness).await;
    fire_suspend_alarm(&mut harness).await;
    assert!(is_parked(&harness));

    let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        super::Device::handle_event(&Event::UpdateAutoFrontlight, hub, bus, rq, context, runtime)
    });
    assert_eq!(outcome, EventOutcome::Handled);

    let actual = harness.context.device.frontlight().levels();
    assert_eq!(actual.intensity, LightLevel::off());
    assert_eq!(actual.warmth, LightLevel::off());
    let saved = harness.context.settings.frontlight_levels;
    assert_eq!(saved.intensity, expected.intensity);
    assert_eq!(saved.warmth, expected.warmth);
}
