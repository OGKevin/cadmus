//! Bindgen unit `sunxi`. Wrapper header: `<sunxi-kobo.h>`, included from
//! `thirdparty/fbink/eink` in every mode. Linux only. Licence: GPL-2.0-only.

use super::{Context, Unit};

const PROVENANCE: &str = "\
Source: thirdparty/fbink/eink/sunxi-kobo.h (FBInk, submodule pinned by the superproject).
FBInk submodule pinned commit: bab62e96716ef978dab52048eb4d1c79a8eecfa7.
Derived from Allwinner disp2 display driver headers (Copyright (C) 2016 Allwinner).
Licence: GPL-2.0-only.";

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    Ok(Some(Unit {
        name: "sunxi",
        headers: vec!["#include <sunxi-kobo.h>".to_owned()],
        include_dirs: vec![ctx.root.join("thirdparty/fbink/eink")],
        allow_functions: vec![],
        allow_types: vec![
            "area_info",
            "disp_rect",
            "disp_rect64",
            "disp_rectsz",
            "disp_atw_info",
            "disp_fb_info2",
            "disp_layer_info2",
            "disp_layer_config2",
            "sunxi_disp_eink_update2",
            "sunxi_disp_eink_wait_frame_sync_complete",
            "eink_update_mode",
            "disp_layer_mode",
            "disp_pixel_format",
            "disp_color_space",
            "disp_buffer_flags",
            "disp_scan_flags",
            "disp_eotf",
        ],
        allow_vars: vec![
            "^DISP_EINK_UPDATE2$",
            "^DISP_EINK_WAIT_FRAME_SYNC_COMPLETE$",
        ],
        provenance: PROVENANCE.to_owned(),
        linux_only: true,
        ..Default::default()
    }))
}
