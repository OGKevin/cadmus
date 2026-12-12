//! Conversions between device settings types and the wire enums.

use crate::api::proto;
use crate::device::soft_suspend::mode::AutosleepMode;
use crate::document::file_extension::FileExtension;
use crate::settings::{ButtonScheme, FinishedAction, IntermKind, IntermissionDisplay, StartupMode};
use buffa::EnumValue;
use connectrpc::ConnectError;

fn unknown_choice() -> ConnectError {
    ConnectError::invalid_argument("unknown choice")
}

pub(super) fn button_scheme(
    value: EnumValue<proto::ButtonScheme>,
) -> Result<ButtonScheme, ConnectError> {
    match value.as_known() {
        Some(proto::ButtonScheme::Natural) => Ok(ButtonScheme::Natural),
        Some(proto::ButtonScheme::Inverted) => Ok(ButtonScheme::Inverted),
        Some(proto::ButtonScheme::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn button_scheme_wire(value: ButtonScheme) -> EnumValue<proto::ButtonScheme> {
    EnumValue::from(match value {
        ButtonScheme::Natural => proto::ButtonScheme::Natural,
        ButtonScheme::Inverted => proto::ButtonScheme::Inverted,
    })
}

pub(super) fn startup_mode(
    value: EnumValue<proto::StartupMode>,
) -> Result<StartupMode, ConnectError> {
    match value.as_known() {
        Some(proto::StartupMode::Home) => Ok(StartupMode::Home),
        Some(proto::StartupMode::LastFile) => Ok(StartupMode::LastFile),
        Some(proto::StartupMode::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn startup_mode_wire(value: StartupMode) -> EnumValue<proto::StartupMode> {
    EnumValue::from(match value {
        StartupMode::Home => proto::StartupMode::Home,
        StartupMode::LastFile => proto::StartupMode::LastFile,
    })
}

pub(super) fn autosleep_mode(
    value: EnumValue<proto::AutosleepMode>,
) -> Result<AutosleepMode, ConnectError> {
    match value.as_known() {
        Some(proto::AutosleepMode::Off) => Ok(AutosleepMode::Off),
        Some(proto::AutosleepMode::Freeze) => Ok(AutosleepMode::Freeze),
        Some(proto::AutosleepMode::Mem) => Ok(AutosleepMode::Mem),
        Some(proto::AutosleepMode::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn autosleep_mode_wire(value: AutosleepMode) -> EnumValue<proto::AutosleepMode> {
    EnumValue::from(match value {
        AutosleepMode::Off => proto::AutosleepMode::Off,
        AutosleepMode::Freeze => proto::AutosleepMode::Freeze,
        AutosleepMode::Mem => proto::AutosleepMode::Mem,
    })
}

pub(super) fn finished_action(
    value: EnumValue<proto::FinishedAction>,
) -> Result<FinishedAction, ConnectError> {
    match value.as_known() {
        Some(proto::FinishedAction::Notify) => Ok(FinishedAction::Notify),
        Some(proto::FinishedAction::Close) => Ok(FinishedAction::Close),
        Some(proto::FinishedAction::GoToNext) => Ok(FinishedAction::GoToNext),
        Some(proto::FinishedAction::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn finished_action_wire(value: FinishedAction) -> EnumValue<proto::FinishedAction> {
    EnumValue::from(match value {
        FinishedAction::Notify => proto::FinishedAction::Notify,
        FinishedAction::Close => proto::FinishedAction::Close,
        FinishedAction::GoToNext => proto::FinishedAction::GoToNext,
    })
}

/// `None` is the inherited reader-wide action.
pub(super) fn library_finished(
    value: EnumValue<proto::LibraryFinishedAction>,
) -> Result<Option<FinishedAction>, ConnectError> {
    match value.as_known() {
        Some(proto::LibraryFinishedAction::Inherit) => Ok(None),
        Some(proto::LibraryFinishedAction::Notify) => Ok(Some(FinishedAction::Notify)),
        Some(proto::LibraryFinishedAction::Close) => Ok(Some(FinishedAction::Close)),
        Some(proto::LibraryFinishedAction::GoToNext) => Ok(Some(FinishedAction::GoToNext)),
        Some(proto::LibraryFinishedAction::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn library_finished_wire(
    value: Option<FinishedAction>,
) -> EnumValue<proto::LibraryFinishedAction> {
    EnumValue::from(match value {
        None => proto::LibraryFinishedAction::Inherit,
        Some(FinishedAction::Notify) => proto::LibraryFinishedAction::Notify,
        Some(FinishedAction::Close) => proto::LibraryFinishedAction::Close,
        Some(FinishedAction::GoToNext) => proto::LibraryFinishedAction::GoToNext,
    })
}

pub(super) fn log_level(value: EnumValue<proto::LogLevel>) -> Result<tracing::Level, ConnectError> {
    match value.as_known() {
        Some(proto::LogLevel::Trace) => Ok(tracing::Level::TRACE),
        Some(proto::LogLevel::Debug) => Ok(tracing::Level::DEBUG),
        Some(proto::LogLevel::Info) => Ok(tracing::Level::INFO),
        Some(proto::LogLevel::Warn) => Ok(tracing::Level::WARN),
        Some(proto::LogLevel::Error) => Ok(tracing::Level::ERROR),
        Some(proto::LogLevel::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn log_level_wire(level: tracing::Level) -> EnumValue<proto::LogLevel> {
    let known = if level == tracing::Level::TRACE {
        proto::LogLevel::Trace
    } else if level == tracing::Level::DEBUG {
        proto::LogLevel::Debug
    } else if level == tracing::Level::INFO {
        proto::LogLevel::Info
    } else if level == tracing::Level::WARN {
        proto::LogLevel::Warn
    } else {
        proto::LogLevel::Error
    };
    EnumValue::from(known)
}

pub(super) fn interm_kind(
    value: EnumValue<proto::IntermissionKind>,
) -> Result<IntermKind, ConnectError> {
    match value.as_known() {
        Some(proto::IntermissionKind::Suspend) => Ok(IntermKind::Suspend),
        Some(proto::IntermissionKind::PowerOff) => Ok(IntermKind::PowerOff),
        Some(proto::IntermissionKind::Share) => Ok(IntermKind::Share),
        Some(proto::IntermissionKind::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn builtin_image(
    value: EnumValue<proto::BuiltinImage>,
) -> Result<IntermissionDisplay, ConnectError> {
    match value.as_known() {
        Some(proto::BuiltinImage::Logo) => Ok(IntermissionDisplay::Logo),
        Some(proto::BuiltinImage::Cover) => Ok(IntermissionDisplay::Cover),
        Some(proto::BuiltinImage::Calendar) => Ok(IntermissionDisplay::Calendar),
        Some(proto::BuiltinImage::Blank) => Ok(IntermissionDisplay::Blank),
        Some(proto::BuiltinImage::BlankInverted) => Ok(IntermissionDisplay::BlankInverted),
        Some(proto::BuiltinImage::Unspecified) | None => Err(unknown_choice()),
    }
}

pub(super) fn file_extension(
    value: EnumValue<proto::Extension>,
) -> Result<FileExtension, ConnectError> {
    let invalid = || ConnectError::invalid_argument("unknown file type");
    match value.as_known() {
        Some(proto::Extension::Unspecified) | None => Err(invalid()),
        Some(extension) => FileExtension::try_from(extension).map_err(|_| invalid()),
    }
}

pub(super) fn extension_wire(extension: FileExtension) -> EnumValue<proto::Extension> {
    EnumValue::from(proto::Extension::from(extension))
}
