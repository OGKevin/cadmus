//! Allwinner sunxi e-ink display declarations.
//!
//! Generated from FBInk's `sunxi-kobo.h` by the `sunxi` unit of the build-deps bindings.
#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

use nix::{ioctl_readwrite_bad, ioctl_write_ptr_bad};

include!(concat!(env!("OUT_DIR"), "/sunxi.rs"));

ioctl_readwrite_bad!(send_update, DISP_EINK_UPDATE2, sunxi_disp_eink_update2);
ioctl_write_ptr_bad!(
    wait_for_update,
    DISP_EINK_WAIT_FRAME_SYNC_COMPLETE,
    sunxi_disp_eink_wait_frame_sync_complete
);
