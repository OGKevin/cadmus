//! Frontlight toggle and level adjustment event handling.

use crate::chrono::Local;
use crate::device::DeviceHardware as _;
use crate::device::suspend::is_suspend_active;
use crate::device::{AppContext, DeviceRuntime, DeviceTask, EventOutcome};
use crate::frontlight::Frontlight as _;
use crate::frontlight::LightLevels;
use crate::task::{TaskError, TaskId};
use crate::view::{Event, Hub, RenderQueue};

/// Dispatches frontlight-related lifecycle events.
pub(super) async fn handle_event(
    event: &Event,
    _hub: &Hub,
    _bus: &mut crate::view::Bus,
    _rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    match event {
        Event::ToggleFrontlight => {
            handle_toggle_frontlight(context).await;
            EventOutcome::Continue
        }
        Event::SetFrontlightLevels(levels) => {
            handle_set_frontlight_levels(levels, context, runtime).await;
            EventOutcome::Handled
        }
        Event::UpdateAutoFrontlight => {
            handle_update_auto_frontlight(context, runtime.tasks).await;
            EventOutcome::Handled
        }
        _ => EventOutcome::Unhandled,
    }
}

async fn handle_toggle_frontlight(context: &mut AppContext) {
    context.set_frontlight(!context.settings.frontlight).await;
}

async fn handle_set_frontlight_levels(
    levels: &LightLevels,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    if let Some(background_tasks) = runtime.background_tasks.as_mut()
        && let Err(error) = background_tasks.stop(&TaskId::AutoFrontlight).await
        && !matches!(error, TaskError::NotRunning(TaskId::AutoFrontlight))
    {
        tracing::warn!(error = %error, "failed to stop auto_frontlight task after manual adjustment");
    }

    if let Err(error) = context
        .device
        .frontlight_mut()
        .set_intensity(levels.intensity)
        .await
    {
        tracing::error!(error = %error, "failed to set frontlight intensity");
    }
    if let Err(error) = context
        .device
        .frontlight_mut()
        .set_warmth(levels.warmth)
        .await
    {
        tracing::error!(error = %error, "failed to set frontlight warmth");
    }
    context.settings.frontlight_levels = *levels;
}

/// Applies the automatic levels for the current time.
///
/// Skipped during a suspend cycle: the light is off under the sleep screen, so
/// an update would turn it on at night, or save the off level as the user's
/// brightness by day. Ending the cycle computes the levels again.
async fn handle_update_auto_frontlight(context: &mut AppContext, tasks: &[DeviceTask]) {
    if !(context.settings.auto_frontlight && context.settings.frontlight) {
        return;
    }
    if is_suspend_active(context, tasks).await {
        tracing::debug!("skipping auto frontlight update during a suspend cycle");
        return;
    }

    let Some(coords) = crate::settings::resolve_coordinates(&context.settings) else {
        tracing::debug!("no coordinates available for auto-frontlight");
        return;
    };

    let night_brightness = context
        .settings
        .auto_frontlight_night_brightness
        .unwrap_or_default();
    let current_intensity = context.device.frontlight().levels().intensity;
    let levels = crate::frontlight::auto::compute_auto_frontlight_levels(
        Local::now(),
        coords,
        night_brightness,
        current_intensity,
    );
    if let Err(error) = context
        .device
        .frontlight_mut()
        .set_intensity(levels.intensity)
        .await
    {
        tracing::error!(error = %error, "failed to set auto frontlight intensity");
    }
    if let Err(error) = context
        .device
        .frontlight_mut()
        .set_warmth(levels.warmth)
        .await
    {
        tracing::error!(error = %error, "failed to set auto frontlight warmth");
    }
    context.settings.frontlight_levels = levels;
}

#[cfg(all(test, feature = "kobo"))]
mod tests {
    use super::*;
    use crate::device::test_harness::DeviceRuntimeHarness;
    use crate::frontlight::LightLevels;
    use crate::task::{BackgroundTask, TaskId, TaskManager, sleep_unless_cancelled};
    use crate::view::Event;
    use std::time::Duration;
    use tokio_util::sync::CancellationToken;

    struct WaitingTask;

    #[async_trait::async_trait]
    impl BackgroundTask for WaitingTask {
        fn id(&self) -> TaskId {
            TaskId::AutoFrontlight
        }

        async fn run(&mut self, _hub: &crate::view::Hub, cancel: &CancellationToken) {
            sleep_unless_cancelled(cancel, Duration::from_secs(60)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_toggle_frontlight_updates_settings() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.frontlight = false;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_event(&Event::ToggleFrontlight, hub, bus, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Continue);
        assert!(harness.context.settings.frontlight);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_set_frontlight_levels_stops_auto_task() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let mut background_tasks = TaskManager::new();
        background_tasks
            .start(Box::new(WaitingTask), harness.hub_tx.clone())
            .unwrap();
        assert!(background_tasks.is_running(&TaskId::AutoFrontlight));
        let levels = LightLevels {
            intensity: 50.0.into(),
            warmth: 25.0.into(),
        };
        let outcome = crate::poll_parts_with_background!(
            harness,
            &mut background_tasks,
            |hub, bus, rq, context, runtime| handle_event(
                &Event::SetFrontlightLevels(levels),
                hub,
                bus,
                rq,
                context,
                runtime
            )
        );
        assert_eq!(outcome, EventOutcome::Handled);
        assert_eq!(
            harness.context.settings.frontlight_levels.intensity,
            levels.intensity
        );
        assert_eq!(
            harness.context.settings.frontlight_levels.warmth,
            levels.warmth
        );
        assert!(!background_tasks.is_running(&TaskId::AutoFrontlight));
    }
}
