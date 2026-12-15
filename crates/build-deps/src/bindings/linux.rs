//! Linux kernel unit (Linux targets only). Wrapper headers: `linux/fb.h`,
//! `linux/rtc.h`, `linux/input.h`, `linux/i2c.h`, `linux/i2c-dev.h`, `time.h`.
//! Include path: the toolchain sysroot (Kobo) or the system headers (native
//! and skip).
//!
//! `linux/input.h` includes `linux/input-event-codes.h`. The event, key, button
//! and axis codes the input pipeline uses are allowlisted from that header by
//! exact name. [`Unit::macro_types`] emits the evdev event, key, button, axis
//! and bus macros as `u16`, `RTC_AF` as `u32`, and the I2C SMBus constants as
//! the `u8`, `u32` and `c_ulong` types kx122 uses, so
//! `crate::device::linux::input::codes` re-exports the generated constants
//! directly on Linux.
//!
//! Ioctl request numbers are function-like macro expansions (`_IOR(...)`), so
//! they are [`Unit::computed_constants`]. `EVIOCGNAME(len)`, `EVIOCGBIT(ev,
//! len)` and `EVIOCGABS(abs)` also take parameters; Cadmus binds one named
//! instance per request it issues, so every number still comes from the header.

use bindgen::callbacks::IntKind;

use super::{Context, Mode, Unit, kobo_sysroot};

/// Request numbers Cadmus issues, evaluated by clang from the UAPI headers.
///
/// The `EVIOC*` lengths match the buffers
/// `device/linux/input/discovery/probe.rs` passes:
/// a 4-byte `EV_*` bitmap, an 8-byte `EV_ABS` bitmap and a 256-byte name.
/// `EVIOCGABS(0)` is the base request; the axis is added to its number field.
const COMPUTED: [(&str, &str); 11] = [
    ("RTC_RD_TIME", "RTC_RD_TIME"),
    ("RTC_SET_TIME", "RTC_SET_TIME"),
    ("RTC_WKALM_RD", "RTC_WKALM_RD"),
    ("RTC_WKALM_SET", "RTC_WKALM_SET"),
    ("RTC_AIE_OFF", "RTC_AIE_OFF"),
    ("EVIOCGID", "EVIOCGID"),
    ("CADMUS_EVIOCGBIT_EV", "EVIOCGBIT(0, 4)"),
    ("CADMUS_EVIOCGBIT_ABS", "EVIOCGBIT(EV_ABS, 8)"),
    ("CADMUS_EVIOCGNAME_256", "EVIOCGNAME(256)"),
    ("CADMUS_EVIOCGABS_BASE", "EVIOCGABS(0)"),
    ("CADMUS_EV_ABS", "EV_ABS"),
];

const PROVENANCE: &str = "\
Source headers: <linux/fb.h>, <linux/rtc.h>, <linux/input.h> (which includes
<linux/input-event-codes.h>), <linux/i2c.h>, <linux/i2c-dev.h>, <time.h>.
Linux UAPI headers come from {source}.
Evdev event, key, button and axis codes are allowlisted by exact name from
<linux/input-event-codes.h>. I2C SMBus ioctl types and constants are
allowlisted by exact name from <linux/i2c.h> and <linux/i2c-dev.h>. Ioctl
request numbers, including the parameterised EVIOC* instances named CADMUS_*,
are evaluated by clang from these headers.
Licence of the UAPI headers: GPL-2.0 WITH Linux-syscall-note.";

pub(super) fn provenance(ctx: &Context) -> anyhow::Result<String> {
    let source = match ctx.mode {
        Mode::Kobo => format!("the Kobo sysroot at {}", kobo_sysroot()?),
        Mode::Native { .. } | Mode::SkipNative => "host system headers".to_owned(),
    };
    Ok(PROVENANCE.replace("{source}", &source))
}

pub(super) fn unit(_ctx: &Context) -> anyhow::Result<Option<Unit>> {
    let headers = vec![
        "#include <linux/fb.h>".to_string(),
        "#include <linux/rtc.h>".to_string(),
        "#include <linux/input.h>".to_string(),
        "#include <linux/i2c.h>".to_string(),
        "#include <linux/i2c-dev.h>".to_string(),
        "#include <time.h>".to_string(),
    ];

    Ok(Some(Unit {
        name: "linux",
        headers,
        include_dirs: Vec::new(),
        allow_functions: vec!["tzset"],
        allow_types: vec![
            "fb_var_screeninfo",
            "fb_fix_screeninfo",
            "fb_bitfield",
            "rtc_time",
            "rtc_wkalrm",
            "i2c_smbus_ioctl_data",
            "i2c_smbus_data",
        ],
        allow_vars: vec![
            "^FBIOGET_VSCREENINFO$",
            "^FBIOPUT_VSCREENINFO$",
            "^FBIOGET_FSCREENINFO$",
            "^(EV_SYN|EV_KEY|EV_ABS|EV_MSC|SYN_REPORT|SYN_DROPPED|MSC_RAW)$",
            "^(ABS_X|ABS_Y|ABS_PRESSURE)$",
            "^ABS_MT_(TRACKING_ID|POSITION_X|POSITION_Y|PRESSURE|TOUCH_MAJOR)$",
            "^(BTN_TOUCH|BTN_STYLUS|BTN_STYLUS2)$",
            "^KEY_(POWER|HOME|SPACE|UP|DOWN|F1|F23|F24|H|KATAKANA)$",
            "^KEY_(LEFTCTRL|RIGHTCTRL|LEFTSHIFT|RIGHTSHIFT|LEFTALT|RIGHTALT)$",
            "^KEY_(LEFTMETA|RIGHTMETA|CAPSLOCK|NUMLOCK)$",
            "^BUS_(I2C|HOST|BLUETOOTH)$",
            "^RTC_AF$",
            "^I2C_SLAVE_FORCE$",
            "^I2C_SMBUS$",
            "^I2C_SMBUS_READ$",
            "^I2C_SMBUS_BYTE_DATA$",
        ],
        macro_types: vec![
            ("^EV_.*$", IntKind::U16),
            ("^SYN_.*$", IntKind::U16),
            ("^ABS_.*$", IntKind::U16),
            ("^MSC_.*$", IntKind::U16),
            ("^KEY_.*$", IntKind::U16),
            ("^BTN_.*$", IntKind::U16),
            ("^BUS_.*$", IntKind::U16),
            ("^RTC_AF$", IntKind::U32),
            ("^I2C_SLAVE_FORCE$", IntKind::ULong),
            ("^I2C_SMBUS$", IntKind::ULong),
            ("^I2C_SMBUS_READ$", IntKind::U8),
            ("^I2C_SMBUS_BYTE_DATA$", IntKind::U32),
        ],
        linux_only: true,
        computed_constants: COMPUTED.to_vec(),
        ..Default::default()
    }))
}
