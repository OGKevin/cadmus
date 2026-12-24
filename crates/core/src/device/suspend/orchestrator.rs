//! Explicit suspend cycle orchestration (Classic and DeepIdle).
//!
//! Phase diagram, function roles, and kind vs opportunistic soft nap are
//! documented on the parent [`crate::device::suspend`] module. This submodule
//! implements the handlers.
//!
//! # Auto Suspend via RTC
//!
//! Auto Suspend is scheduled as [`AlarmType::AutoSuspend`] on the device RTC
//! Activity calls [`crate::device::reschedule_auto_suspend_alarm`]; when the IRQ listener
//! claims the alarm it emits [`Event::RtcAlarmFired`], which calls
//! [`start_cycle_from_auto`]. Monotonic idle (`Instant::elapsed`) is not
//! authoritative: soft sleep does not advance it, so the wall-clock RTC
//! deadline is the idle source of truth.

use super::cycle::{DeepIdleWaitState, SuspendCycle, SuspendKind, SuspendPhase};
use super::helpers::is_suspend_active;
use super::wake::{self, PollResult};
use super::{PREPARE_SUSPEND_WAIT_DELAY, SUSPEND_WAIT_DELAY};
use crate::AlarmType;
#[cfg(target_os = "linux")]
use crate::chrono::{DateTime, Utc};
use crate::chrono::{Duration as ChronoDuration, Local, Timelike};
use crate::device::battery::Battery;
use crate::device::inhibitor::{
    Kind, SoftSuspendName, WakeLockPauseOutcome, WakeLockResumeOutcome,
};
use crate::device::leds::{LedPattern, LedPriority};
#[cfg(target_os = "linux")]
use crate::device::linux::interrupts::InterruptSnapshot;
use crate::device::power::PowerManager;
use crate::device::rtc::{
    AlarmManager, EnsureAlarmOutcome, HardwareWakeAlarm, PastDueAction, PreSleepAlarms, Rtc,
};
use crate::device::soft_suspend::SoftSuspendBackend as _;
use crate::device::soft_suspend::mode::AutosleepMode;
use crate::device::{
    AppContext, DeviceRuntime, DeviceTask, DeviceTaskId, EventOutcome, ExitStatus, HistoryItem,
    reschedule_auto_suspend_alarm, schedule_device_task,
};
use crate::device::{DeviceHardware as _, DeviceIdentity as _};
use crate::framebuffer::Framebuffer as _;
use crate::framebuffer::UpdateMode;
use crate::frontlight::Frontlight as _;
use crate::settings::IntermKind;
use crate::settings::WifiMode;
use crate::view::common::locate;
use crate::view::intermission::Intermission;
use crate::view::{Event, Hub, RenderData, RenderQueue, View, broadcast_suspend, wait_for_all};
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const DEEP_IDLE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Poll interval while a suspend is parked.
///
/// A parked cycle only watches for a Full inhibition lease acquired by a
/// worker thread, which reaches the orchestrator by no other suspend event;
/// one second reacts promptly without the active wait's 100 ms polling cost.
const PARKED_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Bounded retries after a sleep entry was blocked by a lease that was gone by
/// the time the caller handled the outcome.
///
/// A transient release between the commit's check and the handler must retry
/// the entry rather than leave the cycle stuck, but a lease flapping around
/// that check must not spin the main loop forever.
const KERNEL_SLEEP_RELEASED_RETRY_CAP: u32 = 3;

/// Name of the parked status-LED command; re-parking replaces it instead of stacking guards.
const PARKED_LED_NAME: &str = "suspend-parked";

/// Upper bound for `/sys/power/wakeup_count` reads in refusal diagnostics.
///
/// The kernel can block that node while a wakeup event is in progress; a
/// stalled diagnostic read must not extend a failing suspend cycle.
const POWER_NODE_READ_TIMEOUT: Duration = Duration::from_millis(100);

/// Consecutive deep-idle wait timeouts before falling back to Classic suspend.
///
/// `/sys/power/autosleep` has no error channel, so a kernel refusal only shows
/// up as the 30 s wait timeout. Retrying forever keeps the device awake; after
/// this many refusals the cycle disarms autosleep and hands over to the
/// Classic path, whose errno reaches the log and whose WakeDebounce re-sleep
/// owns any further retries.
const DEEP_IDLE_TIMEOUT_RETRY_CAP: u32 = 3;

/// Origin of a deferred suspend so a release flush can pick the right path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferredSuspend {
    Auto,
    Explicit,
}

fn queue_deferred_suspend(context: &mut AppContext, origin: DeferredSuspend) {
    if context.deferred_suspend == Some(DeferredSuspend::Explicit) {
        return;
    }
    context.deferred_suspend = Some(origin);
}

/// Acquires the deep-idle cycle lease when retrying after a poll timeout.
async fn arm_deep_idle_lease(context: &mut AppContext) -> bool {
    if !context
        .suspend
        .as_ref()
        .is_some_and(|c| c.kind == SuspendKind::DeepIdle)
    {
        return false;
    }
    if context
        .suspend
        .as_ref()
        .is_some_and(|c| c.holds_cycle_lease())
    {
        return true;
    }
    match context
        .inhibitor
        .acquire(Kind::SoftSuspend, SoftSuspendName::DeepIdle)
        .await
    {
        Ok(lease) => {
            if let Some(cycle) = context.suspend.as_mut() {
                cycle.cycle_lease = Some(lease);
            }
            true
        }
        Err(error) => {
            tracing::error!(
                error = %error,
                soft_suspend_lease = %SoftSuspendName::DeepIdle,
                "failed to acquire deep-idle cycle lease"
            );
            false
        }
    }
}

/// Restores the shared `cadmus` wake lock when the current sleep leg still
/// owns suppression, re-acquiring it while any SoftSuspend holder remains.
///
/// Classic legs restore their wake lock inside `run_classic_commit`.
/// A failed restore is surfaced, never treated as a successful one.
async fn restore_wake_lock(context: &mut AppContext) {
    let owned = context
        .suspend
        .as_mut()
        .is_some_and(|cycle| cycle.wake_lock_epoch.take().is_some());
    if !owned {
        return;
    }
    match context.inhibitor.resume_soft_suspend_wake_lock().await {
        WakeLockResumeOutcome::Restored | WakeLockResumeOutcome::Unheld => {}
        WakeLockResumeOutcome::RestoreFailed | WakeLockResumeOutcome::WorkerFailed => {
            tracing::error!("soft-suspend wake-lock restore failed");
        }
    }
}

/// Drops the cycle lease, restores its saved autosleep mode, disarms kernel
/// deep idle, and releases this leg's wake-lock suppression.
async fn leave_deep_idle(context: &mut AppContext) {
    if context.suspend.is_none() {
        return;
    }
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.cycle_lease = None;
    }
    if let Some(restore) = context
        .suspend
        .as_mut()
        .and_then(|cycle| cycle.deep_idle_restore.take())
        && let Err(error) = context.inhibitor.set_mode(restore).await
    {
        tracing::error!(error = %error, "failed to restore autosleep mode after deep idle");
    }
    match context.device.power_manager() {
        Ok(power) => {
            if let Err(error) = power.disarm_deep_idle().await {
                tracing::error!(error = %error, "Failed to disarm deep idle");
            }
        }
        Err(error) => {
            tracing::error!(error = %error, "power_manager() failed while leaving deep idle");
        }
    }
    restore_wake_lock(context).await;
}

/// Leaves deep idle for a retry while the cycle lease stays held.
///
/// Restoring the user's autosleep mode without any holder would let the system
/// sleep before the retry has armed deep idle again.
async fn leave_deep_idle_keeping_lease(context: &mut AppContext) {
    let cycle_lease = context
        .suspend
        .as_mut()
        .and_then(|cycle| cycle.cycle_lease.take());
    leave_deep_idle(context).await;
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.cycle_lease = cycle_lease;
    }
}

/// Holds a suspend at the kernel-sleep boundary while a KernelSleep lease is active.
///
/// Everything before that boundary stays as prepared: the sleep screen, frontlight
/// and Wi-Fi are untouched. `None` means no lease is held and the caller continues
/// into its normal sleep path; `Some` means sleep entry is handled, including a
/// power-off exit from the pre-sleep alarms.
async fn park_if_kernel_sleep_held(
    hub: &Hub,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> Option<EventOutcome> {
    if !context.inhibitor.kernel_sleep_active() {
        return None;
    }
    if context.suspend.is_none() {
        tracing::warn!("refusing suspend entry while a Kernel sleep inhibition lease is active");
        return Some(EventOutcome::Handled);
    }

    tracing::info!("parking suspend while a Kernel sleep inhibition lease is active");
    leave_deep_idle(context).await;
    cancel_suspend_rtcs(context).await;
    runtime
        .tasks
        .retain(|task| task.id != DeviceTaskId::PollDeepIdleWait);
    if let Some(outcome) = schedule_alarms_before_sleep(context, runtime).await {
        return Some(outcome);
    }

    let kind = if context.inhibitor.mode().is_armed() {
        SuspendKind::DeepIdle
    } else {
        SuspendKind::Classic
    };
    let led = context
        .status_led
        .install(PARKED_LED_NAME, LedPriority::Parked, LedPattern::SolidOn);
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.kind = kind;
        cycle.consecutive_deep_idle_timeouts = 0;
        cycle.parked_led = Some(led);
        cycle.phase = SuspendPhase::Parked;
    }
    schedule_device_task(
        DeviceTaskId::PollDeepIdleWait,
        Event::PollDeepIdleWait,
        PARKED_POLL_INTERVAL,
        hub,
        runtime.tasks,
    );
    Some(EventOutcome::Handled)
}

/// Cancels one batch of logical alarms in a single offloaded RTC transaction.
async fn cancel_alarms<const N: usize>(context: &AppContext, alarms: [AlarmType; N]) {
    let Some(alarm_manager) = context.alarm_manager.as_ref().cloned() else {
        return;
    };
    crate::device::rtc::alarm_transaction(&alarm_manager, async move |mut manager| {
        for alarm in alarms {
            if let Err(error) = manager.cancel_alarm(alarm).await {
                tracing::error!(error = %error, ?alarm, "failed to cancel alarm");
            }
        }
    })
    .await;
}

/// Schedules one relative alarm within a blocking-pool RTC transaction.
async fn schedule_alarm_in(context: &AppContext, alarm: AlarmType, duration: ChronoDuration) {
    let Some(alarm_manager) = context.alarm_manager.as_ref().cloned() else {
        return;
    };
    crate::device::rtc::alarm_transaction(&alarm_manager, async move |mut manager| {
        if let Err(error) = manager.schedule_in(alarm, duration).await {
            tracing::error!(error = %error, ?alarm, "failed to schedule alarm");
        }
    })
    .await;
}

async fn cancel_auto_suspend_alarm(context: &AppContext) {
    cancel_alarms(context, [AlarmType::AutoSuspend]).await;
}

async fn schedule_wake_debounce_alarm(context: &AppContext) {
    schedule_alarm_in(
        context,
        AlarmType::WakeDebounce,
        ChronoDuration::from_std(SUSPEND_WAIT_DELAY)
            .unwrap_or_else(|_| ChronoDuration::seconds(15)),
    )
    .await;
}

async fn cancel_wake_debounce_alarm(context: &AppContext) {
    cancel_alarms(context, [AlarmType::WakeDebounce]).await;
}

async fn schedule_suspend_alarm(context: &AppContext, delay: std::time::Duration) {
    schedule_alarm_in(
        context,
        AlarmType::Suspend,
        ChronoDuration::from_std(delay).unwrap_or_else(|_| ChronoDuration::seconds(15)),
    )
    .await;
}

async fn cancel_suspend_alarm(context: &AppContext) {
    cancel_alarms(context, [AlarmType::Suspend]).await;
}

/// True while Suspend or WakeDebounce RTC alarms are pending.
pub(crate) async fn is_suspend_rtc_pending(context: &AppContext) -> bool {
    is_suspend_rtc_pending_in(context.alarm_manager.as_ref().cloned()).await
}

/// The shared alarm manager a context of device `D` holds.
type AlarmArcs<R> = std::sync::Arc<tokio::sync::Mutex<AlarmManager<R>>>;

/// True while Suspend or WakeDebounce RTC alarms are pending in `alarm_manager`.
///
/// The shared manager means the query shares hardware worker contention with
/// schedules and cancels, so it uses the same offloaded transaction boundary.
pub(crate) async fn is_suspend_rtc_pending_in<R: Rtc + Send + Sync + 'static>(
    alarm_manager: Option<AlarmArcs<R>>,
) -> bool {
    let Some(alarm_manager) = alarm_manager else {
        return false;
    };
    crate::device::rtc::alarm_transaction(&alarm_manager, async move |manager| {
        manager.has_alarm(AlarmType::Suspend) || manager.has_alarm(AlarmType::WakeDebounce)
    })
    .await
    .unwrap_or(false)
}

/// Cancels Suspend and WakeDebounce RTC alarms together.
pub(in crate::device::suspend) async fn cancel_suspend_rtcs(context: &mut AppContext) {
    cancel_alarms(context, [AlarmType::Suspend, AlarmType::WakeDebounce]).await;
}

/// Handles PrepareSuspend / Suspend / PollDeepIdleWait / suspend RTC alarms.
///
/// Event routing maps onto the phase machine documented at the module root:
/// `PrepareSuspend` → [`prepare_for_sleep`], `Suspend` / Suspend RTC →
/// [`enter_sleep`], `PollDeepIdleWait` → deep-idle poll.
pub(crate) async fn handle_event(
    event: &Event,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    match event {
        Event::PrepareSuspend => prepare_for_sleep(hub, bus, rq, context, runtime).await,
        Event::Suspend => enter_sleep(hub, bus, rq, context, runtime).await,
        Event::PollDeepIdleWait => poll_deep_idle_wait(hub, bus, rq, context, runtime).await,
        Event::RtcAlarmFired(alarm_type) => {
            handle_rtc_alarm_fired(*alarm_type, hub, bus, rq, context, runtime).await
        }
        Event::InhibitCleared(kind) => {
            handle_inhibit_cleared(*kind, context, hub, bus, rq, runtime).await
        }
        Event::ClearDeferredSuspend => handle_clear_deferred_suspend(context),
        _ => EventOutcome::Unhandled,
    }
}

/// Clears a queued deferred suspend intent without starting a cycle.
///
/// Used when the deferred sleep must not run: OTA reboot
/// ([`Event::ClearDeferredSuspend`])
/// and user activity ([`crate::device::reschedule_auto_suspend_alarm`]).
/// Returns whether a flag was actually cleared.
pub(crate) fn clear_deferred_suspend(context: &mut AppContext, reason: &'static str) -> bool {
    if context.deferred_suspend.take().is_none() {
        return false;
    }
    tracing::debug!(reason, "cleared deferred suspend intent");
    true
}

/// Drops deferred suspend without flushing (OTA success before reboot).
///
/// Does not re-arm [`AlarmType::AutoSuspend`]; that needs a later
/// [`crate::device::reschedule_auto_suspend_alarm`].
fn handle_clear_deferred_suspend(context: &mut AppContext) -> EventOutcome {
    clear_deferred_suspend(context, "ota_reboot");
    EventOutcome::Handled
}

/// Flushes a deferred suspend intent when the last guard of `kind` is released.
///
/// Posted through [`Event::InhibitCleared`] by the last-release notifier of
/// that kind (see `Inhibitor::set_full_release_notifier` and
/// `Inhibitor::set_sleep_release_notifier`).
///
/// [`Kind::Full`] flushes either origin: an Explicit intent runs
/// [`start_cycle`] even while Sleep is held, an Auto intent goes through
/// [`start_cycle_from_auto`], which re-defers while another gate remains.
/// [`Kind::Sleep`] flushes only a Deferred Auto Suspend; a deferred Explicit
/// suspend stays queued for the Full release. The intent is taken before the
/// start call: a start ignored because a cycle is already in flight drops it,
/// and that cycle's end ([`finish_cycle`]) re-arms the
/// timer; a start deferred by a held Full or Sleep inhibition lease queues it again.
///
/// [`Kind::KernelSleep`] resumes a parked cycle only when no other lease is
/// still held; its release outside a parked cycle is a no-op.
async fn handle_inhibit_cleared(
    kind: Kind,
    context: &mut AppContext,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if kind == Kind::KernelSleep {
        if !context
            .suspend
            .as_ref()
            .is_some_and(SuspendCycle::is_parked)
            || context.inhibitor.kernel_sleep_active()
        {
            return EventOutcome::Handled;
        }
        if let Some(cycle) = context.suspend.as_mut() {
            cycle.parked_led = None;
        }
        runtime
            .tasks
            .retain(|task| task.id != DeviceTaskId::PollDeepIdleWait);
        return reenter_sleep(hub, bus, rq, context, runtime).await;
    }
    let reason = match kind {
        Kind::Full => "full_inhibit_cleared",
        Kind::Sleep => "sleep_inhibit_cleared",
        Kind::SoftSuspend => "soft_suspend_inhibit_cleared",
        Kind::KernelSleep => "kernel_sleep_inhibit_cleared",
    };
    let origin = match (kind, context.deferred_suspend) {
        (Kind::Full, _) => context.deferred_suspend.take(),
        (Kind::Sleep, Some(DeferredSuspend::Auto)) => context.deferred_suspend.take(),
        (Kind::Sleep | Kind::SoftSuspend | Kind::KernelSleep, _) => None,
    };
    if let Some(origin) = origin {
        tracing::debug!(reason, ?origin, "flushing deferred suspend");
        start_cycle_with_origin(
            origin,
            context,
            runtime.view.as_mut(),
            hub,
            bus,
            rq,
            runtime.tasks,
        )
        .await;
    }
    EventOutcome::Handled
}

/// Dispatches suspend-related RTC IRQ alarms onto phase handlers.
async fn handle_rtc_alarm_fired(
    alarm_type: AlarmType,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    match alarm_type {
        AlarmType::AutoSuspend => handle_auto_suspend_fired(hub, bus, rq, context, runtime).await,
        AlarmType::Suspend => enter_sleep(hub, bus, rq, context, runtime).await,
        AlarmType::WakeDebounce => handle_wake_debounce_fired(hub, bus, rq, context, runtime).await,
        AlarmType::AutoPowerOff => {
            if context.inhibitor.full_active() {
                return EventOutcome::Handled;
            }
            show_power_off_intermission(
                context,
                runtime.view.as_mut(),
                runtime.history,
                runtime.updating,
            )
            .await;
            EventOutcome::Exit(ExitStatus::PowerOff)
        }
        AlarmType::CalendarUpdate => {
            handle_calendar_update_continue_cycle(hub, bus, rq, context, runtime).await
        }
    }
}

/// Log-friendly name of a cycle phase.
///
/// The `Debug` form of [`SuspendPhase::InSleep`] embeds the deep-idle anchors
/// and pre-sleep alarms, which would bury the phase in a one-line warning.
fn phase_label(phase: &SuspendPhase) -> &'static str {
    match phase {
        SuspendPhase::Preparing => "preparing",
        SuspendPhase::ArmingSleep => "arming_sleep",
        SuspendPhase::InSleep { .. } => "in_sleep",
        SuspendPhase::Parked => "parked",
        SuspendPhase::PostWakeDebounce => "post_wake_debounce",
    }
}

/// Auto Suspend idle deadline fired; starts a cycle unless USB-shared or already suspending.
///
/// A deadline that comes due during a sleep cycle is ignored instead of
/// re-armed: re-arming it would keep the device in a wake/sleep loop while
/// nobody uses it. [`finish_cycle`] restarts the delay once the cycle ends.
async fn handle_auto_suspend_fired(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if context.settings.auto_suspend <= 0.0 {
        return EventOutcome::Handled;
    }

    if context.shared {
        reschedule_auto_suspend_alarm(context).await;
        return EventOutcome::Handled;
    }

    if is_suspend_active(context, runtime.tasks).await {
        tracing::warn!(
            phase = context.suspend.as_ref().map(|cycle| phase_label(&cycle.phase)),
            alarm_at = %Local::now(),
            "Auto Suspend came due during a sleep cycle; ignoring"
        );
        return EventOutcome::Handled;
    }

    start_cycle_from_auto(context, runtime.view.as_mut(), hub, bus, rq, runtime.tasks).await;
    EventOutcome::Handled
}

/// WakeDebounce window expired; re-enters sleep when not USB-shared.
async fn handle_wake_debounce_fired(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    cancel_wake_debounce_alarm(context).await;
    if context.shared {
        return EventOutcome::Handled;
    }
    reenter_sleep(hub, bus, rq, context, runtime).await
}

/// Rebuilds the calendar intermission widget when [`AlarmType::CalendarUpdate`] fires.
async fn refresh_calendar_intermission(
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    if context.settings.intermissions[IntermKind::Suspend]
        != crate::settings::IntermissionDisplay::Calendar
    {
        return;
    }
    tracing::debug!("CalendarUpdate alarm fired; refreshing calendar intermission");
    if let Some(index) = locate::<Intermission>(runtime.view.as_mut()) {
        runtime.view.children_mut().remove(index);
        tracing::debug!("old calendar intermission removed");
    }
    let interm = Intermission::new(
        context.device.framebuffer().rect(),
        IntermKind::Suspend,
        context,
    )
    .await;
    rq.add(RenderData::new(
        interm.id(),
        *interm.rect(),
        crate::framebuffer::UpdateMode::Full,
    ));
    runtime.view.children_mut().push(Box::new(interm));
}

/// Seconds until the next five-minute wall-clock boundary (+ one second skew).
fn seconds_until_next_five_minute_boundary(now: &impl Timelike) -> i64 {
    let seconds_into_current_5min = (now.minute() as i64 % 5) * 60 + now.second() as i64;
    300 - seconds_into_current_5min + 1
}

/// Schedules [`AlarmType::CalendarUpdate`] for calendar intermission refresh during suspend.
///
/// Computes seconds to the next 5-minute boundary from system [`Local`] (calendar
/// UI clock), then arms a relative RTC alarm for that duration.
async fn schedule_next_calendar_update(context: &AppContext) {
    if context.settings.intermissions[IntermKind::Suspend]
        != crate::settings::IntermissionDisplay::Calendar
    {
        return;
    }
    let Some(alarm_manager) = context.alarm_manager.as_ref().cloned() else {
        return;
    };
    let duration = ChronoDuration::seconds(seconds_until_next_five_minute_boundary(&Local::now()));
    crate::device::rtc::alarm_transaction(&alarm_manager, async move |mut alarm_manager| {
        alarm_manager
            .ensure_scheduled(
                AlarmType::CalendarUpdate,
                duration,
                PastDueAction::Reschedule,
            )
            .await
            .map_err(
                |error| tracing::error!(error = %error, "Can't schedule calendar update alarm"),
            )
            .ok();
    })
    .await;
}

/// CalendarUpdate fired during suspend; refresh UI and re-enter sleep.
async fn handle_calendar_update_continue_cycle(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    refresh_calendar_intermission(rq, context, runtime).await;
    schedule_next_calendar_update(context).await;
    if context.shared {
        return EventOutcome::Handled;
    }
    reenter_sleep(hub, bus, rq, context, runtime).await
}

/// Re-enter sleep after WakeDebounce, CalendarUpdate, or KernelSleep release.
///
/// The cycle keeps its kind; parking re-picks it before a release re-enters
/// here. A parked cycle drops its LED first; if a KernelSleep lease is still
/// held, [`enter_sleep`] parks it again.
async fn reenter_sleep(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    let kind = context.suspend.as_ref().map(|c| c.kind).unwrap_or_else(|| {
        if context.inhibitor.mode().is_armed() {
            SuspendKind::DeepIdle
        } else {
            SuspendKind::Classic
        }
    });
    cancel_suspend_rtcs(context).await;
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.parked_led = None;
        cycle.phase = SuspendPhase::ArmingSleep;
    }
    if kind == SuspendKind::DeepIdle && !arm_deep_idle_lease(context).await {
        tracing::error!("deep idle reentry failed: could not acquire cycle lease");
        finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
        return EventOutcome::Handled;
    }
    Box::pin(enter_sleep(hub, bus, rq, context, runtime)).await
}

/// Shared prepare teardown, then arm Classic Suspend RTC or enter DeepIdle sleep.
///
/// Advances phase to [`SuspendPhase::ArmingSleep`]. DeepIdle calls
/// [`enter_sleep`] immediately; Classic schedules [`AlarmType::Suspend`].
async fn prepare_for_sleep(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    runtime
        .tasks
        .retain(|task| task.id != DeviceTaskId::PrepareSuspend);
    wait_for_all(runtime.updating, context).await;
    if let Some(settings_manager) = runtime.settings_manager {
        settings_manager
            .save(&context.settings)
            .await
            .map_err(|error| tracing::error!(error = %error, "Can't save settings"))
            .ok();
    }

    if context.settings.frontlight {
        context.settings.frontlight_levels = context.device.frontlight().levels();
        if let Err(error) = context.device.frontlight_mut().turn_off().await {
            tracing::error!(error = %error, "failed to turn off frontlight for suspend");
        }
    }
    context.wifi_session.set_desired_radio_on(false);
    context.wifi_session.next_reconcile_generation();
    runtime
        .tasks
        .retain(|task| task.id != DeviceTaskId::WifiReconcile);
    if context.settings.wifi != crate::settings::WifiMode::Off {
        if let Err(error) = context.wifi_session.disable_radio().await {
            tracing::error!(error = %error, "Failed to disable WiFi on suspend");
        }
        context.online = false;
    }

    let kind = context.suspend.as_ref().map(|c| c.kind);
    match kind {
        Some(SuspendKind::DeepIdle) => {
            if let Some(cycle) = context.suspend.as_mut() {
                cycle.phase = SuspendPhase::ArmingSleep;
            }
            enter_sleep(hub, bus, rq, context, runtime).await
        }
        Some(SuspendKind::Classic) => {
            if let Some(cycle) = context.suspend.as_mut() {
                cycle.phase = SuspendPhase::ArmingSleep;
            }
            schedule_suspend_alarm(context, SUSPEND_WAIT_DELAY).await;
            EventOutcome::Handled
        }
        None => {
            schedule_suspend_alarm(context, SUSPEND_WAIT_DELAY).await;
            EventOutcome::Handled
        }
    }
}

/// Enter kernel sleep for the active cycle (or refuse a stray classic Suspend).
///
/// This is **not** how callers start suspend — use [`start_cycle`] first.
/// Handles [`Event::Suspend`] and [`AlarmType::Suspend`]:
/// - Full or a KernelSleep lease → abort or park before kernel sleep
/// - DeepIdle → start non-blocking wait ([`SuspendPhase::InSleep`])
/// - Classic → commit task runs `prepare_suspend`, then `power.suspend` /
///   `resume` under the Full gate, then post-wake debounce
/// - Already `InSleep`, `PostWakeDebounce` or `Parked` → ignore
/// - No cycle + soft armed → refuse classic (do not invent a cycle)
async fn enter_sleep(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    cancel_suspend_alarm(context).await;

    if let Some(cycle) = context.suspend.as_ref()
        && cycle.is_in_sleep_or_debounce()
    {
        tracing::debug!(
            kind = ?cycle.kind,
            in_sleep_or_debounce = cycle.is_in_sleep_or_debounce(),
            "ignoring Suspend during in-sleep or post-wake debounce"
        );
        return EventOutcome::Handled;
    }

    if context.inhibitor.full_active() {
        if context.suspend.is_some() {
            tracing::warn!(
                "Full inhibition lease acquired during suspend cycle; aborting kernel sleep"
            );
            finish_blocked_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
        } else {
            tracing::warn!("refusing suspend entry while a Full inhibition lease is active");
        }
        return EventOutcome::Handled;
    }

    if context
        .suspend
        .as_ref()
        .is_some_and(SuspendCycle::is_parked)
    {
        tracing::debug!(phase = "parked", "ignoring Suspend while parked");
        return EventOutcome::Handled;
    }

    if let Some(outcome) = park_if_kernel_sleep_held(hub, context, runtime).await {
        return outcome;
    }

    if let Some(SuspendKind::DeepIdle) = context.suspend.as_ref().map(|c| c.kind) {
        if let Some(outcome) = schedule_alarms_before_sleep(context, runtime).await {
            return outcome;
        }
        return start_deep_idle_wait(hub, rq, context, runtime).await;
    }

    if context.suspend.is_none() && context.inhibitor.mode().is_armed() {
        tracing::error!(
            "refusing classic suspend while soft-suspend is armed without an explicit cycle"
        );
        log_soft_suspend_holders(context, "classic suspend refused while soft-suspend armed");
        reschedule_auto_suspend_alarm(context).await;
        return EventOutcome::Handled;
    }

    if locate::<Intermission>(runtime.view.as_ref()).is_none() {
        return EventOutcome::Handled;
    }

    if let Some(outcome) = schedule_alarms_before_sleep(context, runtime).await {
        return outcome;
    }

    let mut released_retries: u32 = 0;
    loop {
        match perform_suspend_resume(hub, context, runtime).await {
            ClassicSuspendOutcome::NotSlept => {
                if let Some(cycle) = context.suspend.as_mut() {
                    cycle.phase = SuspendPhase::PostWakeDebounce;
                }
                schedule_wake_debounce_alarm(context).await;
                return EventOutcome::Handled;
            }
            ClassicSuspendOutcome::BlockedByFull => {
                finish_blocked_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
                return EventOutcome::Handled;
            }
            blocked @ (ClassicSuspendOutcome::BlockedByKernelSleep
            | ClassicSuspendOutcome::BlockedByExternalPower) => {
                if matches!(blocked, ClassicSuspendOutcome::BlockedByExternalPower) {
                    super::external_power::hold_external_power_lease(context).await;
                }
                if let Some(outcome) = park_if_kernel_sleep_held(hub, context, runtime).await {
                    return outcome;
                }
                released_retries += 1;
                if released_retries >= KERNEL_SLEEP_RELEASED_RETRY_CAP {
                    tracing::error!(
                        retries = released_retries,
                        "Classic sleep blocked by a released Kernel sleep lease too often"
                    );
                    finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
                    return EventOutcome::Handled;
                }
            }
            ClassicSuspendOutcome::Slept => {
                if abort_cycle_for_full_inhibit(
                    context,
                    runtime.tasks,
                    runtime.view.as_mut(),
                    hub,
                    rq,
                )
                .await
                {
                    return EventOutcome::Handled;
                }
                super::external_power::sync_external_power_lease(context).await;
                schedule_wake_debounce_alarm(context).await;
                if let Some(cycle) = context.suspend.as_mut() {
                    cycle.phase = SuspendPhase::PostWakeDebounce;
                }
                return handle_post_wake(hub, bus, rq, context, runtime).await;
            }
        }
    }
}

/// Arms AutoPowerOff and CalendarUpdate RTC alarms before kernel sleep; may exit for power-off.
///
/// AutoPowerOff scheduling and its wake-time read/reprogram run as one RTC
/// transaction on the blocking pool, awaiting it before entering sleep.
async fn schedule_alarms_before_sleep(
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> Option<EventOutcome> {
    let alarm_manager = context.alarm_manager.as_ref().cloned()?;

    enum AlarmStep {
        Proceed,
        PowerOff,
    }

    let power_off_days = context.settings.auto_power_off;
    let step = crate::device::rtc::alarm_transaction(&alarm_manager, async move |mut alarms| {
        if power_off_days <= 0.0 {
            AlarmStep::Proceed
        } else {
            let duration =
                crate::device::auto_suspend::secs_to_chrono_duration(power_off_days * 86_400.0);
            match alarms
                .ensure_scheduled(AlarmType::AutoPowerOff, duration, PastDueAction::Cancel)
                .await
            {
                Ok(EnsureAlarmOutcome::PastDue) => AlarmStep::PowerOff,
                Ok(_) => AlarmStep::Proceed,
                Err(error) => {
                    tracing::error!(error = %error, "Can't schedule auto power off alarm");
                    AlarmStep::Proceed
                }
            }
        }
    })
    .await
    .unwrap_or(AlarmStep::Proceed);

    if matches!(step, AlarmStep::PowerOff) {
        tracing::info!("AutoPowerOff alarm is past due, powering off");
        show_power_off_intermission(
            context,
            runtime.view.as_mut(),
            runtime.history,
            runtime.updating,
        )
        .await;
        return Some(EventOutcome::Exit(ExitStatus::PowerOff));
    }

    schedule_next_calendar_update(context).await;

    None
}

/// Reads the hardware wake-alarm slot through the device's own RTC handle.
///
/// The device hands out the same handle the manager wraps, so this never takes
/// the alarm-manager lock and cannot contend with the IRQ listener.
async fn read_wake_alarm(context: &AppContext) -> HardwareWakeAlarm {
    match context.device.rtc() {
        Ok(rtc) => rtc.wake_alarm().await,
        Err(error) => {
            tracing::debug!(error = %error, "wake alarm read skipped: no RTC");
            HardwareWakeAlarm::default()
        }
    }
}

/// Captures the hardware and Cadmus alarm state that deep-idle entry leaves in place.
///
/// The manager lock covers only the schedule read; the hardware slot is read
/// through [`read_wake_alarm`].
async fn capture_pre_sleep_alarms(context: &AppContext) -> PreSleepAlarms {
    let (cadmus, rearm_step) = match context.alarm_manager.as_ref().cloned() {
        Some(alarms) => crate::device::rtc::alarm_transaction(&alarms, async move |manager| {
            (manager.next_scheduled_alarm().await, manager.rearm_step())
        })
        .await
        .unwrap_or((None, None)),
        None => (None, None),
    };
    PreSleepAlarms {
        hardware: read_wake_alarm(context).await,
        cadmus,
        rearm_step,
    }
}

#[cfg(target_os = "linux")]
async fn read_interrupts(context: &mut AppContext) -> Option<String> {
    #[cfg(test)]
    {
        context.deep_idle_interrupts_inject.pop_front().flatten()
    }
    #[cfg(not(test))]
    {
        let _ = context;
        crate::device::linux::interrupts::read_interrupts().await
    }
}

#[cfg(target_os = "linux")]
async fn read_interrupt_snapshot(context: &mut AppContext) -> Option<Arc<InterruptSnapshot>> {
    let raw = read_interrupts(context).await?;
    InterruptSnapshot::parse(&raw).map(Arc::new)
}

/// Slack allowed between a programmed alarm instant and the recorded wake.
///
/// RTC registers and the kernel's alarm slot both resolve to whole seconds, and
/// the deep-idle wait polls every [`DEEP_IDLE_POLL_INTERVAL`].
#[cfg(target_os = "linux")]
const WAKE_INSTANT_TOLERANCE_SECS: i64 = 5;

/// What the pre-sleep alarm state and the interrupt sample say about a wake.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WakeClassification {
    /// The power key raised the wake.
    UserPowerButton,
    /// The sleep cover was opened before the wake was classified.
    UserSleepCover,
    /// A logical alarm was due when the device woke.
    AlarmDue(AlarmType),
    /// The programmed hardware time was a planned re-arm step.
    AlarmRearm,
    /// The RTC raised an interrupt with no alarm due and no re-arm step.
    RtcFiredEarly { requested: DateTime<Utc> },
    /// Nothing identified the cause.
    Unknown,
}

/// Classifies a wake from the pre-sleep capture and the interrupt sample.
///
/// The order matches causality: a held power key or an opened cover is input the
/// user gave, a due alarm or a reached re-arm step is an alarm Cadmus planned,
/// and only an RTC interrupt without either is evidence the chip fired early.
#[cfg(target_os = "linux")]
fn classify_wake(
    pre_sleep: PreSleepAlarms,
    wake_time: DateTime<Utc>,
    power_key_irq_moved: bool,
    cover_opened: bool,
    rtc_irq_moved: bool,
) -> WakeClassification {
    if power_key_irq_moved {
        return WakeClassification::UserPowerButton;
    }
    if cover_opened {
        return WakeClassification::UserSleepCover;
    }

    let due_by = wake_time + ChronoDuration::seconds(WAKE_INSTANT_TOLERANCE_SECS);
    if let Some((alarm_type, requested)) = pre_sleep.cadmus
        && due_by >= requested
    {
        return WakeClassification::AlarmDue(alarm_type);
    }
    if pre_sleep.rearm_step.is_some_and(|step| due_by >= step) {
        return WakeClassification::AlarmRearm;
    }
    if rtc_irq_moved
        && let Some(requested) = requested_alarm_time(pre_sleep)
        && due_by < requested
    {
        return WakeClassification::RtcFiredEarly { requested };
    }

    WakeClassification::Unknown
}

/// Returns the instant the earliest logical alarm was requested for.
///
/// Falls back to the programmed hardware time when the logical schedule was
/// empty, which is all an RTC-only wake can report.
#[cfg(target_os = "linux")]
fn requested_alarm_time(pre_sleep: PreSleepAlarms) -> Option<DateTime<Utc>> {
    pre_sleep
        .cadmus
        .map(|(_, wake_time)| wake_time)
        .or(match pre_sleep.hardware {
            HardwareWakeAlarm::Armed(wake_time) => Some(wake_time),
            HardwareWakeAlarm::Disabled | HardwareWakeAlarm::Unavailable => None,
        })
}

/// Whether an interrupt action name belongs to the power key.
///
/// Kobo devices report the PMIC power key as `bd71828_pwrkey`; the fragment
/// also matches a generic `power`/`power-key` action.
#[cfg(target_os = "linux")]
fn is_power_key_irq(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("pwrkey") || name.contains("power")
}

/// Whether an interrupt action name belongs to the RTC.
#[cfg(target_os = "linux")]
fn is_rtc_irq(name: &str) -> bool {
    name.to_ascii_lowercase().contains("rtc")
}

/// Emits the one classification line for a wake, plus the early-fire warning.
#[cfg(target_os = "linux")]
fn log_wake_classification(
    classification: WakeClassification,
    pre_sleep: PreSleepAlarms,
    wake_time: DateTime<Utc>,
    rtc_name: Option<&str>,
) {
    match classification {
        WakeClassification::UserPowerButton => {
            tracing::info!(wake = "user", cause = "power button", "Wake classified");
        }
        WakeClassification::UserSleepCover => {
            tracing::info!(wake = "user", cause = "sleep cover", "Wake classified");
        }
        WakeClassification::AlarmDue(alarm_type) => {
            tracing::info!(
                wake = "unattended",
                cause = "alarm",
                alarm_type = ?alarm_type,
                "Wake classified"
            );
        }
        WakeClassification::AlarmRearm => {
            let remaining_secs = pre_sleep
                .cadmus
                .map(|(_, requested)| requested.signed_duration_since(wake_time).num_seconds());
            tracing::info!(
                wake = "unattended",
                cause = "alarm re-arm",
                remaining_secs = ?remaining_secs,
                "Wake classified"
            );
        }
        WakeClassification::RtcFiredEarly { requested } => {
            tracing::info!(
                wake = "unattended",
                cause = "rtc interrupt",
                "Wake classified"
            );
            tracing::warn!(
                rtc_name = rtc_name.unwrap_or("unknown"),
                requested = %requested,
                wake_time = %wake_time,
                difference_secs = requested.signed_duration_since(wake_time).num_seconds(),
                "RTC fired early"
            );
        }
        WakeClassification::Unknown => {
            tracing::info!(wake = "unattended", cause = "unknown", "Wake classified");
        }
    }
}

/// Emits the kernel wake source, alarm comparison, IRQ counter delta, and wake
/// classification for one primary wake.
///
/// Samples `/proc/interrupts` once, before the other post-wake node reads, so
/// the delta excludes those telemetry reads. That sample supplies both the
/// `wake_irq_name` and the moved counters the classification reads.
///
/// A PMIC parent IRQ does not identify its RTC child, and the kernel reports no
/// writer for the hardware alarm, so neither field alone names a cause. Only
/// Linux exposes these nodes, so other platforms emit nothing.
async fn log_wake_source(context: &mut AppContext, state: &DeepIdleWaitState) {
    #[cfg(target_os = "linux")]
    {
        use crate::device::linux::interrupts;

        let raw_interrupts = read_interrupts(context).await;
        let pre_sleep_alarms = state.pre_sleep_alarms();
        let kernel_alarm_after = read_wake_alarm(context).await;
        let wake_irq = interrupts::read_wakeup_irq().await;
        let wake_irq_name = wake_irq.and_then(|irq| {
            raw_interrupts
                .as_deref()
                .and_then(|raw| interrupts::parse_irq_name(raw, irq))
        });
        let after_snapshot = raw_interrupts.as_deref().and_then(InterruptSnapshot::parse);
        let comparison = state
            .interrupt_baseline()
            .map(|baseline| baseline.compare(after_snapshot.as_ref()));
        let (irq_delta_status, irq_deltas_json, irq_delta_reasons_json) = match &comparison {
            Some(comparison) => comparison.json(),
            None => interrupts::InterruptDeltas::unavailable().json(),
        };
        let moved_names: Vec<&str> = comparison
            .as_ref()
            .map(|comparison| comparison.moved_names().collect())
            .unwrap_or_default();
        let rtc = context.device.rtc().ok();
        let rtc_name = rtc.as_ref().and_then(|rtc| rtc.name());
        let wake_time = match &rtc {
            Some(rtc) => rtc.read_time().await.ok(),
            None => None,
        }
        .unwrap_or_else(|| Local::now().to_utc());

        tracing::info!(
            kernel_alarm_before = %pre_sleep_alarms.hardware,
            pre_cadmus_alarm_type = ?pre_sleep_alarms.cadmus.map(|(alarm_type, _)| alarm_type),
            pre_cadmus_alarm = ?pre_sleep_alarms.cadmus.map(|(_, wake_time)| wake_time),
            rearm_step = ?pre_sleep_alarms.rearm_step,
            kernel_alarm_after = %kernel_alarm_after,
            wake_irq = ?wake_irq,
            wake_irq_name = ?wake_irq_name,
            unmanaged_alarm_candidate = pre_sleep_alarms.unmanaged_alarm_candidate(),
            irq_delta_status,
            irq_deltas_json,
            irq_delta_reasons_json,
            "Primary deep-idle wake"
        );

        let power_key_irq_moved = moved_names.iter().any(|name| is_power_key_irq(name));
        let rtc_irq_moved = moved_names.iter().any(|name| is_rtc_irq(name));
        let cover_opened = state.covered_before_sleep() && !context.covered;
        log_wake_classification(
            classify_wake(
                pre_sleep_alarms,
                wake_time,
                power_key_irq_moved,
                cover_opened,
                rtc_irq_moved,
            ),
            pre_sleep_alarms,
            wake_time,
            rtc_name.as_deref(),
        );
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (context, state);
    }
}

/// Arms mem autosleep, kernel deep idle, and periodic [`Event::PollDeepIdleWait`] polling.
///
/// A KernelSleep lease taken during arming parks the cycle rather than ending it;
/// if that lease is already gone when the blocked outcome is handled, the wait is
/// retried within a bounded count. Parking's power-off outcome is returned so
/// `enter_sleep` can propagate it.
async fn start_deep_idle_wait(
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    let mut released_retries: u32 = 0;
    loop {
        let entered = Local::now();
        tracing::info!(
            "{}",
            entered.format("Entered deep idle on %B %-d, %Y at %H:%M:%S.")
        );
        let pre_sleep_alarms = capture_pre_sleep_alarms(context).await;

        let restore_mode = context.inhibitor.mode();
        if let Some(cycle) = context.suspend.as_mut()
            && cycle.deep_idle_restore.is_none()
        {
            cycle.deep_idle_restore = Some(restore_mode);
        }
        if let Err(error) = context.inhibitor.set_mode(AutosleepMode::Mem).await {
            tracing::error!(error = %error, "Failed to arm mem autosleep");
        }

        let armed = match context.device.power_manager() {
            Ok(power) => match power.arm_deep_idle().await {
                Ok(()) => true,
                Err(error) => {
                    tracing::error!(error = %error, "Failed to arm deep idle");
                    false
                }
            },
            Err(error) => {
                tracing::error!(error = %error, "power_manager() failed arming deep idle");
                false
            }
        };
        if !armed {
            finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
            return EventOutcome::Handled;
        }

        if let Err(error) = crate::runtime::spawn_blocking(nix::unistd::sync).await {
            tracing::error!(error = %error, "Failed to flush filesystem buffers for deep idle");
            finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
            return EventOutcome::Handled;
        }
        #[cfg(target_os = "linux")]
        let interrupt_baseline = read_interrupt_snapshot(context).await;
        let wait = DeepIdleWaitState::capture(
            pre_sleep_alarms,
            context.covered,
            #[cfg(target_os = "linux")]
            interrupt_baseline,
        );
        let epoch = match context.inhibitor.pause_soft_suspend_wake_lock().await {
            WakeLockPauseOutcome::BlockedByFull => {
                finish_blocked_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
                return EventOutcome::Handled;
            }
            WakeLockPauseOutcome::BlockedByKernelSleep => {
                if let Some(outcome) = park_if_kernel_sleep_held(hub, context, runtime).await {
                    return outcome;
                }
                released_retries += 1;
                if released_retries >= KERNEL_SLEEP_RELEASED_RETRY_CAP {
                    tracing::error!(
                        retries = released_retries,
                        "deep idle blocked by a released Kernel sleep lease too often"
                    );
                    finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
                    return EventOutcome::Handled;
                }
                leave_deep_idle_keeping_lease(context).await;
                continue;
            }
            WakeLockPauseOutcome::UnlockFailed => {
                tracing::error!("deep idle aborted: wake-lock unlock failed");
                finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
                return EventOutcome::Handled;
            }
            WakeLockPauseOutcome::Paused(epoch) => epoch,
        };
        if let Some(cycle) = context.suspend.as_mut() {
            cycle.wake_lock_epoch = Some(epoch);
            cycle.cycle_lease = None;
            cycle.phase = SuspendPhase::InSleep { wait };
        }
        log_soft_suspend_holders(context, "deep idle enter wait");
        runtime
            .tasks
            .retain(|task| task.id != DeviceTaskId::PrepareSuspend);
        schedule_device_task(
            DeviceTaskId::PollDeepIdleWait,
            Event::PollDeepIdleWait,
            DEEP_IDLE_POLL_INTERVAL,
            hub,
            runtime.tasks,
        );
        return EventOutcome::Handled;
    }
}

/// Re-arms the deep-idle wait of a cycle that has already left deep idle.
async fn retry_deep_idle(
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.phase = SuspendPhase::ArmingSleep;
    }
    if !arm_deep_idle_lease(context).await {
        tracing::error!("deep idle retry failed: could not acquire cycle lease");
        finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
        return EventOutcome::Handled;
    }
    start_deep_idle_wait(hub, rq, context, runtime).await
}

/// Polls boottime/monotonic wake detect, parks for a KernelSleep lease, then
/// retries deep idle or finishes on timeout.
///
/// A KernelSleep lease taken and released between two polls ended the wait's
/// suppression window but does not cancel the suspend: the same cycle re-arms
/// unless the device woke in the meantime.
async fn poll_deep_idle_wait(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    runtime
        .tasks
        .retain(|task| task.id != DeviceTaskId::PollDeepIdleWait);

    if context
        .suspend
        .as_ref()
        .is_some_and(SuspendCycle::is_parked)
    {
        if abort_cycle_for_full_inhibit(context, runtime.tasks, runtime.view.as_mut(), hub, rq)
            .await
        {
            return EventOutcome::Handled;
        }
        if context
            .suspend
            .as_ref()
            .is_some_and(SuspendCycle::is_parked)
        {
            super::external_power::release_stale_external_power_lease(context).await;
            schedule_device_task(
                DeviceTaskId::PollDeepIdleWait,
                Event::PollDeepIdleWait,
                PARKED_POLL_INTERVAL,
                hub,
                runtime.tasks,
            );
        }
        return EventOutcome::Handled;
    }

    let Some(state) = context
        .suspend
        .as_ref()
        .and_then(|c| c.deep_idle_wait().cloned())
    else {
        return EventOutcome::Handled;
    };

    if abort_cycle_for_full_inhibit(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await {
        return EventOutcome::Handled;
    }

    let pre_resolved = if context.inhibitor.kernel_sleep_active() {
        Some(wake::resolve_wait(context, &state))
    } else {
        None
    };
    let wake_logged = pre_resolved == Some(PollResult::Woke);
    if wake_logged {
        log_wake_source(context, &state).await;
    }
    if let Some(outcome) = park_if_kernel_sleep_held(hub, context, runtime).await {
        return outcome;
    }

    let epoch_current = context
        .suspend
        .as_ref()
        .and_then(|cycle| cycle.wake_lock_epoch)
        .is_some_and(|epoch| context.inhibitor.wake_lock_epoch_is_current(epoch));
    let interrupted_by_kernel_sleep =
        !epoch_current && context.inhibitor.interrupted_by_kernel_sleep();
    if !epoch_current && !interrupted_by_kernel_sleep {
        tracing::warn!(
            "deep-idle suppression epoch changed before poll; treating as Full interruption"
        );
        finish_blocked_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
        return EventOutcome::Handled;
    }

    let result = pre_resolved.unwrap_or_else(|| wake::resolve_wait(context, &state));
    if interrupted_by_kernel_sleep && result != PollResult::Woke {
        tracing::info!("Kernel sleep lease came and went between polls; re-arming deep idle");
        if !arm_deep_idle_lease(context).await {
            tracing::error!("deep idle re-arm failed: could not acquire cycle lease");
            finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
            return EventOutcome::Handled;
        }
        leave_deep_idle_keeping_lease(context).await;
        return retry_deep_idle(hub, rq, context, runtime).await;
    }

    match result {
        PollResult::StillWaiting => {
            schedule_device_task(
                DeviceTaskId::PollDeepIdleWait,
                Event::PollDeepIdleWait,
                DEEP_IDLE_POLL_INTERVAL,
                hub,
                runtime.tasks,
            );
            EventOutcome::Handled
        }
        PollResult::Woke => {
            if let Some(cycle) = context.suspend.as_mut() {
                cycle.phase = SuspendPhase::PostWakeDebounce;
                cycle.consecutive_deep_idle_timeouts = 0;
            }
            let after = Local::now();
            tracing::info!(
                "{}",
                after.format("Left deep idle on %B %-d, %Y at %H:%M:%S.")
            );
            if !wake_logged {
                log_wake_source(context, &state).await;
            }
            leave_deep_idle(context).await;
            super::external_power::sync_external_power_lease(context).await;
            schedule_wake_debounce_alarm(context).await;
            handle_post_wake(hub, bus, rq, context, runtime).await
        }
        PollResult::TimedOut => {
            let after = Local::now();
            tracing::warn!("deep idle wait timed out without detecting suspend");
            let Some(cycle) = context.suspend.as_mut() else {
                return EventOutcome::Handled;
            };
            cycle.consecutive_deep_idle_timeouts =
                cycle.consecutive_deep_idle_timeouts.saturating_add(1);
            let timeouts = cycle.consecutive_deep_idle_timeouts;
            if timeouts == 1 {
                log_deep_idle_refusal(context, &state).await;
            }
            let fallback = timeouts >= DEEP_IDLE_TIMEOUT_RETRY_CAP;
            if fallback {
                tracing::warn!(
                    timeouts,
                    "deep idle retry cap reached; falling back to classic suspend"
                );
            } else {
                tracing::warn!(timeouts, "deep idle timed out; retrying deep idle");
            }
            tracing::info!(
                "{}",
                after.format("Left deep idle on %B %-d, %Y at %H:%M:%S.")
            );
            leave_deep_idle(context).await;
            if context.suspend.is_none() {
                return EventOutcome::Handled;
            }
            if !context.inhibitor.mode().is_armed() {
                tracing::error!("deep idle retry failed: soft-suspend not armed; finishing cycle");
                finish_cycle(context, runtime.tasks, runtime.view.as_mut(), hub, rq).await;
                return EventOutcome::Handled;
            }
            if fallback {
                return fallback_to_classic(hub, bus, rq, context, runtime).await;
            }
            retry_deep_idle(hub, rq, context, runtime).await
        }
    }
}

/// Falls back to the Classic suspend path after capped deep-idle timeouts.
///
/// The kernel's autosleep refusal has no errno, so the blocking Classic path is
/// the only way to surface the reason. Autosleep is disarmed for the rest of
/// the cycle because `/sys/power/state` rejects `mem` while it is armed, which
/// would turn every attempt into the same guard error; the armed mode is
/// stashed on the cycle and [`finish_cycle`] restores it. Re-entering through
/// [`enter_sleep`] keeps the cycle on the classic Suspend RTC / WakeDebounce
/// retry path instead of polling autosleep every 30 s.
async fn fallback_to_classic(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    let restored_mode = context.inhibitor.mode();
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.kind = SuspendKind::Classic;
        cycle.phase = SuspendPhase::ArmingSleep;
        cycle.deep_idle_restore = Some(restored_mode);
    }
    if let Err(error) = context.inhibitor.set_mode(AutosleepMode::Off).await {
        tracing::error!(error = %error, "Failed to disarm autosleep for classic fallback");
    }
    enter_sleep(hub, bus, rq, context, runtime).await
}

/// Emits one blocker snapshot per failing deep-idle cycle.
///
/// Autosleep refusals carry no errno, so this names the app-side lease holders
/// and the kernel-side wake state at the first wait timeout. Node reads are
/// best-effort: a missing or unreadable node only yields `None` fields.
async fn log_deep_idle_refusal(context: &mut AppContext, state: &DeepIdleWaitState) {
    let holders = context.inhibitor.holders();
    let holder_names: Vec<&str> = holders.iter().map(|h| h.as_str()).collect();
    #[cfg(target_os = "linux")]
    {
        let kernel_wake_locks = read_power_node("/sys/power/wake_lock").await;
        let wakeup_count = read_wakeup_count().await;
        let interrupts = read_interrupts(context).await;
        let (irq_delta_status, irq_deltas_json, irq_delta_reasons_json) =
            interrupt_delta_json(state.interrupt_baseline(), interrupts.as_deref());
        tracing::warn!(
            holders = holders.len(),
            holder_names = ?holder_names,
            grace_secs = context.inhibitor.autosleep_grace().as_secs_f32(),
            kernel_wake_locks = ?kernel_wake_locks,
            wakeup_count = ?wakeup_count,
            plugged = context.plugged,
            shared = context.shared,
            irq_delta_status,
            irq_deltas_json,
            irq_delta_reasons_json,
            "deep idle wait timed out; suspend blockers"
        );
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = state;
        tracing::warn!(
            holders = holders.len(),
            holder_names = ?holder_names,
            grace_secs = context.inhibitor.autosleep_grace().as_secs_f32(),
            plugged = context.plugged,
            shared = context.shared,
            "deep idle wait timed out; suspend blockers"
        );
    }
}

/// Reads a `/sys/power` node trimmed; read failures are optional context.
#[cfg(target_os = "linux")]
async fn read_power_node(path: &str) -> Option<String> {
    tokio::fs::read_to_string(path)
        .await
        .ok()
        .map(|value| value.trim().to_owned())
}

/// One `/sys/power/wakeup_count` read in flight at a time.
///
/// Dropping a timed-out `tokio::fs` future does not stop the blocking-pool
/// read it started, and the kernel can block that node for the duration of a
/// wakeup event. While one read is outstanding, callers get `None` instead of
/// piling up another blocked read.
#[cfg(target_os = "linux")]
static WAKEUP_COUNT_READ_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Reads `/sys/power/wakeup_count` under a timeout, at most one read in
/// flight; a blocked, timed-out, or failed read yields `None`.
///
/// The read runs detached on the process runtime because the caller's timeout
/// only drops the await, not the blocking-pool read it started: the task has to
/// outlive the timeout to clear the in-flight gate when the kernel returns. It
/// is a one-shot with no owner to cancel, so it uses [`crate::runtime::spawn`]
/// rather than a [`Job`](crate::runtime::Job), whose drop cancels.
#[cfg(target_os = "linux")]
async fn read_wakeup_count() -> Option<String> {
    if WAKEUP_COUNT_READ_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return None;
    }
    let read = crate::runtime::spawn(async {
        let value = tokio::fs::read_to_string("/sys/power/wakeup_count")
            .await
            .ok()
            .map(|value| value.trim().to_owned());
        WAKEUP_COUNT_READ_IN_FLIGHT.store(false, Ordering::Release);
        value
    });
    tokio::time::timeout(POWER_NODE_READ_TIMEOUT, read)
        .await
        .ok()?
        .ok()?
}

/// Interrupt delta fields comparing a deep-idle baseline with a fresh sample.
///
/// Missing or unparsable samples collapse to the `unavailable` status the wake
/// telemetry already reports.
#[cfg(target_os = "linux")]
fn interrupt_delta_json(
    baseline: Option<Arc<InterruptSnapshot>>,
    interrupts: Option<&str>,
) -> (&'static str, String, String) {
    let comparison = baseline.map(|baseline| {
        let after = interrupts.and_then(InterruptSnapshot::parse);
        baseline.compare(after.as_ref())
    });
    match comparison {
        Some(comparison) => comparison.json(),
        None => crate::device::linux::interrupts::InterruptDeltas::unavailable().json(),
    }
}

/// Debug snapshot of soft-suspend lease holders at suspend milestones.
fn log_soft_suspend_holders(context: &AppContext, at: &str) {
    let holders = context.inhibitor.holders();
    let holder_names: Vec<&str> = holders.iter().map(|h| h.as_str()).collect();
    tracing::debug!(
        at,
        holders = holders.len(),
        holder_names = ?holder_names,
        mode = %context.inhibitor.mode(),
        grace_secs = context.inhibitor.autosleep_grace().as_secs_f32(),
        cycle_lease_held = context
            .suspend
            .as_ref()
            .is_some_and(|c| c.holds_cycle_lease()),
        "soft-suspend lease snapshot"
    );
}

enum ClassicSuspendOutcome {
    Slept,
    BlockedByFull,
    BlockedByKernelSleep,
    /// External power was connected while the main loop waited for the commit,
    /// so its cable event is still queued and no lease is held yet.
    BlockedByExternalPower,
    /// No kernel sleep happened; retry without running wake classification.
    NotSlept,
}

/// Shared completion for one owned Classic commit.
///
/// The `DeviceTask` owns cancellation and the Tokio task handle; this shared
/// cell keeps the result available even when the caller stops waiting. A
/// cancelled waiter never cancels the committed write and peripheral cleanup.
pub(in crate::device::suspend) struct ClassicCommit {
    result: tokio::sync::Mutex<Option<ClassicSuspendOutcome>>,
    completed: std::sync::atomic::AtomicBool,
    done: tokio::sync::Notify,
    /// Waiters currently parked in [`Self::wait_finished`]; test observation seam.
    #[cfg(test)]
    parked_waiters: std::sync::atomic::AtomicUsize,
    /// Runs once between the wake-lock pause and the final KernelSleep check.
    #[cfg(test)]
    after_pause_hook: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

/// Counts a waiter while it is parked in [`ClassicCommit::wait_finished`].
///
/// Test-only. The drop covers both a notify wakeup and a waiter that is
/// dropped while still parked, such as the cancelled handler in
/// `dropped_waiter_drains_committed_classic_sleep_before_full`.
#[cfg(test)]
struct ParkedWaiter<'a>(&'a std::sync::atomic::AtomicUsize);

#[cfg(test)]
impl<'a> ParkedWaiter<'a> {
    fn new(counter: &'a std::sync::atomic::AtomicUsize) -> Self {
        counter.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Self(counter)
    }
}

#[cfg(test)]
impl Drop for ParkedWaiter<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

impl ClassicCommit {
    fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            result: tokio::sync::Mutex::new(None),
            completed: std::sync::atomic::AtomicBool::new(false),
            done: tokio::sync::Notify::new(),
            #[cfg(test)]
            parked_waiters: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            after_pause_hook: std::sync::Mutex::new(None),
        })
    }

    #[cfg(test)]
    fn run_after_pause_hook(&self) {
        let hook = self
            .after_pause_hook
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(hook) = hook {
            hook();
        }
    }

    async fn finish(&self, result: ClassicSuspendOutcome) {
        *self.result.lock().await = Some(result);
        self.completed
            .store(true, std::sync::atomic::Ordering::Release);
        self.done.notify_waiters();
    }

    async fn wait_finished(&self) {
        let notified = self.done.notified();
        tokio::pin!(notified);
        loop {
            notified.as_mut().enable();
            if self.completed.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            #[cfg(test)]
            let parked = ParkedWaiter::new(&self.parked_waiters);
            notified.as_mut().await;
            #[cfg(test)]
            drop(parked);
            notified.set(self.done.notified());
        }
    }

    /// Number of waiters currently parked in [`Self::wait_finished`].
    ///
    /// Test-only seam so a test can prove cleanup is blocked on the commit
    /// before it releases the gate, instead of inferring it from elapsed time.
    #[cfg(test)]
    pub(in crate::device::suspend) fn parked_waiters(&self) -> usize {
        self.parked_waiters
            .load(std::sync::atomic::Ordering::Acquire)
    }

    async fn take_result(&self) -> Option<ClassicSuspendOutcome> {
        self.wait_finished().await;
        self.result.lock().await.take()
    }
}

async fn disarm_classic_hardware<P: PowerManager>(power: &P) {
    if let Err(error) = power.disarm_deep_idle().await {
        tracing::error!(error = %error, "Failed to disarm prepared Classic hardware");
    }
}

/// Ends a Classic commit whose `mem` write must not cross a Full or KernelSleep lease.
///
/// The paused wake lock is restored before the caller drops its gate: a waiting
/// Full request resumes its own lock only after it registers, and that waits
/// for this commit's gate. A KernelSleep holder keeps the nested lease, so the
/// shared `cadmus` lock comes back for it too.
async fn back_off_for_classic_inhibit<P: PowerManager>(
    power: &P,
    inhibitor: &crate::device::inhibitor::Inhibitor,
    blocked_by: Kind,
) {
    if matches!(
        inhibitor.resume_soft_suspend_wake_lock().await,
        WakeLockResumeOutcome::RestoreFailed | WakeLockResumeOutcome::WorkerFailed
    ) {
        tracing::error!(
            ?blocked_by,
            "Classic wake-lock restoration failed on back-off"
        );
    }
    disarm_classic_hardware(power).await;
}

/// Owns one Classic commit through preparation, kernel write, and cleanup.
///
/// Cancellation is cooperative only before the gate token is acquired, and a
/// Full request that appears while the wake lock is being paused stops the
/// commit the same way. Once the kernel write starts, dropping the
/// `DeviceTask` or its waiter cannot select against the write, wake-lock
/// restoration, or peripheral cleanup.
///
/// `battery` is set on devices that must not sleep on External power. The main
/// loop waits for this commit, so a cable connected meanwhile cannot take the
/// External power lease; the live state is read right before the write instead.
async fn run_classic_commit<P: PowerManager + 'static, B: Battery + 'static>(
    cancel: tokio_util::sync::CancellationToken,
    commit: std::sync::Arc<ClassicCommit>,
    power: std::sync::Arc<P>,
    inhibitor: std::sync::Arc<crate::device::inhibitor::Inhibitor>,
    battery: Option<B>,
    plugged: bool,
    shared: bool,
) {
    let outcome = async {
        if let Err(error) = power.prepare_suspend().await {
            tracing::error!(error = %error, "Failed to prepare classic suspend");
            disarm_classic_hardware(power.as_ref()).await;
            return ClassicSuspendOutcome::NotSlept;
        }
        if cancel.is_cancelled() {
            disarm_classic_hardware(power.as_ref()).await;
            return ClassicSuspendOutcome::NotSlept;
        }

        let gate = inhibitor.lock_full_suspend_gate().await;
        if cancel.is_cancelled() || inhibitor.full_active() {
            drop(gate);
            disarm_classic_hardware(power.as_ref()).await;
            if inhibitor.full_active() {
                return ClassicSuspendOutcome::BlockedByFull;
            }
            return ClassicSuspendOutcome::NotSlept;
        }

        match inhibitor.pause_soft_suspend_wake_lock().await {
            WakeLockPauseOutcome::BlockedByFull => {
                drop(gate);
                disarm_classic_hardware(power.as_ref()).await;
                ClassicSuspendOutcome::BlockedByFull
            }
            WakeLockPauseOutcome::UnlockFailed => {
                drop(gate);
                disarm_classic_hardware(power.as_ref()).await;
                ClassicSuspendOutcome::NotSlept
            }
            WakeLockPauseOutcome::BlockedByKernelSleep => {
                drop(gate);
                disarm_classic_hardware(power.as_ref()).await;
                ClassicSuspendOutcome::BlockedByKernelSleep
            }
            WakeLockPauseOutcome::Paused(_) => {
                if inhibitor.full_active() {
                    back_off_for_classic_inhibit(power.as_ref(), inhibitor.as_ref(), Kind::Full)
                        .await;
                    return ClassicSuspendOutcome::BlockedByFull;
                }
                #[cfg(test)]
                commit.run_after_pause_hook();
                if inhibitor.kernel_sleep_active() {
                    back_off_for_classic_inhibit(
                        power.as_ref(),
                        inhibitor.as_ref(),
                        Kind::KernelSleep,
                    )
                    .await;
                    return ClassicSuspendOutcome::BlockedByKernelSleep;
                }
                if let Some(battery) = battery.as_ref()
                    && super::external_power::external_power_or_battery(battery).await
                {
                    tracing::info!("External power connected before Classic suspend, not sleeping");
                    back_off_for_classic_inhibit(
                        power.as_ref(),
                        inhibitor.as_ref(),
                        Kind::KernelSleep,
                    )
                    .await;
                    return ClassicSuspendOutcome::BlockedByExternalPower;
                }
                let suspend_result = power.suspend().await;
                let suspend_failed = suspend_result.is_err();
                if let Err(error) = suspend_result {
                    #[cfg(target_os = "linux")]
                    {
                        let kernel_wake_locks = read_power_node("/sys/power/wake_lock").await;
                        let wakeup_count = read_wakeup_count().await;
                        tracing::error!(
                            error = %error,
                            kernel_wake_locks = ?kernel_wake_locks,
                            wakeup_count = ?wakeup_count,
                            plugged,
                            shared,
                            "Failed to suspend device"
                        );
                    }
                    #[cfg(not(target_os = "linux"))]
                    tracing::error!(error = %error, plugged, shared, "Failed to suspend device");
                }
                let after = Local::now();
                tracing::info!("{}", after.format("Woke up on %B %-d, %Y at %H:%M:%S."));
                if let Err(error) = power.resume().await {
                    tracing::error!(error = %error, "Failed to resume device");
                }
                if matches!(
                    inhibitor.resume_soft_suspend_wake_lock().await,
                    WakeLockResumeOutcome::RestoreFailed | WakeLockResumeOutcome::WorkerFailed
                ) {
                    tracing::error!("Classic wake-lock restoration failed after sleep");
                }
                drop(gate);
                if suspend_failed {
                    ClassicSuspendOutcome::NotSlept
                } else {
                    ClassicSuspendOutcome::Slept
                }
            }
        }
    }
    .await;
    commit.finish(outcome).await;
}

/// Stores one Classic commit in the device task owner and awaits its result.
/// The cycle retains that commit after its finished task is pruned, allowing
/// later cleanup to await completion without taking the consumed result.
async fn perform_suspend_resume(
    hub: &Hub,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> ClassicSuspendOutcome {
    let before = Local::now();
    tracing::info!(
        "{}",
        before.format("Went to sleep on %B %-d, %Y at %H:%M:%S.")
    );
    tracing::debug!(
        rotation = context.display.rotation,
        dims = ?context.display.dims,
        framebuffer_rotation = context.device.framebuffer().rotation(),
        framebuffer_dims = ?context.device.framebuffer().dims(),
        "display state before suspend"
    );
    let power = match context.device.power_manager() {
        Ok(power) => power,
        Err(error) => {
            tracing::error!(error = %error, "power_manager() initialization failed for suspend");
            return ClassicSuspendOutcome::NotSlept;
        }
    };
    let commit = ClassicCommit::new();
    #[cfg(test)]
    {
        *commit
            .after_pause_hook
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = context.after_classic_pause_hook.take();
    }
    if let Some(cycle) = context.suspend.as_mut() {
        cycle.classic_commit = Some(Arc::clone(&commit));
    }
    let task_commit = Arc::clone(&commit);
    let inhibitor = Arc::clone(&context.inhibitor);
    let battery = (!context.device.sleeps_safely_on_external_power())
        .then(|| context.device.battery().clone());
    let plugged = context.plugged;
    let shared = context.shared;
    runtime.tasks.push(DeviceTask {
        id: DeviceTaskId::ClassicSuspend,
        job: crate::runtime::Job::spawn(move |cancel| {
            run_classic_commit(
                cancel,
                task_commit,
                power,
                inhibitor,
                battery,
                plugged,
                shared,
            )
        }),
    });
    let result = commit.take_result().await;
    runtime
        .tasks
        .retain(|task| task.id != DeviceTaskId::ClassicSuspend);
    if result.is_none() {
        tracing::warn!("Classic commit result was already consumed");
    }
    let _ = hub;
    result.unwrap_or(ClassicSuspendOutcome::NotSlept)
}

/// Drains a stored Classic commit before any further hardware cleanup.
///
/// Removing its `DeviceTask` requests cancellation, which is honoured only
/// before the commit point; an in-flight kernel write always runs through
/// peripheral cleanup first. The result is consumed only by the original waiter;
/// cleanup waits separately for completion even after that consumption.
pub async fn drain_committed_suspend(context: &AppContext, tasks: &mut Vec<DeviceTask>) {
    let commit = context
        .suspend
        .as_ref()
        .and_then(|cycle| cycle.classic_commit.clone());
    tasks.retain(|task| task.id != DeviceTaskId::ClassicSuspend);
    if let Some(commit) = commit {
        commit.wait_finished().await;
    }
}

/// Checks RTC alarms that fired during sleep; may chain debounce, calendar, or power-off.
async fn handle_post_wake(
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    if let Some(alarm_manager) = context.alarm_manager.as_ref().cloned() {
        let fired_alarms =
            crate::device::rtc::alarm_transaction(&alarm_manager, async move |mut manager| {
                match manager.check_fired_alarms().await {
                    Ok(fired) => {
                        tracing::info!(alarms = ?fired, "Checked fired alarms after wake");
                        fired
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "Error checking fired alarms");
                        Vec::new()
                    }
                }
            })
            .await
            .unwrap_or_default();
        if fired_alarms.contains(&AlarmType::AutoPowerOff) {
            show_power_off_intermission(
                context,
                runtime.view.as_mut(),
                runtime.history,
                runtime.updating,
            )
            .await;
            return EventOutcome::Exit(ExitStatus::PowerOff);
        }
        if fired_alarms.contains(&AlarmType::WakeDebounce) {
            return handle_wake_debounce_fired(hub, bus, rq, context, runtime).await;
        }
        if fired_alarms.contains(&AlarmType::CalendarUpdate) {
            return handle_calendar_update_continue_cycle(hub, bus, rq, context, runtime).await;
        }
    }

    EventOutcome::Handled
}

/// Auto Suspend idle path: defers while Full **or** Sleep inhibit is held.
///
/// Explicit callers ([`start_cycle`]) still run while Sleep is held. Cover,
/// power button, and menu Suspend use that path. Queues
/// [`DeferredSuspend::Auto`] so [`handle_inhibit_cleared`] rechecks the
/// remaining gates instead of flushing through `start_cycle`. The last Sleep
/// lease release also flushes through this function, so a Full inhibition lease or
/// another Sleep holder still re-defers the intent; the next gesture's
/// [`crate::device::reschedule_auto_suspend_alarm`] clears it.
pub(crate) async fn start_cycle_from_auto(
    context: &mut AppContext,
    view: &mut dyn View,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut crate::view::RenderQueue,
    tasks: &mut Vec<DeviceTask>,
) {
    start_cycle_with_origin(DeferredSuspend::Auto, context, view, hub, bus, rq, tasks).await;
}

/// Start an explicit suspend cycle: choose kind, show intermission, schedule prepare.
///
/// Does **not** put the SoC to sleep. Sleep happens later via
/// [`prepare_for_sleep`] → [`enter_sleep`]. Kind starts from soft-suspend
/// armedness (`DeepIdle` vs `Classic`) and is re-picked only when a cycle parks.
///
/// A call while a suspend cycle is already in flight is ignored: it creates no
/// second cycle and leaves the running cycle's tasks and RTC alarms untouched.
///
/// When [`Inhibitor::full_active`](crate::device::inhibitor::Inhibitor::full_active)
/// is true, sets
/// [`Context::deferred_suspend`](crate::context::Context::deferred_suspend)
/// and returns without a cycle. SoftSuspend-only and Sleep holders do not defer
/// this explicit path. Their shared kernel `cadmus` wake lock is suppressed
/// later, at the actual kernel-sleep boundary, and restored on wake while
/// holders remain. Auto Suspend uses [`start_cycle_from_auto`], which also
/// defers on Sleep.
async fn start_cycle_with_origin(
    origin: DeferredSuspend,
    context: &mut AppContext,
    view: &mut dyn View,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut crate::view::RenderQueue,
    tasks: &mut Vec<DeviceTask>,
) {
    if is_suspend_active(context, tasks).await {
        tracing::debug!("ignoring suspend start while a suspend cycle is active");
        return;
    }

    let full = context.inhibitor.full_active();
    let sleep = context.inhibitor.sleep_active();
    if origin == DeferredSuspend::Auto && (full || sleep) {
        queue_deferred_suspend(context, DeferredSuspend::Auto);
        tracing::debug!(full, sleep, "deferring Auto suspend while inhibit active");
        return;
    }
    if full {
        queue_deferred_suspend(context, DeferredSuspend::Explicit);
        tracing::debug!("deferring suspend while a Full inhibition lease is active");
        return;
    }

    cancel_auto_suspend_alarm(context).await;
    cancel_suspend_rtcs(context).await;

    let kind = if context.inhibitor.mode().is_armed() {
        SuspendKind::DeepIdle
    } else {
        SuspendKind::Classic
    };
    let origin = if origin == DeferredSuspend::Explicit
        || context
            .suspend
            .as_ref()
            .is_some_and(|existing| existing.origin == DeferredSuspend::Explicit)
    {
        DeferredSuspend::Explicit
    } else {
        origin
    };

    let mut cycle = SuspendCycle::new(kind, origin);
    if kind == SuspendKind::DeepIdle {
        match context
            .inhibitor
            .acquire(Kind::SoftSuspend, SoftSuspendName::DeepIdle)
            .await
        {
            Ok(lease) => cycle.cycle_lease = Some(lease),
            Err(error) => {
                tracing::error!(
                    error = %error,
                    soft_suspend_lease = %SoftSuspendName::DeepIdle,
                    "failed to acquire deep-idle cycle lease; falling back to Classic suspend"
                );
                cycle.kind = SuspendKind::Classic;
            }
        }
    }
    context.suspend = Some(cycle);

    broadcast_suspend(view, hub, bus, rq, context).await;
    if let Some(index) = locate::<Intermission>(view) {
        let child = view.child(index);
        rq.add(RenderData::new(child.id(), *child.rect(), UpdateMode::Full));
    } else {
        let interm = Intermission::new(
            context.device.framebuffer().rect(),
            crate::settings::IntermKind::Suspend,
            context,
        )
        .await;
        rq.add(RenderData::new(
            interm.id(),
            *interm.rect(),
            UpdateMode::Full,
        ));
        view.children_mut().push(Box::new(interm));
    }
    let prepare_delay = if kind == SuspendKind::DeepIdle {
        Duration::ZERO
    } else {
        PREPARE_SUSPEND_WAIT_DELAY
    };
    schedule_device_task(
        DeviceTaskId::PrepareSuspend,
        Event::PrepareSuspend,
        prepare_delay,
        hub,
        tasks,
    );
}

/// Starts an explicit suspend cycle; see [`start_cycle_with_origin`].
pub(crate) async fn start_cycle(
    context: &mut AppContext,
    view: &mut dyn View,
    hub: &Hub,
    bus: &mut crate::view::Bus,
    rq: &mut crate::view::RenderQueue,
    tasks: &mut Vec<DeviceTask>,
) {
    start_cycle_with_origin(
        DeferredSuspend::Explicit,
        context,
        view,
        hub,
        bus,
        rq,
        tasks,
    )
    .await;
}

/// Aborts an active cycle when `Kind::Full` was acquired after it started.
///
/// Returns whether a cycle was aborted and preserves its intent through cleanup.
/// The release is posted on the hub, so any suspend clear already queued runs
/// first. An Explicit origin wins over Auto. A worker can acquire Full after a
/// cycle starts, so sleep must not cross a live holder.
async fn abort_cycle_for_full_inhibit(
    context: &mut AppContext,
    tasks: &mut Vec<DeviceTask>,
    view: &mut dyn View,
    hub: &Hub,
    rq: &mut RenderQueue,
) -> bool {
    if !context.inhibitor.full_active() || context.suspend.is_none() {
        return false;
    }
    tracing::warn!("Full inhibition lease acquired during suspend cycle; aborting kernel sleep");
    finish_blocked_cycle(context, tasks, view, hub, rq).await;
    true
}

/// Ends a cycle whose sleep window was blocked by Full inhibit.
///
/// Origin and any newer queued request are preserved through cleanup. If Full
/// is still held, the intent waits for `Event::InhibitCleared(Kind::Full)`; if
/// it is already gone, the release is posted on the hub because the release
/// notifier may already have run. Posting keeps the replay behind events
/// queued before it, such as OTA's `ClearDeferredSuspend` followed by its
/// reboot request. Explicit origin wins over Auto.
async fn finish_blocked_cycle(
    context: &mut AppContext,
    tasks: &mut Vec<DeviceTask>,
    view: &mut dyn View,
    hub: &Hub,
    rq: &mut RenderQueue,
) {
    let cycle_origin = context.suspend.as_ref().map(|cycle| cycle.origin);
    let queued_origin = context.deferred_suspend;
    finish_cycle(context, tasks, view, hub, rq).await;
    let origin = match (cycle_origin, queued_origin) {
        (Some(DeferredSuspend::Explicit), _) | (_, Some(DeferredSuspend::Explicit)) => {
            DeferredSuspend::Explicit
        }
        (Some(DeferredSuspend::Auto), _) | (_, Some(DeferredSuspend::Auto)) => {
            DeferredSuspend::Auto
        }
        (None, None) => DeferredSuspend::Explicit,
    };
    queue_deferred_suspend(context, origin);
    if !context.inhibitor.full_active() {
        hub.send((Event::InhibitCleared(Kind::Full)).into()).ok();
    }
}

/// Radio state to reconcile when a cycle ends, or `None` when the radio must
/// be left as it is.
///
/// [`prepare_for_sleep`] is the only place that leaves
/// [`SuspendPhase::Preparing`], and the main loop runs handlers serially, so a
/// cancel while the cycle is still `Preparing` never turned the radio off. It
/// must not overwrite the session's intent either, or Auto mode loses the idle
/// window that has barely started. A cycle-less cancel that left a Suspend RTC
/// armed did reach prepare, and is restored.
async fn wifi_reconcile_on_finish(context: &AppContext) -> Option<bool> {
    let teardown_ran = match context.suspend.as_ref() {
        Some(cycle) => !matches!(cycle.phase, SuspendPhase::Preparing),
        None => is_suspend_rtc_pending(context).await,
    };
    teardown_ran.then(|| match context.settings.wifi {
        WifiMode::AlwaysOn => true,
        WifiMode::Auto => context.wifi_session.has_holders(),
        WifiMode::Off => false,
    })
}

/// End the cycle and return to interactive use (frontlight, wifi-at-rest, AutoSuspend).
///
/// Single teardown path for wake, cancel, and abort. Peripheral and
/// post-resume alarm cleanup runs whenever a cycle exists or a Suspend /
/// WakeDebounce RTC is still armed, including cancels that land while only a
/// PrepareSuspend task is pending: a repeat Suspend can replace the cycle
/// after teardown already turned frontlight and WiFi off. Wi-Fi is reconciled
/// only when that teardown ran, because a cancel before it never turned the
/// radio off and must not cut the Auto-mode idle window short. Task-only
/// cleanup still removes the intermission, reschedules Auto Suspend, and sends
/// [`Event::WakeUp`] alongside the ticks so views resume work that
/// [`Event::Suspend`] stopped.
pub(in crate::device::suspend) async fn finish_cycle(
    context: &mut AppContext,
    tasks: &mut Vec<DeviceTask>,
    view: &mut dyn View,
    hub: &Hub,
    rq: &mut crate::view::RenderQueue,
) {
    let full_cleanup = context.suspend.is_some() || is_suspend_rtc_pending(context).await;
    let wifi_reconcile = wifi_reconcile_on_finish(context).await;
    drain_committed_suspend(context, tasks).await;
    tasks.retain(|task| {
        task.id != DeviceTaskId::PrepareSuspend && task.id != DeviceTaskId::PollDeepIdleWait
    });
    cancel_suspend_rtcs(context).await;
    leave_deep_idle(context).await;
    context.suspend = None;
    if full_cleanup {
        context.set_frontlight(context.settings.frontlight).await;
        if let Some(desired_on) = wifi_reconcile {
            crate::device::spawn_wifi_reconcile(hub, &context.wifi_session, desired_on, tasks);
        }
        cancel_alarms(context, AlarmType::alarms_to_cancel_after_resume()).await;
    }
    reschedule_auto_suspend_alarm(context).await;
    tracing::debug!(
        rotation = context.display.rotation,
        dims = ?context.display.dims,
        framebuffer_rotation = context.device.framebuffer().rotation(),
        "display state when finishing suspend cycle"
    );
    if let Some(index) = locate::<Intermission>(view) {
        let rect = *view.child(index).rect();
        view.children_mut().remove(index);
        rq.add(RenderData::expose(rect, UpdateMode::Full));
    } else {
        tracing::warn!("resume called but no intermission view found to remove");
    }
    if context.api.is_on() {
        hub.send(Event::ApiResume.into()).ok();
    }
    hub.send((Event::WakeUp).into()).ok();
    hub.send((Event::ClockTick).into()).ok();
    hub.send((Event::BatteryTick).into()).ok();
}

/// Tears down the view stack and renders the power-off intermission.
pub(crate) async fn show_power_off_intermission(
    context: &mut AppContext,
    view: &mut dyn View,
    history: &mut Vec<HistoryItem>,
    updating: &mut Vec<crate::view::UpdateData>,
) {
    let (tx, _rx) = crate::view::hub_channel();
    view.handle_event(
        &Event::Back,
        &tx,
        &mut crate::view::Bus::new(),
        &mut crate::view::RenderQueue::new(),
        context,
    )
    .await;
    while let Some(mut item) = history.pop() {
        item.view
            .handle_event(
                &Event::Back,
                &tx,
                &mut crate::view::Bus::new(),
                &mut crate::view::RenderQueue::new(),
                context,
            )
            .await;
    }
    let interm = Intermission::new(
        context.device.framebuffer().rect(),
        crate::settings::IntermKind::PowerOff,
        context,
    )
    .await;
    wait_for_all(updating, context).await;
    interm.render(context, *interm.rect());
    context
        .device
        .framebuffer_mut()
        .update(interm.rect(), UpdateMode::Full)
        .ok();
}

#[cfg(all(test, feature = "kobo"))]
#[path = "orchestrator_tests.rs"]
mod tests;
