//! Builds the typed settings document from the device-editor rows and settings.

use super::convert::{
    autosleep_mode_wire, button_scheme_wire, extension_wire, finished_action_wire, log_level_wire,
    startup_mode_wire,
};
use super::intermission::image_message;
use super::libraries::library_message;
use super::rows;
use crate::api::proto;
use crate::device::AppContext;
use crate::device::DevicePaths as _;
use crate::device::soft_suspend::SoftSuspendBackend as _;
use crate::document::file_extension::FileExtension;
use crate::i18n::DEFAULT_LOCALE;
use crate::settings::{IntermKind, Settings};
use crate::view::EntryId;
use crate::view::settings_editor::{SettingIdentity, SettingKind};
use buffa::EnumValue;
use std::path::Path;

pub(super) async fn read(context: &AppContext) -> proto::SettingsDocument {
    let kinds = rows::kinds(context).await;
    build(&kinds, context)
}

fn build(kinds: &[Box<dyn SettingKind>], context: &AppContext) -> proto::SettingsDocument {
    let settings = &context.settings;
    let install = context.device.install_dir();
    proto::SettingsDocument {
        general: Some(general(settings)).into(),
        power: Some(power(kinds, settings)).into(),
        reader: Some(reader(settings)).into(),
        intermissions: Some(intermissions(settings)).into(),
        telemetry: Some(telemetry(kinds, settings)).into(),
        r#import: Some(import(settings)).into(),
        libraries: settings.libraries.iter().map(library_message).collect(),
        selected_library: to_u32(settings.selected_library),
        available: Some(available(kinds, context, &install)).into(),
        ..Default::default()
    }
}

fn general(settings: &Settings) -> proto::GeneralSettings {
    proto::GeneralSettings {
        locale: settings
            .locale
            .as_ref()
            .map_or_else(|| DEFAULT_LOCALE.to_owned(), ToString::to_string),
        auto_share: settings.auto_share,
        auto_time: settings.auto_time,
        ntp_server: settings.ntp_server.to_string(),
        auto_frontlight: settings.auto_frontlight,
        auto_frontlight_night_brightness: settings
            .auto_frontlight_night_brightness
            .map_or(0.0, f32::from),
        auto_frontlight_manual_coordinates: settings
            .auto_frontlight_manual_coordinates
            .as_ref()
            .map(|coordinates| proto::Coordinates {
                latitude: coordinates.latitude(),
                longitude: coordinates.longitude(),
                ..Default::default()
            })
            .into(),
        wifi_idle_timeout: settings.wifi_idle_timeout,
        button_scheme: button_scheme_wire(settings.button_scheme),
        keyboard_layout: settings.keyboard_layout.clone(),
        settings_retention: to_u32(settings.settings_retention),
        db_backup_retention: to_u32(settings.db_backup_retention),
        startup_mode: startup_mode_wire(settings.startup_mode),
        ..Default::default()
    }
}

fn power(kinds: &[Box<dyn SettingKind>], settings: &Settings) -> proto::PowerSettings {
    proto::PowerSettings {
        auto_suspend: settings.auto_suspend,
        auto_power_off: settings.auto_power_off,
        sleep_cover: settings.sleep_cover,
        autosleep_mode: rows::present(kinds, &SettingIdentity::AutosleepMode)
            .then(|| autosleep_mode_wire(settings.autosleep_mode)),
        indicate_autosleep_led: rows::present(kinds, &SettingIdentity::IndicateAutosleepLed)
            .then_some(settings.indicate_autosleep_led),
        autosleep_grace: rows::present(kinds, &SettingIdentity::AutosleepGrace)
            .then_some(settings.autosleep_grace),
        ..Default::default()
    }
}

fn reader(settings: &Settings) -> proto::ReaderSettings {
    let refresh = &settings.reader.refresh_rate;
    let mut overrides: Vec<_> = refresh.by_kind.iter().collect();
    overrides.sort_by_key(|(extension, _)| extension.as_str());
    proto::ReaderSettings {
        font_family: settings.reader.font_family.clone(),
        finished: finished_action_wire(settings.reader.finished),
        dithered_kinds: extensions(settings.reader.dithered_kinds.iter().copied()),
        refresh_rate_regular: u32::from(refresh.global.regular),
        refresh_rate_inverted: u32::from(refresh.global.inverted),
        refresh_rate_overrides: overrides
            .into_iter()
            .map(|(extension, pair)| proto::RefreshRateOverride {
                extension: extension_wire(*extension),
                regular: u32::from(pair.regular),
                inverted: u32::from(pair.inverted),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn intermissions(settings: &Settings) -> proto::IntermissionSettings {
    proto::IntermissionSettings {
        suspend: Some(image_message(&settings.intermissions[IntermKind::Suspend])).into(),
        power_off: Some(image_message(&settings.intermissions[IntermKind::PowerOff])).into(),
        share: Some(image_message(&settings.intermissions[IntermKind::Share])).into(),
        fill_color: settings.intermissions.fill_color().to_hex(),
        ..Default::default()
    }
}

fn telemetry(kinds: &[Box<dyn SettingKind>], settings: &Settings) -> proto::TelemetrySettings {
    let logging = &settings.logging;
    proto::TelemetrySettings {
        logging_enabled: logging.enabled,
        log_level: log_level_wire(
            crate::logging::base_level(&logging.level)
                .parse::<tracing::Level>()
                .unwrap_or(tracing::Level::INFO),
        ),
        enable_third_party_log: logging.enable_third_party_log,
        otlp_endpoint: rows::OTLP_ENDPOINT
            .filter(|id| rows::present(kinds, id))
            .map(|_| logging.otlp_endpoint.clone().unwrap_or_default()),
        pyroscope_endpoint: rows::PYROSCOPE_ENDPOINT
            .filter(|id| rows::present(kinds, id))
            .map(|_| logging.pyroscope_endpoint.clone().unwrap_or_default()),
        enable_kern_log: rows::KERN_LOG
            .filter(|id| rows::present(kinds, id))
            .map(|_| logging.enable_kern_log),
        enable_dbus_log: rows::DBUS_LOG
            .filter(|id| rows::present(kinds, id))
            .map(|_| logging.enable_dbus_log),
        ..Default::default()
    }
}

fn import(settings: &Settings) -> proto::ImportSettings {
    proto::ImportSettings {
        sync_metadata: settings.import.sync_metadata,
        metadata_kinds: extensions(settings.import.metadata_kinds.iter().copied()),
        allowed_kinds: extensions(settings.import.allowed_kinds.iter().copied()),
        ..Default::default()
    }
}

fn available(
    kinds: &[Box<dyn SettingKind>],
    context: &AppContext,
    install: &Path,
) -> proto::AvailableOptions {
    let settings = &context.settings;
    proto::AvailableOptions {
        font_families: choice_values(
            kinds,
            settings,
            install,
            SettingIdentity::FontFamily,
            |id| match id {
                EntryId::SetDefaultFontFamily(family) => Some(family),
                _ => None,
            },
        ),
        keyboard_layouts: choice_values(
            kinds,
            settings,
            install,
            SettingIdentity::KeyboardLayout,
            |id| match id {
                EntryId::SetKeyboardLayout(layout) => Some(layout),
                _ => None,
            },
        ),
        locales: choice_values(
            kinds,
            settings,
            install,
            SettingIdentity::Locale,
            |id| match id {
                EntryId::SetLocale(Some(locale)) => Some(locale.to_string()),
                _ => None,
            },
        ),
        autosleep_modes: if rows::present(kinds, &SettingIdentity::AutosleepMode) {
            context
                .inhibitor
                .available_modes()
                .into_iter()
                .map(autosleep_mode_wire)
                .collect()
        } else {
            Vec::new()
        },
        ..Default::default()
    }
}

fn choice_values<T>(
    kinds: &[Box<dyn SettingKind>],
    settings: &Settings,
    install: &Path,
    identity: SettingIdentity,
    pick: impl Fn(EntryId) -> Option<T>,
) -> Vec<T> {
    rows::find(kinds, &identity)
        .map(|index| rows::radio_ids(rows::fetch(kinds[index].as_ref(), settings, install).widget))
        .unwrap_or_default()
        .into_iter()
        .filter_map(pick)
        .collect()
}

fn extensions(extensions: impl Iterator<Item = FileExtension>) -> Vec<EnumValue<proto::Extension>> {
    let mut extensions: Vec<FileExtension> = extensions.collect();
    extensions.sort_by_key(|extension| extension.as_str());
    extensions.into_iter().map(extension_wire).collect()
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
