//! Setting kinds for the General category.

use super::{
    InputSettingKind, SettingData, SettingIdentity, SettingKind, SettingsFetchData, TextMode,
    ToggleSettings, WidgetKind, parse_number,
};
use crate::device::AppContext;
use crate::fl;
use crate::frontlight::LightLevel;
use crate::geolocation::Coordinates;
use crate::i18n::I18nDisplay;
use crate::settings::{Settings, StartupMode};
use crate::view::{Bus, EntryId, EntryKind, Event, ToggleEvent, ViewId};
use anyhow::Error;
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Language and locale selection setting
pub struct Locale;

#[async_trait::async_trait(?Send)]
impl SettingKind for Locale {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::Locale
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-language")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let current = data.settings.locale.as_ref().map(|l| l.to_string());
        let display = current
            .as_deref()
            .unwrap_or(crate::i18n::DEFAULT_LOCALE)
            .to_string();

        let entries = crate::i18n::AVAILABLE_LOCALES
            .iter()
            .map(|&tag| {
                let lang_id: Option<unic_langid::LanguageIdentifier> = tag.parse().ok();
                EntryKind::RadioButton(
                    tag.to_string(),
                    EntryId::SetLocale(lang_id),
                    display.as_str() == tag,
                )
            })
            .collect::<Vec<_>>();

        SettingData {
            value: display,
            widget: WidgetKind::SubMenu(entries),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Select(EntryId::SetLocale(locale)) = evt {
            context.settings.locale = locale.clone();
            crate::i18n::init(locale.as_ref());
            let display = locale
                .as_ref()
                .map(|l| l.to_string())
                .unwrap_or_else(|| crate::i18n::DEFAULT_LOCALE.to_string());
            return (Some(display), true);
        }
        (None, false)
    }
}

/// Keyboard layout selection setting
pub struct KeyboardLayout;

#[async_trait::async_trait(?Send)]
impl SettingKind for KeyboardLayout {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::KeyboardLayout
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-keyboard-layout")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let current_layout = data.settings.keyboard_layout.clone();
        let layouts_dir = data
            .install_dir
            .map(|d| d.join("keyboard-layouts"))
            .expect("install_dir should not be None");
        let available_layouts = get_available_layouts(&layouts_dir).unwrap_or_default();

        let entries = available_layouts
            .iter()
            .map(|layout| {
                EntryKind::RadioButton(
                    layout.clone(),
                    EntryId::SetKeyboardLayout(layout.clone()),
                    current_layout == *layout,
                )
            })
            .collect::<Vec<_>>();

        SettingData {
            value: current_layout,
            widget: WidgetKind::SubMenu(entries),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Select(EntryId::SetKeyboardLayout(layout)) = evt {
            context.settings.keyboard_layout = layout.clone();
            return (Some(layout.clone()), true);
        }
        (None, false)
    }
}

/// WiFi idle timeout after the last Auto-mode lease is released.
pub struct WifiIdleTimeout;

impl SettingKind for WifiIdleTimeout {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::WifiIdleTimeout
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-wifi-idle-timeout")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let value = if data.settings.wifi_idle_timeout == 0.0 {
            fl!("settings-general-wifi-idle-immediate")
        } else {
            format!("{:.1}", data.settings.wifi_idle_timeout)
        };

        SettingData {
            value,
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditWifiIdleTimeout)),
        }
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for WifiIdleTimeout {
    fn submit_view_id(&self) -> ViewId {
        ViewId::WifiIdleTimeoutInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditWifiIdleTimeout
    }

    fn input_label(&self) -> String {
        fl!("settings-general-wifi-idle-timeout-input")
    }

    fn input_max_chars(&self) -> usize {
        10
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Number
    }

    fn current_text(&self, settings: &Settings) -> String {
        if settings.wifi_idle_timeout == 0.0 {
            "0".to_string()
        } else {
            format!("{:.1}", settings.wifi_idle_timeout)
        }
    }

    /// `parse_number` admits values outside the `Duration` range, which would
    /// panic on the Wi-Fi idle poll, so reject them here.
    fn validate_text(&self, text: &str) -> Result<(), &'static str> {
        let value = parse_number(text)?;
        Duration::try_from_secs_f32((value * 60.0).max(0.0))
            .map(|_| ())
            .map_err(|_| "value out of range")
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.parse::<f32>()
            && value.is_finite()
            && Duration::try_from_secs_f32((value * 60.0).max(0.0)).is_ok()
        {
            settings.wifi_idle_timeout = value;
            settings.sanitize_wifi_idle_timeout();
        }
        if settings.wifi_idle_timeout == 0.0 {
            fl!("settings-general-wifi-idle-immediate")
        } else {
            format!("{:.1}", settings.wifi_idle_timeout)
        }
    }
}

/// Auto share enable/disable toggle setting
pub struct AutoShare;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutoShare {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoShare
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-enable-auto-share")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.auto_share.to_string(),
            widget: WidgetKind::Toggle {
                left_label: fl!("settings-general-toggle-on"),
                right_label: fl!("settings-general-toggle-off"),
                enabled: data.settings.auto_share,
                tap_event: Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoShare)),
            },
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoShare)) = evt {
            context.settings.auto_share = !context.settings.auto_share;
            return (Some(context.settings.auto_share.to_string()), true);
        }
        (None, false)
    }
}

/// Auto time sync enable/disable toggle setting
pub struct AutoTime;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutoTime {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoTime
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-auto-time")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.auto_time.to_string(),
            widget: WidgetKind::Toggle {
                left_label: fl!("settings-general-toggle-on"),
                right_label: fl!("settings-general-toggle-off"),
                enabled: data.settings.auto_time,
                tap_event: Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoTime)),
            },
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoTime)) = evt {
            context.settings.auto_time = !context.settings.auto_time;
            return (Some(context.settings.auto_time.to_string()), true);
        }
        (None, false)
    }
}

/// NTP server hostname or IP setting.
pub struct NtpServer;

impl SettingKind for NtpServer {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::NtpServer
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-ntp-server")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.ntp_server.to_string(),
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditNtpServer)),
        }
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for NtpServer {
    fn submit_view_id(&self) -> ViewId {
        ViewId::NtpServerInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditNtpServer
    }

    fn input_label(&self) -> String {
        fl!("settings-general-ntp-server-input")
    }

    fn input_max_chars(&self) -> usize {
        80
    }

    fn current_text(&self, settings: &Settings) -> String {
        settings.ntp_server.to_string()
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Hostname
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            settings.ntp_server = crate::network_address::NetworkAddress::ntp_cloudflare();
        } else if let Ok(addr) = trimmed.parse() {
            settings.ntp_server = addr;
        }
        settings.ntp_server.to_string()
    }

    fn validate_text(&self, text: &str) -> Result<(), &'static str> {
        if text.trim().is_empty() {
            return Ok(());
        }
        super::validate_hostname(text)
    }
}

/// Button scheme (natural/inverted) toggle setting
pub struct ButtonScheme;

#[async_trait::async_trait(?Send)]
impl SettingKind for ButtonScheme {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::ButtonScheme
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-button-scheme")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let enabled = data.settings.button_scheme == crate::settings::ButtonScheme::Natural;
        SettingData {
            value: data.settings.button_scheme.to_i18n_string(),
            widget: WidgetKind::Toggle {
                left_label: crate::settings::ButtonScheme::Natural.to_i18n_string(),
                right_label: crate::settings::ButtonScheme::Inverted.to_i18n_string(),
                enabled,
                tap_event: Event::Toggle(ToggleEvent::Setting(ToggleSettings::ButtonScheme)),
            },
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        let new_scheme = match evt {
            Event::Toggle(ToggleEvent::Setting(ToggleSettings::ButtonScheme)) => {
                match context.settings.button_scheme {
                    crate::settings::ButtonScheme::Natural => {
                        Some(crate::settings::ButtonScheme::Inverted)
                    }
                    crate::settings::ButtonScheme::Inverted => {
                        Some(crate::settings::ButtonScheme::Natural)
                    }
                }
            }
            Event::Select(EntryId::SetButtonScheme(scheme)) => Some(*scheme),
            _ => None,
        };

        if let Some(scheme) = new_scheme {
            context.settings.button_scheme = scheme;
            bus.push_back(Event::Select(EntryId::SetButtonScheme(scheme)));
            return (Some(context.settings.button_scheme.to_i18n_string()), true);
        }
        (None, false)
    }
}

/// Setting kind for toggling automatic frontlight adjustment.
///
/// Changing this setting triggers a re-evaluation of the active frontlight
/// configuration so the device can immediately react to the new mode.
pub struct AutoFrontlight;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutoFrontlight {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoFrontlight
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-auto-frontlight")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.auto_frontlight.to_string(),
            widget: WidgetKind::Toggle {
                left_label: fl!("settings-general-toggle-on"),
                right_label: fl!("settings-general-toggle-off"),
                enabled: data.settings.auto_frontlight,
                tap_event: Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoFrontlight)),
            },
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoFrontlight)) = evt {
            context.settings.auto_frontlight = !context.settings.auto_frontlight;
            bus.push_back(Event::AutoFrontlightConfigChanged);
            return (Some(context.settings.auto_frontlight.to_string()), true);
        }
        (None, false)
    }
}

/// Setting kind for configuring the brightness used while the sun is down.
///
/// This value is applied by automatic frontlight mode after sunset and before
/// sunrise.
pub struct AutoFrontlightBrightness;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutoFrontlightBrightness {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoFrontlightBrightness
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-auto-frontlight-brightness")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: self.display_value(data.settings),
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditAutoFrontlightBrightness)),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Submit(ViewId::AutoFrontlightBrightnessInput, text) = evt {
            let display = self.apply_text(text, &mut context.settings);
            bus.push_back(Event::AutoFrontlightConfigChanged);
            return (Some(display), true);
        }

        (None, false)
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl AutoFrontlightBrightness {
    fn display_value(&self, settings: &Settings) -> String {
        settings
            .auto_frontlight_night_brightness
            .map(|brightness| brightness.to_string())
            .unwrap_or_else(|| LightLevel::default().to_string())
    }
}

impl InputSettingKind for AutoFrontlightBrightness {
    fn submit_view_id(&self) -> ViewId {
        ViewId::AutoFrontlightBrightnessInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditAutoFrontlightBrightness
    }

    fn input_label(&self) -> String {
        fl!("settings-general-auto-frontlight-brightness-input")
    }

    fn input_max_chars(&self) -> usize {
        3
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Number
    }

    fn current_text(&self, settings: &Settings) -> String {
        settings
            .auto_frontlight_night_brightness
            .map(|b| b.into())
            .unwrap_or_else(|| LightLevel::default().into())
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.trim().parse::<f32>() {
            settings.auto_frontlight_night_brightness = Some(value.into());
        }
        self.display_value(settings)
    }
}

/// Setting kind for overriding automatic frontlight coordinates manually.
///
/// Users can enter a `latitude, longitude` pair to control which sunrise and
/// sunset times automatic frontlight should follow.
pub struct AutoFrontlightManualCoordinates;

#[async_trait::async_trait(?Send)]
impl SettingKind for AutoFrontlightManualCoordinates {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::AutoFrontlightManualCoordinates
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-auto-frontlight-manual-coordinates")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: self.display_value(data.settings),
            widget: WidgetKind::ActionLabel(Event::Select(
                EntryId::EditAutoFrontlightManualCoordinates,
            )),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Submit(ViewId::AutoFrontlightManualCoordinatesInput, text) = evt {
            let display = self.apply_text(text, &mut context.settings);
            bus.push_back(Event::AutoFrontlightConfigChanged);
            return (Some(display), true);
        }

        (None, false)
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl AutoFrontlightManualCoordinates {
    fn display_value(&self, settings: &Settings) -> String {
        settings
            .auto_frontlight_manual_coordinates
            .map(|coordinates| {
                format!(
                    "{:.4}, {:.4}",
                    coordinates.latitude(),
                    coordinates.longitude()
                )
            })
            .unwrap_or_else(|| fl!("settings-general-not-set"))
    }
}

impl InputSettingKind for AutoFrontlightManualCoordinates {
    fn submit_view_id(&self) -> ViewId {
        ViewId::AutoFrontlightManualCoordinatesInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditAutoFrontlightManualCoordinates
    }

    fn input_label(&self) -> String {
        fl!("settings-general-auto-frontlight-manual-coordinates-input")
    }

    fn input_max_chars(&self) -> usize {
        32
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Coordinates
    }

    fn current_text(&self, settings: &Settings) -> String {
        settings
            .auto_frontlight_manual_coordinates
            .map(|coordinates| format!("{}, {}", coordinates.latitude(), coordinates.longitude()))
            .unwrap_or_default()
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            settings.auto_frontlight_manual_coordinates = None;
            return self.display_value(settings);
        }

        let mut parts = trimmed.split(',').map(str::trim);
        let parsed_coordinates =
            parts
                .next()
                .zip(parts.next())
                .and_then(|(latitude, longitude)| {
                    let latitude = latitude.parse::<f64>().ok()?;
                    let longitude = longitude.parse::<f64>().ok()?;
                    Coordinates::new(latitude, longitude).ok()
                });

        if parsed_coordinates.is_some() && parts.next().is_none() {
            settings.auto_frontlight_manual_coordinates = parsed_coordinates;
        }

        self.display_value(settings)
    }

    fn validate_text(&self, text: &str) -> Result<(), &'static str> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let mut parts = trimmed.split(',').map(str::trim);
        let Some(latitude) = parts.next() else {
            return Err("expected latitude, longitude");
        };
        let Some(longitude) = parts.next() else {
            return Err("expected latitude, longitude");
        };
        if parts.next().is_some() {
            return Err("expected latitude, longitude");
        }
        let latitude = latitude
            .parse::<f64>()
            .map_err(|_| "expected latitude, longitude")?;
        let longitude = longitude
            .parse::<f64>()
            .map_err(|_| "expected latitude, longitude")?;
        Coordinates::new(latitude, longitude)
            .map(|_| ())
            .map_err(|_| "expected latitude, longitude")
    }
}

/// Settings retention count setting
pub struct SettingsRetention;

impl SettingKind for SettingsRetention {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::SettingsRetention
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-settings-retention")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.settings_retention.to_string(),
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditSettingsRetention)),
        }
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for SettingsRetention {
    fn submit_view_id(&self) -> ViewId {
        ViewId::SettingsRetentionInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditSettingsRetention
    }

    fn input_label(&self) -> String {
        fl!("settings-general-settings-retention")
    }

    fn input_max_chars(&self) -> usize {
        3
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Integer
    }

    fn current_text(&self, settings: &Settings) -> String {
        settings.settings_retention.to_string()
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.parse::<usize>() {
            settings.settings_retention = value;
        }
        settings.settings_retention.to_string()
    }
}

/// Database backup retention count setting
pub struct DbBackupRetentionSetting;

impl SettingKind for DbBackupRetentionSetting {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::DbBackupRetention
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-db-backup-retention")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        SettingData {
            value: data.settings.db_backup_retention.to_string(),
            widget: WidgetKind::ActionLabel(Event::Select(EntryId::EditDbBackupRetention)),
        }
    }

    fn as_input_kind(&self) -> Option<&dyn InputSettingKind> {
        Some(self)
    }
}

impl InputSettingKind for DbBackupRetentionSetting {
    fn submit_view_id(&self) -> ViewId {
        ViewId::DbBackupRetentionInput
    }

    fn open_entry_id(&self) -> EntryId {
        EntryId::EditDbBackupRetention
    }

    fn input_label(&self) -> String {
        fl!("settings-general-db-backup-retention-input")
    }

    fn input_max_chars(&self) -> usize {
        3
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Integer
    }

    fn current_text(&self, settings: &Settings) -> String {
        settings.db_backup_retention.to_string()
    }

    fn apply_text(&self, text: &str, settings: &mut Settings) -> String {
        if let Ok(value) = text.parse::<usize>() {
            settings.db_backup_retention = value;
        }
        settings.db_backup_retention.to_string()
    }
}

/// Startup mode selection setting (Home or Last File)
pub struct StartupModeSetting;

#[async_trait::async_trait(?Send)]
impl SettingKind for StartupModeSetting {
    fn identity(&self) -> SettingIdentity {
        SettingIdentity::StartupMode
    }

    fn label(&self, _settings: &Settings) -> String {
        fl!("settings-general-startup-mode")
    }

    fn fetch(&self, data: SettingsFetchData) -> SettingData {
        let current = data.settings.startup_mode;
        let entries = vec![
            EntryKind::RadioButton(
                StartupMode::Home.to_i18n_string(),
                EntryId::SetStartupMode(StartupMode::Home),
                current == StartupMode::Home,
            ),
            EntryKind::RadioButton(
                StartupMode::LastFile.to_i18n_string(),
                EntryId::SetStartupMode(StartupMode::LastFile),
                current == StartupMode::LastFile,
            ),
        ];

        SettingData {
            value: current.to_i18n_string(),
            widget: WidgetKind::SubMenu(entries),
        }
    }

    async fn handle(
        &self,
        evt: &Event,
        context: &mut AppContext,
        _bus: &mut Bus,
    ) -> (Option<String>, bool) {
        if let Event::Select(EntryId::SetStartupMode(mode)) = evt {
            context.settings.startup_mode = *mode;
            return (Some(mode.to_i18n_string()), true);
        }
        (None, false)
    }
}

/// Scans the keyboard-layouts directory for available keyboard layouts
fn get_available_layouts(layouts_dir: &Path) -> Result<Vec<String>, Error> {
    let mut layouts = Vec::new();

    if layouts_dir.exists() {
        for entry in fs::read_dir(&layouts_dir)? {
            let entry = entry?;
            let path = entry.path();

            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let layout_name = stem
                        .chars()
                        .enumerate()
                        .map(|(i, c)| {
                            if i == 0 {
                                c.to_uppercase().collect::<String>()
                            } else {
                                c.to_string()
                            }
                        })
                        .collect::<String>();
                    layouts.push(layout_name);
                }
            }
        }
    }

    layouts.sort();
    Ok(layouts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::settings::Settings;
    use crate::view::settings_editor::kinds::{InputSettingKind, ToggleSettings};
    use crate::view::{Bus, EntryId, Event, ToggleEvent};
    use std::collections::VecDeque;

    mod locale {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_set_locale_updates_settings() {
            let setting = Locale;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();
            let locale: Option<unic_langid::LanguageIdentifier> = Some("de-DE".parse().unwrap());
            let event = Event::Select(EntryId::SetLocale(locale.clone()));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert!(result.0.is_some());
            assert_eq!(result.0.unwrap(), "de-DE");
            assert_eq!(context.settings.locale, locale);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = Locale;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
        }
    }

    mod keyboard_layout {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_set_layout_updates_settings() {
            let setting = KeyboardLayout;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();
            let event = Event::Select(EntryId::SetKeyboardLayout("German".to_string()));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert!(result.0.is_some());
            assert_eq!(result.0.unwrap(), "German");
            assert_eq!(context.settings.keyboard_layout, "German");
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = KeyboardLayout;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
        }
    }

    mod wifi_idle_timeout {
        use super::*;
        use crate::settings::WIFI_IDLE_TIMEOUT_MIN_MINUTES;

        #[test]
        fn apply_text_clamps_below_minimum() {
            let setting = WifiIdleTimeout;
            let mut settings = Settings::default();

            let display = setting.apply_text("0.1", &mut settings);

            assert_eq!(settings.wifi_idle_timeout, WIFI_IDLE_TIMEOUT_MIN_MINUTES);
            assert_eq!(display, format!("{:.1}", WIFI_IDLE_TIMEOUT_MIN_MINUTES));
        }

        #[test]
        fn apply_text_keeps_zero_immediate() {
            let setting = WifiIdleTimeout;
            let mut settings = Settings::default();

            let display = setting.apply_text("0", &mut settings);

            assert_eq!(settings.wifi_idle_timeout, 0.0);
            assert_eq!(display, fl!("settings-general-wifi-idle-immediate"));
        }
    }

    mod auto_share {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_toggle_event_toggles_value() {
            let setting = AutoShare;
            let mut context = create_test_context().await;
            context.settings = Settings {
                auto_share: false,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Toggle(ToggleEvent::Setting(ToggleSettings::AutoShare));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert!(result.0.is_some());
            assert_eq!(result.0.unwrap(), "true");
            assert!(context.settings.auto_share);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = AutoShare;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
        }
    }

    mod auto_frontlight {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn brightness_apply_text_parses_and_updates() {
            let setting = AutoFrontlightBrightness;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let display = setting.apply_text("25", &mut context.settings);
            let result = setting
                .handle(
                    &Event::Submit(ViewId::AutoFrontlightBrightnessInput, "25".to_string()),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert_eq!(display, "25%");
            assert_eq!(
                context.settings.auto_frontlight_night_brightness,
                Some(25.0.into())
            );
            assert_eq!(result, (Some("25%".to_string()), true));
            assert!(matches!(
                bus.pop_front(),
                Some(Event::AutoFrontlightConfigChanged)
            ));
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn brightness_apply_text_ignores_invalid_input() {
            let setting = AutoFrontlightBrightness;
            let mut context = create_test_context().await;
            context.settings = Settings {
                auto_frontlight_night_brightness: Some(10.0.into()),
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();

            let display = setting.apply_text("invalid", &mut context.settings);
            let result = setting
                .handle(
                    &Event::Submit(ViewId::AutoFrontlightBrightnessInput, "invalid".to_string()),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert_eq!(display, "10%");
            assert_eq!(
                context.settings.auto_frontlight_night_brightness,
                Some(10.0.into())
            );
            assert_eq!(result, (Some("10%".to_string()), true));
            assert!(matches!(
                bus.pop_front(),
                Some(Event::AutoFrontlightConfigChanged)
            ));
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn manual_coordinates_apply_text_parses_and_updates() {
            let setting = AutoFrontlightManualCoordinates;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let display = setting.apply_text("51.5074, -0.1278", &mut context.settings);
            let result = setting
                .handle(
                    &Event::Submit(
                        ViewId::AutoFrontlightManualCoordinatesInput,
                        "51.5074, -0.1278".to_string(),
                    ),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert_eq!(display, "51.5074, -0.1278");
            assert_eq!(
                context.settings.auto_frontlight_manual_coordinates,
                Some(Coordinates::new(51.5074, -0.1278).unwrap())
            );
            assert_eq!(result, (Some("51.5074, -0.1278".to_string()), true));
            assert!(matches!(
                bus.pop_front(),
                Some(Event::AutoFrontlightConfigChanged)
            ));
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn manual_coordinates_apply_text_clears_on_empty_input() {
            let setting = AutoFrontlightManualCoordinates;
            let mut context = create_test_context().await;
            context.settings = Settings {
                auto_frontlight_manual_coordinates: Some(
                    Coordinates::new(51.5074, -0.1278).unwrap(),
                ),
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();

            let display = setting.apply_text("", &mut context.settings);
            let result = setting
                .handle(
                    &Event::Submit(ViewId::AutoFrontlightManualCoordinatesInput, "".to_string()),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert_eq!(display, fl!("settings-general-not-set"));
            assert_eq!(context.settings.auto_frontlight_manual_coordinates, None);
            assert_eq!(result, (Some(fl!("settings-general-not-set")), true));
            assert!(matches!(
                bus.pop_front(),
                Some(Event::AutoFrontlightConfigChanged)
            ));
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn manual_coordinates_apply_text_ignores_invalid_input() {
            let setting = AutoFrontlightManualCoordinates;
            let mut context = create_test_context().await;
            context.settings = Settings {
                auto_frontlight_manual_coordinates: Some(
                    Coordinates::new(51.5074, -0.1278).unwrap(),
                ),
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();

            let display = setting.apply_text("invalid", &mut context.settings);
            let result = setting
                .handle(
                    &Event::Submit(
                        ViewId::AutoFrontlightManualCoordinatesInput,
                        "invalid".to_string(),
                    ),
                    &mut context,
                    &mut bus,
                )
                .await;

            assert_eq!(display, "51.5074, -0.1278");
            assert_eq!(
                context.settings.auto_frontlight_manual_coordinates,
                Some(Coordinates::new(51.5074, -0.1278).unwrap())
            );
            assert_eq!(result, (Some("51.5074, -0.1278".to_string()), true));
            assert!(matches!(
                bus.pop_front(),
                Some(Event::AutoFrontlightConfigChanged)
            ));
        }
    }

    mod ntp_server {
        use super::*;
        use crate::network_address::NetworkAddress;
        use crate::view::settings_editor::kinds::InputSettingKind;

        #[test]
        fn apply_text_updates_server() {
            let setting = NtpServer;
            let mut settings = Settings::default();

            let display = setting.apply_text("pool.ntp.org", &mut settings);

            assert_eq!(display, "pool.ntp.org");
            assert_eq!(settings.ntp_server.as_str(), "pool.ntp.org");
        }

        #[test]
        fn apply_text_empty_restores_default() {
            let setting = NtpServer;
            let mut settings = Settings {
                ntp_server: "pool.ntp.org".parse().unwrap(),
                ..Default::default()
            };

            let display = setting.apply_text("", &mut settings);

            assert_eq!(display, NetworkAddress::ntp_cloudflare().to_string());
            assert_eq!(settings.ntp_server, NetworkAddress::ntp_cloudflare());
        }

        #[test]
        fn apply_text_ignores_whitespace_only_by_restoring_default() {
            let setting = NtpServer;
            let mut settings = Settings {
                ntp_server: "pool.ntp.org".parse().unwrap(),
                ..Default::default()
            };

            let display = setting.apply_text("   ", &mut settings);

            assert_eq!(display, NetworkAddress::ntp_cloudflare().to_string());
            assert_eq!(settings.ntp_server, NetworkAddress::ntp_cloudflare());
        }

        #[test]
        fn current_text_returns_configured_server() {
            let setting = NtpServer;
            let settings = Settings {
                ntp_server: "pool.ntp.org".parse().unwrap(),
                ..Default::default()
            };

            assert_eq!(setting.current_text(&settings), "pool.ntp.org");
        }

        #[test]
        fn apply_text_ignores_garbage() {
            let setting = NtpServer;
            let mut settings = Settings {
                ntp_server: "pool.ntp.org".parse().unwrap(),
                ..Default::default()
            };

            let display = setting.apply_text("!!!", &mut settings);

            assert_eq!(display, "pool.ntp.org");
            assert_eq!(settings.ntp_server.as_str(), "pool.ntp.org");
        }

        #[test]
        fn apply_text_stores_hostname_and_ipv4() {
            let setting = NtpServer;
            let mut settings = Settings::default();

            assert_eq!(
                setting.apply_text("time.cloudflare.com", &mut settings),
                "time.cloudflare.com"
            );
            assert_eq!(settings.ntp_server.as_str(), "time.cloudflare.com");

            assert_eq!(
                setting.apply_text("192.168.1.1", &mut settings),
                "192.168.1.1"
            );
            assert_eq!(settings.ntp_server.as_str(), "192.168.1.1");
        }

        #[test]
        fn validate_text_rejects_garbage_and_accepts_empty_host_and_ip() {
            let setting = NtpServer;

            assert!(setting.validate_text("!!!").is_err());
            assert!(setting.validate_text("not a host").is_err());
            assert!(setting.validate_text("time..cloudflare.com").is_err());
            assert!(setting.validate_text("").is_ok());
            assert!(setting.validate_text("   ").is_ok());
            assert!(setting.validate_text("time.cloudflare.com").is_ok());
            assert!(setting.validate_text("192.168.1.1").is_ok());
            assert!(setting.validate_text("pool.ntp.org").is_ok());
        }
    }

    mod button_scheme {
        use super::*;
        use crate::settings::ButtonScheme;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_toggle_event_switches_natural_to_inverted() {
            let setting = ButtonScheme;
            let mut context = create_test_context().await;
            context.settings = Settings {
                button_scheme: ButtonScheme::Natural,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Toggle(ToggleEvent::Setting(ToggleSettings::ButtonScheme));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(context.settings.button_scheme, ButtonScheme::Inverted);
            assert_eq!(bus.len(), 1);
            assert!(result.0.is_some());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_toggle_event_switches_inverted_to_natural() {
            let setting = ButtonScheme;
            let mut context = create_test_context().await;
            context.settings = Settings {
                button_scheme: ButtonScheme::Inverted,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Toggle(ToggleEvent::Setting(ToggleSettings::ButtonScheme));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(context.settings.button_scheme, ButtonScheme::Natural);
            assert_eq!(bus.len(), 1);
            assert!(result.0.is_some());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_set_scheme_event_applies_directly() {
            let setting = ButtonScheme;
            let mut context = create_test_context().await;
            context.settings = Settings {
                button_scheme: ButtonScheme::Natural,
                ..Default::default()
            };
            let mut bus: Bus = VecDeque::new();
            let event = Event::Select(EntryId::SetButtonScheme(ButtonScheme::Inverted));

            let result = setting.handle(&event, &mut context, &mut bus).await;

            assert_eq!(context.settings.button_scheme, ButtonScheme::Inverted);
            assert!(result.0.is_some());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn handle_returns_none_for_wrong_event() {
            let setting = ButtonScheme;
            let mut context = create_test_context().await;
            context.settings = Settings::default();
            let mut bus: Bus = VecDeque::new();

            let result = setting
                .handle(&Event::Select(EntryId::About), &mut context, &mut bus)
                .await;

            assert!(result.0.is_none());
        }
    }

    mod settings_retention {
        use super::*;

        #[test]
        fn apply_text_parses_and_updates() {
            let setting = SettingsRetention;
            let mut settings = Settings::default();

            let display = setting.apply_text("10", &mut settings);

            assert_eq!(display, "10");
            assert_eq!(settings.settings_retention, 10);
        }

        #[test]
        fn apply_text_ignores_invalid_input() {
            let setting = SettingsRetention;
            let mut settings = Settings {
                settings_retention: 3,
                ..Default::default()
            };

            let display = setting.apply_text("invalid", &mut settings);

            assert_eq!(settings.settings_retention, 3);
            assert_eq!(display, "3");
        }
    }
}
