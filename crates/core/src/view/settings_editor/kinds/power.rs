//! Setting kinds for the Power category.

use super::{
    InputSettingKind, SettingData, SettingIdentity, SettingKind, SettingsFetchData, TextMode,
    ToggleSettings, WidgetKind, parse_number,
};
use crate::chrono::Duration as ChronoDuration;
use crate::device::AppContext;
use crate::device::reschedule_auto_suspend_alarm;
use crate::device::soft_suspend::SoftSuspendBackend as _;
use crate::device::soft_suspend::mode::AutosleepMode;
use crate::fl;
use crate::i18n::I18nDisplay;
use crate::settings::{MAX_TIMEOUT_SECONDS, Settings};
use crate::view::{Bus, EntryId, EntryKind, Event, NotificationEvent, ToggleEvent, ViewId};
use std::time::Duration;

/// Scaled timeout within the range the RTC and wake lock can add to a clock.
///
/// `Duration::from_secs_f32` panics outside its range, and the RTC alarm adds
/// the duration to the current wall clock, so accept at most
/// [`MAX_TIMEOUT_SECONDS`].
fn chrono_timeout(seconds: f32) -> Option<ChronoDuration> {
    if !(0.0..=MAX_TIMEOUT_SECONDS).contains(&seconds) {
        return None;
    }
    ChronoDuration::from_std(Duration::try_from_secs_f32(seconds).ok()?).ok()
}

/// Auto suspend timeout setting
pub struct AutoSuspend;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutoSuspend {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoSuspend
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-power-auto-suspend")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let value = if data.settings.auto_suspend == 0.0 {
            fl!("settings-general-never")
        } else {
            format!("{:.1}", data.settings.auto_suspend)
        };

        SettingData {
            value,
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditAutoSuspend)),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Submit(ViewId::AutoSuspendInput, text) = evt {
            let display = self.apply_text(text, &mut context.settings);
            reschedule_auto_suspend_alarm(context).await;
            return (Some(display), true);
        }

        (None, false)
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for AutoSuspend {
    fn submit_view_id(&self) -> ViewId {
        ViewId::AutoSuspendInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditAutoSuspend
    }

    fn input_label(&self) -> String {
        fl!("settings-power-auto-suspend-input")
    }

    fn input_max_chars(&self) -> usize {
        10
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Number
    }

    fn current_text(&self, settings: &Settings) -> String {
        if settings.auto_suspend == 0.0 {
            "0".to_string()
        } else {
            format!("{:.1}", settings.auto_suspend)
        }
    }

    /// `parse_number` admits values outside the `Duration` and RTC ranges,
    /// which would panic once saved, so reject them here.
    fn validate_text(&self, text: &str) -> Result<(), &'static str> {
        let value = parse_number(text)?;
        chrono_timeout(value * 60.0)
            .map(|_| ())
            .ok_or("value out of range")
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.parse::<f32>()
            && value.is_finite()
            && chrono_timeout(value * 60.0).is_some()
        {
            settings.auto_suspend = value;
        }
        if settings.auto_suspend == 0.0 {
            fl!("settings-general-never")
        } else {
            format!("{:.1}", settings.auto_suspend)
        }
    }
}

/// Auto power off timeout setting
pub struct AutoPowerOff;

impl SettingKind for AutoPowerOff {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoPowerOff
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-power-auto-power-off")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let value = if data.settings.auto_power_off == 0.0 {
            fl!("settings-general-never")
        } else {
            format!("{:.1}", data.settings.auto_power_off)
        };

        SettingData {
            value,
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditAutoPowerOff)),
        }
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for AutoPowerOff {
    fn submit_view_id(&self) -> ViewId {
        ViewId::AutoPowerOffInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditAutoPowerOff
    }

    fn input_label(&self) -> String {
        fl!("settings-power-auto-power-off-input")
    }

    fn input_max_chars(&self) -> usize {
        10
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Number
    }

    fn current_text(&self, settings: &Settings) -> String {
        if settings.auto_power_off == 0.0 {
            "0".to_string()
        } else {
            format!("{:.1}", settings.auto_power_off)
        }
    }

    /// `parse_number` admits values outside the `Duration` and RTC ranges,
    /// which would panic once saved, so reject them here.
    fn validate_text(&self, text: &str) -> Result<(), &'static str> {
        let value = parse_number(text)?;
        chrono_timeout(value * 86_400.0)
            .map(|_| ())
            .ok_or("value out of range")
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.parse::<f32>()
            && value.is_finite()
            && chrono_timeout(value * 86_400.0).is_some()
        {
            settings.auto_power_off = value;
        }
        if settings.auto_power_off == 0.0 {
            fl!("settings-general-never")
        } else {
            format!("{:.1}", settings.auto_power_off)
        }
    }
}

/// Sleep cover enable/disable toggle setting
pub struct SleepCover;

#[async_trait::async_trait(?Send)]
impl SettingKind for SleepCover {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::SleepCover
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-power-enable-sleep-cover")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.sleep_cover.to_string(),
            widget: WidgetKind::Toggle {
                left_label: fl!("settings-general-toggle-on"),
                right_label: fl!("settings-general-toggle-off"),
                enabled: data.settings.sleep_cover,
                tap_event: Event::Toggle(ToggleEvent::Setting(ToggleSettings::SleepCover)),
            },
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Toggle(ToggleEvent::Setting(ToggleSettings::SleepCover)) = evt {
            context.settings.sleep_cover = !context.settings.sleep_cover;
            return (Some(context.settings.sleep_cover.to_string()), true);
        }
        (None, false)
    }
}

/// Soft-suspend autosleep mode (`Off` / `Freeze` / `Mem`).
pub struct AutosleepModeSetting {
    available: Vec<AutosleepMode>,
}

impl AutosleepModeSetting {
    pub(crate) fn new(available: Vec<AutosleepMode>) -> Self {
        Self { available }
    }
}

fn resolve_autosleep_mode(saved: AutosleepMode, available: &[AutosleepMode]) -> AutosleepMode {
    if available.contains(&saved) {
        saved
    } else {
        AutosleepMode::Off
    }
}

/// Pushes the current autosleep settings to the soft-suspend backend.
///
/// A failed write leaves the backend on its previous configuration. The setting is
/// reverted to the mode actually in effect and the failure is reported, so the
/// screen never shows a mode the device refused.
async fn apply_autosleep_settings(context: &mut AppContext, bus: &mut Bus) {
    let result = context
        .inhibitor
        .apply_settings(
            context.settings.autosleep_mode,
            context.settings.indicate_autosleep_led,
            context.settings.autosleep_grace_duration(),
        )
        .await;

    if let Err(error) = result {
        tracing::warn!(error = %error, "Failed to apply soft-suspend settings");
        context.settings.autosleep_mode = context.inhibitor.mode();
        bus.push_back(Event::Notification(NotificationEvent::Show(fl!(
            "soft-suspend-mode-failed"
        ))));
    }
}

#[async_trait::async_trait(?Send)]
impl SettingKind for AutosleepModeSetting {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutosleepMode
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-power-autosleep-mode")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let current = resolve_autosleep_mode(data.settings.autosleep_mode, &self.available);
        let entries = self
            .available
            .iter()
            .copied()
            .map(|mode| {
                EntryKind::RadioButton(
                    mode.to_i18n_string(),
                    EntryId::SetAutosleepMode(mode),
                    current == mode,
                )
            })
            .collect();

        SettingData {
            value: current.to_i18n_string(),
            widget: WidgetKind::SubMenu(entries),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Select(EntryId::SetAutosleepMode(mode)) = evt {
            context.settings.autosleep_mode = *mode;
            apply_autosleep_settings(context, bus).await;
            return (Some(context.settings.autosleep_mode.to_i18n_string()), true);
        }
        (None, false)
    }
}

/// Use the status LED to show that soft suspend is armed while awake.
pub struct IndicateAutosleepLed;

#[async_trait::async_trait(?Send)]
impl SettingKind for IndicateAutosleepLed {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::IndicateAutosleepLed
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-power-indicate-autosleep-led")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.indicate_autosleep_led.to_string(),
            widget: WidgetKind::Toggle {
                left_label: fl!("settings-general-toggle-on"),
                right_label: fl!("settings-general-toggle-off"),
                enabled: data.settings.indicate_autosleep_led,
                tap_event: Event::Toggle(ToggleEvent::Setting(
                    ToggleSettings::IndicateAutosleepLed,
                )),
            },
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Toggle(ToggleEvent::Setting(ToggleSettings::IndicateAutosleepLed)) = evt {
            context.settings.indicate_autosleep_led = !context.settings.indicate_autosleep_led;
            apply_autosleep_settings(context, bus).await;
            return (
                Some(context.settings.indicate_autosleep_led.to_string()),
                true,
            );
        }
        (None, false)
    }
}

/// Delay after the last soft-suspend lease before writing `wake_unlock`.
pub struct AutosleepGrace;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutosleepGrace {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutosleepGrace
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-power-autosleep-grace")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: format!("{:.1}", data.settings.autosleep_grace),
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditAutosleepGrace)),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Submit(ViewId::AutosleepGraceInput, text) = evt {
            let display = self.apply_text(text, &mut context.settings);
            apply_autosleep_settings(context, bus).await;
            return (Some(display), true);
        }
        (None, false)
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for AutosleepGrace {
    fn submit_view_id(&self) -> ViewId {
        ViewId::AutosleepGraceInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditAutosleepGrace
    }

    fn input_label(&self) -> String {
        fl!("settings-power-autosleep-grace-input")
    }

    fn input_max_chars(&self) -> usize {
        10
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Number
    }

    fn current_text(&self, settings: &Settings) -> String {
        format!("{:.1}", settings.autosleep_grace)
    }

    /// `parse_number` admits values above what the wake lock can add to an
    /// instant, which would panic once saved, so reject them here. Negative
    /// values clamp to zero.
    fn validate_text(&self, text: &str) -> Result<(), &'static str> {
        let value = parse_number(text)?;
        if value <= MAX_TIMEOUT_SECONDS {
            Ok(())
        } else {
            Err("value out of range")
        }
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.parse::<f32>()
            && value.is_finite()
            && value <= MAX_TIMEOUT_SECONDS
        {
            settings.autosleep_grace = value.max(0.0);
        }
        format!("{:.1}", settings.autosleep_grace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::view::{Bus, EntryId};
    use std::collections::VecDeque;

    mod auto_suspend {
        use super::*;

        #[test]
        fn apply_text_parses_and_updates() {
            let setting = AutoSuspend;
            let mut settings = Settings::default();

            let display = setting.apply_text("60.0", &mut settings);

            assert_eq!(display, "60.0");
            assert_eq!(settings.auto_suspend, 60.0);
        }

        #[test]
        fn apply_text_returns_never_for_zero() {
            let setting = AutoSuspend;
            let mut settings = Settings::default();

            let display = setting.apply_text("0", &mut settings);

            assert_eq!(display, fl!("settings-general-never"));
            assert_eq!(settings.auto_suspend, 0.0);
        }

        #[test]
        fn apply_text_ignores_invalid_input() {
            let setting = AutoSuspend;
            let mut settings = Settings {
                auto_suspend: 30.0,
                ..Default::default()
            };

            let display = setting.apply_text("invalid", &mut settings);

            assert_eq!(settings.auto_suspend, 30.0);
            assert_eq!(display, "30.0");
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_submit_reschedules_auto_suspend_alarm() {
            use crate::AlarmType;

            let setting = AutoSuspend;
            let mut context = create_test_context().await;
            context.settings.auto_suspend = 30.0;
            reschedule_auto_suspend_alarm(&mut context).await;
            let first = context
                .alarm_manager
                .as_ref()
                .unwrap()
                .lock()
                .await
                .time_until_alarm(AlarmType::AutoSuspend)
                .await
                .unwrap();
            let mut bus: Bus = VecDeque::new();

            let (display, handled) = setting
                .handle(
                    &Event::Submit(ViewId::AutoSuspendInput, "15.0".to_string()),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert!(handled);
            assert_eq!(display.as_deref(), Some("15.0"));
            assert_eq!(context.settings.auto_suspend, 15.0);
            let second = context
                .alarm_manager
                .as_ref()
                .unwrap()
                .lock()
                .await
                .time_until_alarm(AlarmType::AutoSuspend)
                .await
                .unwrap();
            assert!((second - 15 * 60).abs() < 2);
            assert!(second < first);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_submit_zero_cancels_auto_suspend_alarm() {
            use crate::AlarmType;

            let setting = AutoSuspend;
            let mut context = create_test_context().await;
            context.settings.auto_suspend = 30.0;
            reschedule_auto_suspend_alarm(&mut context).await;
            let mut bus: Bus = VecDeque::new();

            let (display, handled) = setting
                .handle(
                    &Event::Submit(ViewId::AutoSuspendInput, "0".to_string()),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert!(handled);
            assert_eq!(display, Some(fl!("settings-general-never")));
            assert_eq!(context.settings.auto_suspend, 0.0);
            assert!(
                !context
                    .alarm_manager
                    .as_ref()
                    .unwrap()
                    .lock()
                    .await
                    .has_alarm(AlarmType::AutoSuspend)
            );
        }
    }

    mod auto_power_off {
        use super::*;

        #[test]
        fn apply_text_parses_and_updates() {
            let setting = AutoPowerOff;
            let mut settings = Settings::default();

            let display = setting.apply_text("14.0", &mut settings);

            assert_eq!(display, "14.0");
            assert_eq!(settings.auto_power_off, 14.0);
        }

        #[test]
        fn apply_text_returns_never_for_zero() {
            let setting = AutoPowerOff;
            let mut settings = Settings::default();

            let display = setting.apply_text("0", &mut settings);

            assert_eq!(display, fl!("settings-general-never"));
            assert_eq!(settings.auto_power_off, 0.0);
        }

        #[test]
        fn apply_text_ignores_invalid_input() {
            let setting = AutoPowerOff;
            let mut settings = Settings {
                auto_power_off: 7.0,
                ..Default::default()
            };

            let display = setting.apply_text("invalid", &mut settings);

            assert_eq!(settings.auto_power_off, 7.0);
            assert_eq!(display, "7.0");
        }
    }

    mod sleep_cover {
        use super::*;
        use crate::context::test_helpers::create_test_context;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_toggle_event_toggles_value() {
            let setting = SleepCover;
            let mut context = create_test_context().await;
            context.settings = Settings {
                sleep_cover: true,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Toggle(ToggleEvent::Setting(ToggleSettings::SleepCover));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert!(result.0.is_some());
            assert_eq!(result.0.unwrap(), "false");
            assert!(!context.settings.sleep_cover);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = SleepCover;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
        }
    }

    mod autosleep_mode {
        use super::*;
        use crate::context::test_helpers::create_test_context;
        use crate::view::settings_editor::kinds::SettingsFetchData;

        #[test]
        fn identity_and_label() {
            let setting = AutosleepModeSetting::new(vec![AutosleepMode::Off]);
            assert_eq!(setting.identity(), SettingIdentity::AutosleepMode);
            assert_eq!(
                setting.label(&Settings::default()),
                fl!("settings-power-autosleep-mode")
            );
        }

        #[test]
        fn fetch_builds_radio_submenu_for_available_modes() {
            let available = vec![
                AutosleepMode::Off,
                AutosleepMode::Freeze,
                AutosleepMode::Mem,
            ];
            let setting = AutosleepModeSetting::new(available.clone());
            let settings = Settings::default();

            let data = setting.fetch(SettingsFetchData {
                settings: &settings,
                install_dir: None,
            });

            assert_eq!(data.value, AutosleepMode::Off.to_i18n_string());
            let WidgetKind::SubMenu(entries) = data.widget else {
                panic!("expected submenu widget");
            };
            assert_eq!(entries.len(), available.len());
            assert!(matches!(
                entries.first(),
                Some(EntryKind::RadioButton(
                    _,
                    EntryId::SetAutosleepMode(AutosleepMode::Off),
                    true
                ))
            ));
        }

        #[test]
        fn resolve_falls_back_to_off_when_saved_mode_unavailable() {
            assert_eq!(
                resolve_autosleep_mode(AutosleepMode::Mem, &[AutosleepMode::Off]),
                AutosleepMode::Off
            );
            assert_eq!(
                resolve_autosleep_mode(
                    AutosleepMode::Freeze,
                    &[AutosleepMode::Off, AutosleepMode::Freeze]
                ),
                AutosleepMode::Freeze
            );
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        async fn handle_select_updates_settings_and_session() {
            let setting = AutosleepModeSetting::new(vec![
                AutosleepMode::Off,
                AutosleepMode::Freeze,
                AutosleepMode::Mem,
            ]);
            let mut context = create_test_context().await;
            let _linux =
                crate::context::test_helpers::install_linux_soft_suspend(&mut context).await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();
            let event = Event::Select(EntryId::SetAutosleepMode(AutosleepMode::Off));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(result.0, Some(AutosleepMode::Off.to_i18n_string()));
            assert!(result.1);
            assert_eq!(context.settings.autosleep_mode, AutosleepMode::Off);
            assert_eq!(context.inhibitor.mode(), AutosleepMode::Off);
            assert!(bus.is_empty());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        async fn handle_select_persists_mode_even_if_session_sanitizes() {
            use crate::device::linux::soft_suspend::paths::SoftSuspendPaths;
            use std::fs;
            use std::sync::Arc;

            let setting = AutosleepModeSetting::new(vec![
                AutosleepMode::Off,
                AutosleepMode::Freeze,
                AutosleepMode::Mem,
            ]);
            let mut context = create_test_context().await;
            let (_dir, paths) = SoftSuspendPaths::test_fixture();
            fs::write(&paths.state, "freeze\n").expect("state without mem");
            let inhibitor = crate::device::inhibitor::Inhibitor::with_paths(
                paths,
                None,
                std::sync::Arc::new(crate::device::battery::FakeBattery::new()),
            );
            context
                .wifi_session
                .set_inhibitor(Arc::clone(&inhibitor))
                .await;
            context.inhibitor = inhibitor;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();
            let event = Event::Select(EntryId::SetAutosleepMode(AutosleepMode::Mem));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(result.0, Some(AutosleepMode::Mem.to_i18n_string()));
            assert!(result.1);
            assert_eq!(context.settings.autosleep_mode, AutosleepMode::Mem);
            assert_eq!(context.inhibitor.mode(), AutosleepMode::Off);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        async fn handle_select_reverts_mode_and_notifies_when_backend_write_fails() {
            let setting = AutosleepModeSetting::new(vec![
                AutosleepMode::Off,
                AutosleepMode::Freeze,
                AutosleepMode::Mem,
            ]);
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let dir = crate::context::test_helpers::install_linux_soft_suspend(&mut context).await;
            context
                .inhibitor
                .set_mode(AutosleepMode::Freeze)
                .await
                .expect("initial freeze write succeeds");
            let autosleep_node = dir.path().join("autosleep");
            std::fs::remove_file(&autosleep_node).expect("remove autosleep node");
            let mut bus: Bus = VecDeque::new();
            let event = Event::Select(EntryId::SetAutosleepMode(AutosleepMode::Mem));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(result.0, Some(AutosleepMode::Freeze.to_i18n_string()));
            assert!(result.1);
            assert_eq!(context.settings.autosleep_mode, AutosleepMode::Freeze);
            assert_eq!(context.inhibitor.mode(), AutosleepMode::Freeze);
            assert!(!autosleep_node.exists());
            assert_eq!(bus.len(), 1);
            match bus.pop_front() {
                Some(Event::Notification(NotificationEvent::Show(msg))) => {
                    assert_eq!(msg, fl!("soft-suspend-mode-failed"));
                }
                other => panic!("expected mode failure notification, got {other:?}"),
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = AutosleepModeSetting::new(vec![
                AutosleepMode::Off,
                AutosleepMode::Freeze,
                AutosleepMode::Mem,
            ]);
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
            assert!(!result.1);
        }
    }

    mod indicate_autosleep_led {
        use super::*;
        use crate::context::test_helpers::create_test_context;
        use crate::view::settings_editor::kinds::SettingsFetchData;

        #[test]
        fn identity_and_label() {
            let setting = IndicateAutosleepLed;
            assert_eq!(setting.identity(), SettingIdentity::IndicateAutosleepLed);
            assert_eq!(
                setting.label(&Settings::default()),
                fl!("settings-power-indicate-autosleep-led")
            );
        }

        #[test]
        fn fetch_builds_toggle_widget() {
            let setting = IndicateAutosleepLed;
            let settings = Settings {
                indicate_autosleep_led: true,
                ..Default::default()
            };

            let data = setting.fetch(SettingsFetchData {
                settings: &settings,
                install_dir: None,
            });

            assert_eq!(data.value, "true");
            match data.widget {
                WidgetKind::Toggle {
                    enabled,
                    tap_event:
                        Event::Toggle(ToggleEvent::Setting(ToggleSettings::IndicateAutosleepLed)),
                    ..
                } => assert!(enabled),
                other => panic!("expected IndicateAutosleepLed toggle, got {other:?}"),
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        async fn handle_toggle_event_toggles_value_and_session() {
            let setting = IndicateAutosleepLed;
            let mut context = create_test_context().await;
            let _linux =
                crate::context::test_helpers::install_linux_soft_suspend(&mut context).await;
            context.settings = Settings {
                indicate_autosleep_led: true,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Toggle(ToggleEvent::Setting(ToggleSettings::IndicateAutosleepLed));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(result.0.as_deref(), Some("false"));
            assert!(result.1);
            assert!(!context.settings.indicate_autosleep_led);
            assert!(!context.inhibitor.indicate_autosleep_led());
            assert!(bus.is_empty());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        async fn handle_toggle_enables_when_disabled() {
            let setting = IndicateAutosleepLed;
            let mut context = create_test_context().await;
            let _linux =
                crate::context::test_helpers::install_linux_soft_suspend(&mut context).await;
            context.settings = Settings {
                indicate_autosleep_led: false,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Toggle(ToggleEvent::Setting(ToggleSettings::IndicateAutosleepLed));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(result.0.as_deref(), Some("true"));
            assert!(result.1);
            assert!(context.settings.indicate_autosleep_led);
            assert!(context.inhibitor.indicate_autosleep_led());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = IndicateAutosleepLed;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
            assert!(!result.1);
        }
    }

    mod autosleep_grace {
        use super::*;
        use crate::context::test_helpers::create_test_context;
        use crate::view::settings_editor::kinds::{InputSettingKind, SettingsFetchData};

        #[test]
        fn identity_and_label() {
            let setting = AutosleepGrace;
            assert_eq!(setting.identity(), SettingIdentity::AutosleepGrace);
            assert_eq!(
                setting.label(&Settings::default()),
                fl!("settings-power-autosleep-grace")
            );
        }

        #[test]
        fn fetch_builds_action_label() {
            let setting = AutosleepGrace;
            let settings = Settings {
                autosleep_grace: 7.5,
                ..Default::default()
            };

            let data = setting.fetch(SettingsFetchData {
                settings: &settings,
                install_dir: None,
            });

            assert_eq!(data.value, "7.5");
            assert!(matches!(
                data.widget,
                WidgetKind::ActionLabel(Event::Select(EntryId::EditAutosleepGrace))
            ));
        }

        #[test]
        fn input_kind_metadata() {
            let setting = AutosleepGrace;
            let settings = Settings {
                autosleep_grace: 3.0,
                ..Default::default()
            };

            assert!(setting.as_input_kind().is_some());
            assert_eq!(setting.submit_view_id(), ViewId::AutosleepGraceInput);
            assert_eq!(setting.open_entry_id(), EntryId::EditAutosleepGrace);
            assert_eq!(
                setting.input_label(),
                fl!("settings-power-autosleep-grace-input")
            );
            assert_eq!(setting.input_max_chars(), 10);
            assert_eq!(setting.current_text(&settings), "3.0");
        }

        #[test]
        fn apply_text_parses_and_updates() {
            let setting = AutosleepGrace;
            let mut settings = Settings::default();

            let display = setting.apply_text("10.0", &mut settings);

            assert_eq!(display, "10.0");
            assert_eq!(settings.autosleep_grace, 10.0);
        }

        #[test]
        fn apply_text_clamps_negative_to_zero() {
            let setting = AutosleepGrace;
            let mut settings = Settings::default();

            let display = setting.apply_text("-1", &mut settings);

            assert_eq!(display, "0.0");
            assert_eq!(settings.autosleep_grace, 0.0);
        }

        #[test]
        fn apply_text_ignores_invalid_input() {
            let setting = AutosleepGrace;
            let mut settings = Settings {
                autosleep_grace: 5.0,
                ..Default::default()
            };

            let display = setting.apply_text("invalid", &mut settings);

            assert_eq!(settings.autosleep_grace, 5.0);
            assert_eq!(display, "5.0");
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        async fn handle_submit_applies_grace_to_session() {
            let setting = AutosleepGrace;
            let mut context = create_test_context().await;
            let _linux =
                crate::context::test_helpers::install_linux_soft_suspend(&mut context).await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();
            let event = Event::Submit(ViewId::AutosleepGraceInput, "2.5".into());

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(result.0.as_deref(), Some("2.5"));
            assert!(result.1);
            assert_eq!(context.settings.autosleep_grace, 2.5);
            assert_eq!(
                context.inhibitor.autosleep_grace(),
                Duration::from_secs_f32(2.5)
            );
            assert!(bus.is_empty());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = AutosleepGrace;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
            assert!(!result.1);
        }

        #[test]
        fn validate_text_rejects_unrepresentable_durations() {
            let setting = AutosleepGrace;
            assert!(setting.validate_text("1e30").is_err());
            assert!(setting.validate_text("NaN").is_err());
            assert!(setting.validate_text("2.5").is_ok());
        }

        #[test]
        fn apply_text_ignores_unrepresentable_values() {
            let setting = AutosleepGrace;
            let mut settings = Settings {
                autosleep_grace: 30.0,
                ..Default::default()
            };

            let display = setting.apply_text("1e30", &mut settings);

            assert_eq!(settings.autosleep_grace, 30.0);
            assert_eq!(display, "30.0");
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_submit_with_huge_value_keeps_setting() {
            let setting = AutosleepGrace;
            let mut context = create_test_context().await;
            context.settings.autosleep_grace = 30.0;
            let mut bus: Bus = VecDeque::new();

            let (display, handled) = setting
                .handle(
                    &Event::Submit(ViewId::AutosleepGraceInput, "1e30".to_string()),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert!(handled);
            assert_eq!(context.settings.autosleep_grace, 30.0);
            assert_eq!(display.as_deref(), Some("30.0"));
        }
    }
}
