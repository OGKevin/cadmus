//! Typed patches. Each field is validated with the rules the device editor uses
//! (`crate::settings::validate`) and then written into `context.settings`.
//! Planning writes nothing, so a rejected field leaves every setting untouched.
//! Side effects the editor triggers are run explicitly after the writes.

use super::convert::{
    autosleep_mode, builtin_image, button_scheme, file_extension, finished_action, interm_kind,
    log_level, startup_mode,
};
use super::intermission::require_still_image;
use super::refresh::{apply_global, refresh_rate_u8};
use super::rows;
use crate::api::proto;
use crate::color::Color;
use crate::device::soft_suspend::SoftSuspendBackend as _;
use crate::device::soft_suspend::mode::AutosleepMode;
use crate::device::{AppContext, DevicePaths as _, set_auto_suspend_alarm};
use crate::document::file_extension::FileExtension;
use crate::settings::{IntermKind, IntermissionDisplay, Settings, validate};
use crate::view::settings_editor::kinds::power::push_autosleep_settings;
use crate::view::settings_editor::kinds::{SettingData, WidgetKind};
use crate::view::settings_editor::{SettingIdentity, SettingKind};
use crate::view::{Bus, EntryId, EntryKind, Event, Hub};
use connectrpc::ConnectError;
use std::path::{Path, PathBuf};

/// Work an on-device setting handler does beyond writing its field, run once
/// after all writes of a request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Locale,
    AutoFrontlight,
    RefreshRates,
}

/// A validated change, applied to the settings once every field passed.
type Write = Box<dyn FnOnce(&mut Settings)>;

/// Autosleep fields a request sets. They reach the soft-suspend backend before
/// any write, so a refusal rejects the whole request.
#[derive(Default)]
struct AutosleepChange {
    mode: Option<AutosleepMode>,
    indicate_led: Option<bool>,
    grace: Option<f32>,
}

/// Everything a validated request changes: field writes, side effects, the
/// alarm and autosleep values to push, and the editor rows to redraw.
#[derive(Default)]
struct Patch {
    writes: Vec<Write>,
    effects: Vec<Effect>,
    autosleep: Option<AutosleepChange>,
    auto_suspend: Option<f32>,
    rows: Vec<usize>,
}

/// Builds a [`Patch`] from a request without touching the settings.
///
/// Every method validates its input against the current `settings` and the
/// device editor rows in `kinds`, and only records what to write. Nothing is
/// applied until the whole request validated, so one bad field rejects it all.
struct Plan<'a> {
    kinds: &'a [Box<dyn SettingKind>],
    settings: &'a Settings,
    install: &'a Path,
    patch: Patch,
}

impl<'a> Plan<'a> {
    /// Starts an empty plan over the current settings and editor rows.
    fn new(kinds: &'a [Box<dyn SettingKind>], settings: &'a Settings, install: &'a Path) -> Self {
        Self {
            kinds,
            settings,
            install,
            patch: Patch::default(),
        }
    }

    /// Returns the validated writes, effects, and changed rows.
    fn finish(self) -> Patch {
        self.patch
    }

    /// Position of the editor row for `identity`. A missing row means this
    /// build or device does not support the setting.
    fn index(&self, identity: &SettingIdentity) -> Result<usize, ConnectError> {
        rows::find(self.kinds, identity).ok_or_else(rows::unsupported)
    }

    /// Current widget and value of the row at `index`, as the device shows it.
    fn data(&self, index: usize) -> SettingData {
        rows::fetch(self.kinds[index].as_ref(), self.settings, self.install)
    }

    /// Records a write that touches no editor row, so nothing redraws for it.
    fn write(&mut self, write: impl FnOnce(&mut Settings) + 'static) {
        self.patch.writes.push(Box::new(write));
    }

    /// Records a write to the setting `identity` and marks its row so the
    /// device editor redraws it. Fails when the setting is unsupported.
    fn set(
        &mut self,
        identity: SettingIdentity,
        write: impl FnOnce(&mut Settings) + 'static,
    ) -> Result<(), ConnectError> {
        let index = self.index(&identity)?;
        self.patch.rows.push(index);
        self.write(write);
        Ok(())
    }

    /// Records a side effect to run once after all writes, at most once each.
    fn effect(&mut self, effect: Effect) {
        if !self.patch.effects.contains(&effect) {
            self.patch.effects.push(effect);
        }
    }

    /// The autosleep fields this request sets, created on first use.
    fn autosleep(&mut self) -> &mut AutosleepChange {
        self.patch
            .autosleep
            .get_or_insert_with(AutosleepChange::default)
    }

    /// Finds the choice `pick` accepts among the options the device offers
    /// for `identity`, so a client cannot pick a font, layout, or language
    /// this device does not have.
    fn offer<T>(
        &self,
        identity: SettingIdentity,
        pick: impl Fn(&EntryId) -> Option<T>,
    ) -> Result<T, ConnectError> {
        let index = self.index(&identity)?;
        let WidgetKind::SubMenu(entries) = self.data(index).widget else {
            return Err(invalid("setting is not a choice"));
        };
        entries
            .iter()
            .find_map(|entry| match entry {
                EntryKind::RadioButton(_, id, _) => pick(id),
                _ => None,
            })
            .ok_or_else(|| invalid("unknown choice"))
    }

    /// Checks that the device offers a choice `wanted` accepts.
    fn offers(
        &self,
        identity: SettingIdentity,
        wanted: impl Fn(&EntryId) -> bool,
    ) -> Result<(), ConnectError> {
        self.offer(identity, |id| wanted(id).then_some(()))
    }

    /// Records a change to the global refresh-rate pair and marks every
    /// refresh-rate row for redraw.
    fn refresh(&mut self, regular: Option<u8>, inverted: Option<u8>) {
        for identity in [
            SettingIdentity::RefreshRate,
            SettingIdentity::RefreshRateRegular,
            SettingIdentity::RefreshRateInverted,
        ] {
            if let Some(index) = rows::find(self.kinds, &identity) {
                self.patch.rows.push(index);
            }
        }
        self.write(move |settings| {
            apply_global(settings, regular, inverted);
        });
        self.effect(Effect::RefreshRates);
    }

    /// Plans the General fields that are set: language, keyboard layout, time
    /// sync, frontlight, Wi-Fi, startup, buttons, and retention.
    fn general(&mut self, update: &proto::GeneralUpdate) -> Result<(), ConnectError> {
        if let Some(tag) = &update.locale {
            let locale = self.offer(SettingIdentity::Locale, |id| match id {
                EntryId::SetLocale(Some(locale)) if locale.to_string() == *tag => {
                    Some(locale.clone())
                }
                _ => None,
            })?;
            self.set(SettingIdentity::Locale, move |s| s.locale = Some(locale))?;
            self.effect(Effect::Locale);
        }
        if let Some(value) = update.auto_share {
            self.set(SettingIdentity::AutoShare, move |s| s.auto_share = value)?;
        }
        if let Some(value) = update.auto_time {
            self.set(SettingIdentity::AutoTime, move |s| s.auto_time = value)?;
        }
        if let Some(server) = &update.ntp_server {
            let server = validate::ntp_server(server).map_err(invalid)?;
            self.set(SettingIdentity::NtpServer, move |s| s.ntp_server = server)?;
        }
        if let Some(value) = update.auto_frontlight {
            self.set(SettingIdentity::AutoFrontlight, move |s| {
                s.auto_frontlight = value;
            })?;
            self.effect(Effect::AutoFrontlight);
        }
        if let Some(value) = update.auto_frontlight_night_brightness {
            let level = validate::night_brightness(value).map_err(invalid)?;
            self.set(SettingIdentity::AutoFrontlightBrightness, move |s| {
                s.auto_frontlight_night_brightness = Some(level);
            })?;
            self.effect(Effect::AutoFrontlight);
        }
        let clear = update
            .clear_auto_frontlight_manual_coordinates
            .unwrap_or(false);
        match (update.auto_frontlight_manual_coordinates.as_option(), clear) {
            (Some(_), true) => {
                return Err(invalid("set coordinates or clear them, not both"));
            }
            (Some(coordinates), false) => {
                let coordinates =
                    validate::coordinates(coordinates.latitude, coordinates.longitude)
                        .map_err(invalid)?;
                self.set(SettingIdentity::AutoFrontlightManualCoordinates, move |s| {
                    s.auto_frontlight_manual_coordinates = Some(coordinates);
                })?;
                self.effect(Effect::AutoFrontlight);
            }
            (None, true) => {
                self.set(SettingIdentity::AutoFrontlightManualCoordinates, |s| {
                    s.auto_frontlight_manual_coordinates = None;
                })?;
                self.effect(Effect::AutoFrontlight);
            }
            (None, false) => {}
        }
        if let Some(value) = update.wifi_idle_timeout {
            let minutes = validate::wifi_idle_timeout_minutes(value).map_err(invalid)?;
            self.set(SettingIdentity::WifiIdleTimeout, move |s| {
                s.wifi_idle_timeout = minutes;
                s.sanitize_wifi_idle_timeout();
            })?;
        }
        if let Some(scheme) = update.button_scheme {
            let scheme = button_scheme(scheme)?;
            self.set(SettingIdentity::ButtonScheme, move |s| {
                s.button_scheme = scheme;
            })?;
        }
        if let Some(layout) = &update.keyboard_layout {
            self.offers(
                SettingIdentity::KeyboardLayout,
                |id| matches!(id, EntryId::SetKeyboardLayout(name) if name == layout),
            )?;
            let layout = layout.clone();
            self.set(SettingIdentity::KeyboardLayout, move |s| {
                s.keyboard_layout = layout;
            })?;
        }
        if let Some(count) = update.settings_retention {
            let count = retention(count)?;
            self.set(SettingIdentity::SettingsRetention, move |s| {
                s.settings_retention = count;
            })?;
        }
        if let Some(count) = update.db_backup_retention {
            let count = retention(count)?;
            self.set(SettingIdentity::DbBackupRetention, move |s| {
                s.db_backup_retention = count;
            })?;
        }
        if let Some(mode) = update.startup_mode {
            let mode = startup_mode(mode)?;
            self.offers(SettingIdentity::StartupMode, move |id| {
                *id == EntryId::SetStartupMode(mode)
            })?;
            self.set(SettingIdentity::StartupMode, move |s| s.startup_mode = mode)?;
        }
        Ok(())
    }

    /// Plans the Power fields that are set. Autosleep fields fail on devices
    /// without soft suspend.
    fn power(&mut self, update: &proto::PowerUpdate) -> Result<(), ConnectError> {
        if let Some(value) = update.auto_suspend {
            let minutes = validate::auto_suspend_minutes(value).map_err(invalid)?;
            self.set(SettingIdentity::AutoSuspend, move |s| {
                s.auto_suspend = minutes
            })?;
            self.patch.auto_suspend = Some(minutes);
        }
        if let Some(value) = update.auto_power_off {
            let days = validate::auto_power_off_days(value).map_err(invalid)?;
            self.set(SettingIdentity::AutoPowerOff, move |s| {
                s.auto_power_off = days;
            })?;
        }
        if let Some(value) = update.sleep_cover {
            self.set(SettingIdentity::SleepCover, move |s| s.sleep_cover = value)?;
        }
        if let Some(mode) = update.autosleep_mode {
            let mode = autosleep_mode(mode)?;
            self.offers(SettingIdentity::AutosleepMode, move |id| {
                *id == EntryId::SetAutosleepMode(mode)
            })?;
            self.set(SettingIdentity::AutosleepMode, move |s| {
                s.autosleep_mode = mode;
            })?;
            self.autosleep().mode = Some(mode);
        }
        if let Some(value) = update.indicate_autosleep_led {
            self.set(SettingIdentity::IndicateAutosleepLed, move |s| {
                s.indicate_autosleep_led = value;
            })?;
            self.autosleep().indicate_led = Some(value);
        }
        if let Some(value) = update.autosleep_grace {
            let seconds = validate::autosleep_grace_seconds(value).map_err(invalid)?;
            self.set(SettingIdentity::AutosleepGrace, move |s| {
                s.autosleep_grace = seconds;
            })?;
            self.autosleep().grace = Some(seconds);
        }
        Ok(())
    }

    /// Plans the Reader fields that are set, including the global refresh-rate
    /// pair. Per-file-type overrides have their own methods.
    fn reader(&mut self, update: &proto::ReaderUpdate) -> Result<(), ConnectError> {
        if let Some(family) = &update.font_family {
            self.offers(
                SettingIdentity::FontFamily,
                |id| matches!(id, EntryId::SetDefaultFontFamily(name) if name == family),
            )?;
            let family = family.clone();
            self.set(SettingIdentity::FontFamily, move |s| {
                s.reader.font_family = family;
            })?;
        }
        if let Some(finished) = update.finished {
            let finished = finished_action(finished)?;
            self.offers(SettingIdentity::FinishedAction, move |id| {
                *id == EntryId::SetFinishedAction(finished)
            })?;
            self.set(SettingIdentity::FinishedAction, move |s| {
                s.reader.finished = finished;
            })?;
        }
        if let Some(set) = update.dithered_kinds.as_option() {
            let extensions = extension_set(set)?;
            self.set(SettingIdentity::DitheredKinds, move |s| {
                s.reader.dithered_kinds = extensions.into_iter().collect();
            })?;
        }
        let regular = update
            .refresh_rate_regular
            .map(refresh_rate_u8)
            .transpose()?;
        let inverted = update
            .refresh_rate_inverted
            .map(refresh_rate_u8)
            .transpose()?;
        if regular.is_some() || inverted.is_some() {
            self.refresh(regular, inverted);
        }
        Ok(())
    }

    /// Plans the intermission fill colour. Images go through
    /// `SetIntermissionImage`.
    fn intermissions(&mut self, update: &proto::IntermissionUpdate) -> Result<(), ConnectError> {
        if let Some(hex) = &update.fill_color {
            let color = Color::from_hex(hex).ok_or_else(|| invalid("invalid RGB color"))?;
            self.set(SettingIdentity::IntermissionFillColor, move |s| {
                s.intermissions.set_fill_color(color);
            })?;
        }
        Ok(())
    }

    /// Plans the Telemetry fields that are set. Fields this build does not
    /// support fail.
    fn telemetry(&mut self, update: &proto::TelemetryUpdate) -> Result<(), ConnectError> {
        if let Some(value) = update.logging_enabled {
            self.set(SettingIdentity::LoggingEnabled, move |s| {
                s.logging.enabled = value;
            })?;
        }
        if let Some(level) = update.log_level {
            let level = log_level(level)?;
            self.offers(SettingIdentity::LogLevel, move |id| {
                *id == EntryId::SetLogLevel(level)
            })?;
            self.set(SettingIdentity::LogLevel, move |s| {
                s.logging.level = level.to_string();
            })?;
        }
        if let Some(value) = update.enable_third_party_log {
            self.set(SettingIdentity::EnableThirdPartyLog, move |s| {
                s.logging.enable_third_party_log = value;
            })?;
        }
        if let Some(endpoint) = &update.otlp_endpoint {
            let identity = rows::OTLP_ENDPOINT.ok_or_else(rows::unsupported)?;
            let endpoint = validate::endpoint(endpoint);
            self.set(identity, move |s| s.logging.otlp_endpoint = endpoint)?;
        }
        if let Some(endpoint) = &update.pyroscope_endpoint {
            let identity = rows::PYROSCOPE_ENDPOINT.ok_or_else(rows::unsupported)?;
            let endpoint = validate::endpoint(endpoint);
            self.set(identity, move |s| s.logging.pyroscope_endpoint = endpoint)?;
        }
        if let Some(value) = update.enable_kern_log {
            let identity = rows::KERN_LOG.ok_or_else(rows::unsupported)?;
            self.set(identity, move |s| s.logging.enable_kern_log = value)?;
        }
        if let Some(value) = update.enable_dbus_log {
            let identity = rows::DBUS_LOG.ok_or_else(rows::unsupported)?;
            self.set(identity, move |s| s.logging.enable_dbus_log = value)?;
        }
        Ok(())
    }

    /// Plans the Import fields that are set.
    fn import(&mut self, update: &proto::ImportUpdate) -> Result<(), ConnectError> {
        if let Some(value) = update.sync_metadata {
            self.set(SettingIdentity::ImportSyncMetadata, move |s| {
                s.import.sync_metadata = value;
            })?;
        }
        if let Some(set) = update.metadata_kinds.as_option() {
            let extensions = extension_set(set)?;
            self.set(SettingIdentity::MetadataKinds, move |s| {
                s.import.metadata_kinds = extensions.into_iter().collect();
            })?;
        }
        if let Some(set) = update.allowed_kinds.as_option() {
            let extensions = extension_set(set)?;
            self.set(SettingIdentity::AllowedKinds, move |s| {
                s.import.allowed_kinds = extensions.into_iter().collect();
            })?;
        }
        Ok(())
    }
}

/// Applies an `UpdateSettings` request. Fields that are unset are left alone.
pub(super) async fn update(
    request: proto::UpdateSettingsRequest,
    hub: &Hub,
    bus: &mut Bus,
    context: &mut AppContext,
) -> Result<(), ConnectError> {
    let kinds = rows::kinds(context).await;
    let install = context.device.install_dir();
    let patch = plan_update(&request, &kinds, &context.settings, &install)?;
    apply(patch, &kinds, &install, hub, bus, context).await
}

/// Validates every group in the request and returns the combined patch.
fn plan_update(
    request: &proto::UpdateSettingsRequest,
    kinds: &[Box<dyn SettingKind>],
    settings: &Settings,
    install: &Path,
) -> Result<Patch, ConnectError> {
    let mut plan = Plan::new(kinds, settings, install);
    if let Some(general) = request.general.as_option() {
        plan.general(general)?;
    }
    if let Some(power) = request.power.as_option() {
        plan.power(power)?;
    }
    if let Some(reader) = request.reader.as_option() {
        plan.reader(reader)?;
    }
    if let Some(intermissions) = request.intermissions.as_option() {
        plan.intermissions(intermissions)?;
    }
    if let Some(telemetry) = request.telemetry.as_option() {
        plan.telemetry(telemetry)?;
    }
    if let Some(import) = request.r#import.as_option() {
        plan.import(import)?;
    }
    Ok(plan.finish())
}

/// Sets the suspend, power-off, or share intermission image to a built-in image or a still image file.
pub(super) async fn set_intermission_image(
    request: proto::SetIntermissionImageRequest,
    hub: &Hub,
    bus: &mut Bus,
    context: &mut AppContext,
) -> Result<(), ConnectError> {
    let kinds = rows::kinds(context).await;
    let install = context.device.install_dir();
    let patch = plan_intermission(request, &kinds, &context.settings, &install).await?;
    apply(patch, &kinds, &install, hub, bus, context).await
}

/// Validates a `SetIntermissionImage` request: a built-in image the device
/// offers, or an existing still image file.
async fn plan_intermission(
    request: proto::SetIntermissionImageRequest,
    kinds: &[Box<dyn SettingKind>],
    settings: &Settings,
    install: &Path,
) -> Result<Patch, ConnectError> {
    let kind = interm_kind(request.kind)?;
    let identity = match kind {
        IntermKind::Suspend => SettingIdentity::IntermissionSuspend,
        IntermKind::PowerOff => SettingIdentity::IntermissionPowerOff,
        IntermKind::Share => SettingIdentity::IntermissionShare,
    };
    let mut plan = Plan::new(kinds, settings, install);
    match request.image {
        Some(proto::set_intermission_image_request::Image::Builtin(builtin)) => {
            let display = builtin_image(builtin)?;
            plan.offers(
                identity.clone(),
                |id| matches!(id, EntryId::SetIntermission(k, d) if *k == kind && *d == display),
            )?;
            plan.set(identity, move |s| {
                s.intermissions.set_display(kind, display);
            })?;
        }
        Some(proto::set_intermission_image_request::Image::Path(path)) => {
            let path = PathBuf::from(path);
            require_still_image(&path).await?;
            plan.set(identity, move |s| {
                s.intermissions[kind] = IntermissionDisplay::Image(path);
            })?;
        }
        None => return Err(invalid("missing image")),
    }
    Ok(plan.finish())
}

/// Writes a validated patch, runs its side effects, and redraws the editor
/// rows whose displayed value changed.
///
/// The AutoSuspend alarm and the autosleep fields reach the device before
/// anything is written, so a refusal rejects the whole request with nothing changed.
async fn apply(
    patch: Patch,
    kinds: &[Box<dyn SettingKind>],
    install: &Path,
    hub: &Hub,
    bus: &mut Bus,
    context: &mut AppContext,
) -> Result<(), ConnectError> {
    let Patch {
        writes,
        effects,
        auto_suspend,
        autosleep,
        rows: mut indices,
    } = patch;
    indices.sort_unstable();
    indices.dedup();
    let before: Vec<String> = indices
        .iter()
        .map(|&index| rows::fetch(kinds[index].as_ref(), &context.settings, install).value)
        .collect();
    if let Some(minutes) = auto_suspend {
        push_auto_suspend(minutes, context).await?;
    }
    if let Some(change) = autosleep
        && let Err(error) = push_autosleep(&change, context).await
    {
        if auto_suspend.is_some() {
            push_auto_suspend(context.settings.auto_suspend, context)
                .await
                .ok();
        }
        return Err(error);
    }
    for write in writes {
        write(&mut context.settings);
    }
    for effect in effects {
        match effect {
            Effect::Locale => crate::i18n::init(context.settings.locale.as_ref()),
            Effect::AutoFrontlight => bus.push_back(Event::AutoFrontlightConfigChanged),
            Effect::RefreshRates => rows::refresh_rates_changed(hub),
        }
    }
    for (index, before) in indices.into_iter().zip(before) {
        let kind = kinds[index].as_ref();
        let value = rows::fetch(kind, &context.settings, install).value;
        if value != before {
            rows::notify(kind.identity(), value, hub);
        }
    }
    Ok(())
}

/// Pushes the autosleep fields a request sets to the soft-suspend backend. The
/// fields it leaves unset keep their current value.
///
/// On a refusal the LED and grace delay are pushed back to their saved values,
/// because the backend may have taken them before refusing the mode, and the
/// request changes nothing. No notification is shown; the caller gets the error.
async fn push_autosleep(
    change: &AutosleepChange,
    context: &mut AppContext,
) -> Result<(), ConnectError> {
    let mut proposed = context.settings.clone();
    if let Some(mode) = change.mode {
        proposed.autosleep_mode = mode;
    }
    if let Some(led) = change.indicate_led {
        proposed.indicate_autosleep_led = led;
    }
    if let Some(grace) = change.grace {
        proposed.autosleep_grace = grace;
    }
    let result = push_autosleep_settings(
        &context.inhibitor,
        proposed.autosleep_mode,
        proposed.indicate_autosleep_led,
        proposed.autosleep_grace_duration(),
    )
    .await;
    if let Err(error) = result {
        tracing::error!(error = %error, "failed to apply autosleep settings");
        context
            .inhibitor
            .set_indicate_autosleep_led(context.settings.indicate_autosleep_led);
        context
            .inhibitor
            .set_autosleep_grace(context.settings.autosleep_grace_duration());
        return Err(ConnectError::failed_precondition(
            "the device refused the autosleep settings",
        ));
    }
    Ok(())
}

/// Changes the AutoSuspend alarm to the proposed `minutes` before any write. A
/// failed change is logged and rejects the request.
async fn push_auto_suspend(minutes: f32, context: &mut AppContext) -> Result<(), ConnectError> {
    set_auto_suspend_alarm(context, minutes)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "failed to change AutoSuspend alarm");
            ConnectError::failed_precondition("the device could not change the auto-suspend alarm")
        })
}

fn invalid(message: &'static str) -> ConnectError {
    ConnectError::invalid_argument(message)
}

/// Converts a retention count to the settings' `usize`.
fn retention(count: u32) -> Result<usize, ConnectError> {
    usize::try_from(count).map_err(|_| invalid("value out of range"))
}

/// Converts a wire file-type set, rejecting unknown file types.
fn extension_set(set: &proto::ExtensionSet) -> Result<Vec<FileExtension>, ConnectError> {
    set.extensions
        .iter()
        .map(|extension| file_extension(*extension))
        .collect()
}
