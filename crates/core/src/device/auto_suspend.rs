//! Auto Suspend idle-deadline RTC scheduling.
//!
//! Shared by the Kobo suspend orchestrator, emulator lifecycle, and power
//! settings. Schedules [`crate::AlarmType::AutoSuspend`] from
//! `settings.auto_suspend` (minutes).

use crate::AlarmType;
use crate::chrono::Duration as ChronoDuration;
use crate::device::AppContext;
#[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
use crate::device::suspend::clear_deferred_suspend;

/// Converts a second count to a chrono duration of at least one second.
pub(crate) fn secs_to_chrono_duration(secs: f32) -> ChronoDuration {
    let secs = secs.max(0.0);
    let duration = std::time::Duration::try_from_secs_f32(secs)
        .ok()
        .and_then(|duration| ChronoDuration::from_std(duration).ok())
        .unwrap_or_else(|| ChronoDuration::milliseconds(((secs * 1000.0) as i64).max(1)));
    if duration.num_seconds() < 1 {
        ChronoDuration::seconds(1)
    } else {
        duration
    }
}

/// Schedules or cancels [`AlarmType::AutoSuspend`] for `minutes` of idle time and
/// returns the RTC error when the alarm cannot change.
///
/// `minutes <= 0` cancels the alarm. Otherwise the alarm is replaced with a wake
/// time of *now + minutes*. Without an alarm manager there is no RTC to program,
/// so the change succeeds. On Kobo a queued deferred explicit suspend is cleared
/// once the alarm has changed, because user activity makes that deferred sleep stale.
pub(crate) async fn set_auto_suspend_alarm(
    context: &mut AppContext,
    minutes: f32,
) -> Result<(), anyhow::Error> {
    if let Some(alarm_manager) = context.alarm_manager.clone() {
        crate::device::rtc::alarm_transaction(&alarm_manager, async move |mut alarm_manager| {
            if minutes <= 0.0 {
                return alarm_manager.cancel_alarm(AlarmType::AutoSuspend).await;
            }
            let duration = secs_to_chrono_duration(minutes * 60.0);
            alarm_manager
                .schedule_in(AlarmType::AutoSuspend, duration)
                .await
        })
        .await
        .unwrap_or_else(|| Err(anyhow::anyhow!("RTC transaction worker failed")))?;
    }
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    clear_deferred_suspend(context, "auto_suspend_reschedule");
    Ok(())
}

/// Schedules or cancels [`AlarmType::AutoSuspend`] from the Auto Suspend setting.
///
/// When `auto_suspend` is `0`, cancels any pending alarm. Otherwise replaces the
/// alarm with a wake time of *now + timeout* (setting is minutes). Activity and
/// cycle end call this to keep the idle deadline aligned with real wall-clock idle.
/// A failed change is logged and otherwise ignored; callers that must refuse it
/// use [`set_auto_suspend_alarm`].
pub(crate) async fn reschedule_auto_suspend_alarm(context: &mut AppContext) {
    let minutes = context.settings.auto_suspend;
    if let Err(error) = set_auto_suspend_alarm(context, minutes).await {
        tracing::error!(error = %error, "failed to change AutoSuspend alarm");
    }
}
