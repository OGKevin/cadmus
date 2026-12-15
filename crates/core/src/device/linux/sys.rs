//! Bindgen output for the Linux kernel UAPI: framebuffer and RTC structs,
//! their ioctl request numbers, the evdev request numbers, and `tzset`.
//!
//! Generated at build time from `<linux/fb.h>`, `<linux/rtc.h>`,
//! `<linux/input.h>`, `<linux/i2c.h>`, `<linux/i2c-dev.h>` and `<time.h>` by
//! `build_deps::bindings`.

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code,
    clippy::all
)]

include!(concat!(env!("OUT_DIR"), "/linux.rs"));
