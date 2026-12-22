//! Bindgen unit `hwtcon`. Wrapper headers: `<stdint.h>`, `<linux/ioctl.h>` and
//! `<mtk-kobo.h>`, included from `thirdparty/fbink/eink` in every mode. Licence:
//! GPL-2.0-only.

use super::{Context, Unit, submodule_provenance_line};

const PROVENANCE: &str = "\
Source: thirdparty/fbink/eink/mtk-kobo.h (FBInk).
{revision}
Derived from <linux/hwtcon_ioctl_cmd.h> (MediaTek, Kobo Elipsa 2E kernel).
Licence: GPL-2.0-only.";

pub(super) fn provenance(ctx: &Context) -> anyhow::Result<String> {
    Ok(PROVENANCE.replace("{revision}", &submodule_provenance_line(ctx, "fbink")))
}

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    Ok(Some(Unit {
        name: "hwtcon",
        headers: vec![
            "#include <stdint.h>".to_owned(),
            "#include <linux/ioctl.h>".to_owned(),
            "#include <mtk-kobo.h>".to_owned(),
        ],
        include_dirs: vec![ctx.root.join("thirdparty/fbink/eink")],
        allow_functions: vec![],
        allow_types: vec![
            "hwtcon_rect",
            "hwtcon_update_data",
            "hwtcon_update_marker_data",
            "HWTCON_WAVEFORM_MODE_ENUM",
            "hwtcon_dithering_mode",
        ],
        allow_vars: vec![
            "^HWTCON_WAVEFORM_MODE_.*$",
            "^HWTCON_FLAG_.*$",
            "^TEMP_USE_SENSOR$",
        ],
        computed_constants: vec![
            ("HWTCON_SEND_UPDATE", "HWTCON_SEND_UPDATE"),
            (
                "HWTCON_WAIT_FOR_UPDATE_COMPLETE",
                "HWTCON_WAIT_FOR_UPDATE_COMPLETE",
            ),
            (
                "HWTCON_WAIT_FOR_UPDATE_SUBMISSION",
                "HWTCON_WAIT_FOR_UPDATE_SUBMISSION",
            ),
        ],
        linux_only: true,
        ..Default::default()
    }))
}
