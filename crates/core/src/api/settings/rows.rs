//! Device-editor rows: the single source of setting identities, widgets, and side effects.

use crate::device::AppContext;
use crate::settings::Settings;
use crate::view::settings_editor::kinds::{SettingData, SettingsFetchData, WidgetKind};
use crate::view::settings_editor::{Category, SettingIdentity, SettingKind, SettingsEvent};
use crate::view::{EntryId, EntryKind, Event, Hub};
use connectrpc::ConnectError;
use std::path::Path;

#[cfg(feature = "tracing")]
pub(super) const OTLP_ENDPOINT: Option<SettingIdentity> = Some(SettingIdentity::OtlpEndpoint);
#[cfg(not(feature = "tracing"))]
pub(super) const OTLP_ENDPOINT: Option<SettingIdentity> = None;

#[cfg(feature = "profiling")]
pub(super) const PYROSCOPE_ENDPOINT: Option<SettingIdentity> =
    Some(SettingIdentity::PyroscopeEndpoint);
#[cfg(not(feature = "profiling"))]
pub(super) const PYROSCOPE_ENDPOINT: Option<SettingIdentity> = None;

#[cfg(all(feature = "test", feature = "kobo"))]
pub(super) const KERN_LOG: Option<SettingIdentity> = Some(SettingIdentity::EnableKernLog);
#[cfg(not(all(feature = "test", feature = "kobo")))]
pub(super) const KERN_LOG: Option<SettingIdentity> = None;

#[cfg(all(feature = "test", feature = "kobo"))]
pub(super) const DBUS_LOG: Option<SettingIdentity> = Some(SettingIdentity::EnableDbusLog);
#[cfg(not(all(feature = "test", feature = "kobo")))]
pub(super) const DBUS_LOG: Option<SettingIdentity> = None;

/// Rows the API exposes: every device-editor row except dictionaries and full import.
pub(crate) async fn kinds(context: &AppContext) -> Vec<Box<dyn SettingKind>> {
    let mut kinds = Vec::new();
    for category in Category::all() {
        if matches!(category, Category::Dictionaries) {
            continue;
        }
        kinds.extend(category.settings(context, None).await);
    }
    kinds.retain(|kind| kind.identity() != SettingIdentity::ForceFullImport);
    kinds
}

pub(super) fn find(kinds: &[Box<dyn SettingKind>], identity: &SettingIdentity) -> Option<usize> {
    kinds.iter().position(|kind| kind.identity() == *identity)
}

pub(super) fn present(kinds: &[Box<dyn SettingKind>], identity: &SettingIdentity) -> bool {
    find(kinds, identity).is_some()
}

pub(super) fn unsupported() -> ConnectError {
    ConnectError::failed_precondition("setting is not supported on this device")
}

pub(super) fn fetch(kind: &dyn SettingKind, settings: &Settings, install: &Path) -> SettingData {
    kind.fetch(SettingsFetchData {
        settings,
        install_dir: Some(install),
    })
}

/// Entry ids of the radio buttons a choice row offers.
pub(super) fn radio_ids(widget: WidgetKind) -> Vec<EntryId> {
    match widget {
        WidgetKind::SubMenu(entries) => entries
            .into_iter()
            .filter_map(|entry| match entry {
                EntryKind::RadioButton(_, id, _) => Some(id),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn notify(identity: SettingIdentity, value: String, hub: &Hub) {
    hub.send(
        Event::Settings(SettingsEvent::UpdateValue {
            kind: identity,
            value,
        })
        .into(),
    )
    .ok();
}

pub(super) fn libraries_changed(hub: &Hub) {
    hub.send(Event::Settings(SettingsEvent::LibrariesChanged).into())
        .ok();
}

/// Tells the open refresh-rate editor to rebuild its rows.
pub(super) fn refresh_rates_changed(hub: &Hub) {
    hub.send(Event::Settings(SettingsEvent::RefreshRatesChanged).into())
        .ok();
}
