//! Bindgen unit `mxcfb`. Wrapper headers: `<stdint.h>`, `<linux/ioctl.h>` and
//! `<mxcfb-kobo.h>`, included from `thirdparty/fbink/eink` in every mode. Linux
//! only. Licence: GPL-2.0-or-later.

use bindgen::callbacks::IntKind;

use super::{Context, Unit, submodule_provenance_line};

const PROVENANCE: &str = "\
Source: thirdparty/fbink/eink/mxcfb-kobo.h (FBInk).
{revision}
Derived from the Kobo-Reader kernel uapi headers (mxcfb / epdc).
Licence: GPL-2.0-or-later.";

pub(super) fn provenance(ctx: &Context) -> anyhow::Result<String> {
    Ok(PROVENANCE.replace("{revision}", &submodule_provenance_line(ctx, "fbink")))
}

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    Ok(Some(Unit {
        name: "mxcfb",
        headers: vec![
            "#include <stdint.h>".to_owned(),
            "#include <linux/ioctl.h>".to_owned(),
            "#include <mxcfb-kobo.h>".to_owned(),
        ],
        include_dirs: vec![ctx.root.join("thirdparty/fbink/eink")],
        allow_functions: vec![],
        allow_types: vec![
            "mxcfb_rect",
            "mxcfb_alt_buffer_data_ntx",
            "mxcfb_alt_buffer_data",
            "mxcfb_update_data_v1_ntx",
            "mxcfb_update_data",
            "mxcfb_update_marker_data",
            "mxcfb_dithering_mode",
        ],
        allow_vars: vec![
            "^NTX_WFM_MODE_.*$",
            "^WAVEFORM_MODE_AUTO$",
            "^UPDATE_MODE_.*$",
            "^TEMP_USE_AMBIENT$",
            "^EPDC_FLAG_.*$",
        ],
        computed_constants: vec![
            ("MXCFB_SEND_UPDATE_V1_NTX", "MXCFB_SEND_UPDATE_V1_NTX"),
            ("MXCFB_SEND_UPDATE", "MXCFB_SEND_UPDATE"),
            (
                "MXCFB_WAIT_FOR_UPDATE_COMPLETE_V1",
                "MXCFB_WAIT_FOR_UPDATE_COMPLETE_V1",
            ),
            (
                "MXCFB_WAIT_FOR_UPDATE_COMPLETE",
                "MXCFB_WAIT_FOR_UPDATE_COMPLETE",
            ),
        ],
        macro_types: vec![("^TEMP_USE_AMBIENT$", IntKind::Int)],
        linux_only: true,
        ..Default::default()
    }))
}
