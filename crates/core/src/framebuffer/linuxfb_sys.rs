//! Linux framebuffer ioctls.
//!
//! The `fb_fix_screeninfo` and `fb_var_screeninfo` structures and the `FBIO*` request numbers are
//! generated from `<linux/fb.h>` by the `linux` unit of the build-deps bindings and live in
//! [`crate::device::linux::sys`].

use crate::device::linux::sys::{
    FBIOGET_FSCREENINFO, FBIOGET_VSCREENINFO, FBIOPUT_VSCREENINFO, fb_fix_screeninfo,
    fb_var_screeninfo,
};
use anyhow::Error;
use nix::{ioctl_read_bad, ioctl_write_ptr_bad};
use std::fs::File;
use std::os::unix::io::AsRawFd;

ioctl_read_bad!(
    read_variable_screen_info,
    FBIOGET_VSCREENINFO,
    fb_var_screeninfo
);
ioctl_write_ptr_bad!(
    write_variable_screen_info,
    FBIOPUT_VSCREENINFO,
    fb_var_screeninfo
);
ioctl_read_bad!(
    read_fixed_screen_info,
    FBIOGET_FSCREENINFO,
    fb_fix_screeninfo
);

/// Reads the fixed screen information of the framebuffer device behind `file`.
pub fn fix_screen_info(file: &File) -> Result<fb_fix_screeninfo, Error> {
    let mut info = fb_fix_screeninfo::default();
    let result = unsafe { read_fixed_screen_info(file.as_raw_fd(), &mut info) };
    match result {
        Err(e) => Err(Error::from(e).context("can't get fixed screen info")),
        _ => Ok(info),
    }
}

/// Reads the variable screen information of the framebuffer device behind `file`.
pub fn var_screen_info(file: &File) -> Result<fb_var_screeninfo, Error> {
    let mut info = fb_var_screeninfo::default();
    let result = unsafe { read_variable_screen_info(file.as_raw_fd(), &mut info) };
    match result {
        Err(e) => Err(Error::from(e).context("can't get variable screen info")),
        _ => Ok(info),
    }
}
