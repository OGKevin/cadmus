#![cfg_attr(
    docsrs,
    allow(rustdoc::broken_intra_doc_links, rustdoc::private_intra_doc_links)
)]
#![recursion_limit = "256"]

#[cfg(all(not(test), not(feature = "device")))]
compile_error!("A device feature must be enabled");

#[cfg(all(feature = "test", not(any(feature = "kobo", feature = "emulator"))))]
compile_error!("The test feature requires a device feature flag");

extern crate self as cadmus_core;

#[macro_use]
pub mod geom;

pub mod api;
pub mod assets;
pub(crate) mod color;
pub mod context;
pub mod crypto;
pub mod db;
pub mod device;
cfg_select! {
    feature = "bench" => { pub mod dictionary; }
    _ => { mod dictionary; }
}
pub use dictionary::DictionaryDb;
pub mod document;
pub mod encryption;
pub mod font;
pub mod framebuffer;
pub(crate) mod frontlight;
pub(crate) mod fs;
pub(crate) mod geolocation;
pub mod gesture;
pub mod github;
pub mod helpers;
pub mod http;
pub mod i18n;
pub mod icons;
pub mod input;
pub mod lease;
pub mod library;
pub mod lightsensor;
pub mod logging;
pub(crate) mod mdns;
mod memory;
pub mod metadata;
pub(crate) mod network_address;
pub mod ota;
pub use device::rtc::{AlarmManager, AlarmType, AlarmWhen, ClockInstant};
pub mod runtime;
pub mod settings;
pub mod task;
#[cfg(any(feature = "profiling", feature = "tracing"))]
pub mod telemetry;
pub(crate) mod time_manager;
mod unit;
pub mod unix_signals;
pub mod version;
pub mod view;

pub use anyhow;
pub use chrono;
pub use ctor;
pub use globset;
pub use png;
pub use rand_core;
pub use rand_xoshiro;
pub use serde;
pub use serde_json;
pub use walkdir;
