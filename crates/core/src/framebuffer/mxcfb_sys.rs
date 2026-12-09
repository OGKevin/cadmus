//! Kobo EPDC (`mxcfb`) and MediaTek (`hwtcon`) update declarations.
//!
//! Generated from FBInk's `mxcfb-kobo.h` and `mtk-kobo.h` by the `mxcfb` and `hwtcon` units of the
//! build-deps bindings. The two units define disjoint names, so both are included here.
#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

use nix::{ioctl_readwrite_bad, ioctl_write_ptr_bad};

include!(concat!(env!("OUT_DIR"), "/mxcfb.rs"));
include!(concat!(env!("OUT_DIR"), "/hwtcon.rs"));

ioctl_write_ptr_bad!(
    send_update_v1,
    MXCFB_SEND_UPDATE_V1_NTX,
    mxcfb_update_data_v1_ntx
);
ioctl_write_ptr_bad!(send_update_v2, MXCFB_SEND_UPDATE, mxcfb_update_data);
ioctl_write_ptr_bad!(send_update_v3, HWTCON_SEND_UPDATE, hwtcon_update_data);
ioctl_write_ptr_bad!(wait_for_update_v1, MXCFB_WAIT_FOR_UPDATE_COMPLETE_V1, u32);
ioctl_readwrite_bad!(
    wait_for_update_v2,
    MXCFB_WAIT_FOR_UPDATE_COMPLETE,
    mxcfb_update_marker_data
);
#[cfg(feature = "bench")]
ioctl_write_ptr_bad!(
    wait_for_update_submission,
    HWTCON_WAIT_FOR_UPDATE_SUBMISSION,
    u32
);
