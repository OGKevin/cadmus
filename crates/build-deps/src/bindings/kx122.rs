//! Bindgen unit `kx122`. Wrapper header: `<kx122-kobo.h>`, included from
//! `thirdparty/fbink/eink` in every mode. Linux only. Licence: MIT (Kionix/Rohm).
//!
//! [`Unit::macro_types`] emits the `KX122_*` register macros as `u8`, matching
//! the register values Rust reads and writes.

use bindgen::callbacks::IntKind;

use super::{Context, Unit, submodule_provenance_line};

const PROVENANCE: &str = "\
Source: thirdparty/fbink/eink/kx122-kobo.h (FBInk).
{revision}
Derived from Kionix KX122 register map (Copyright (c) 2016 Kionix Inc., Rohm Semiconductor).
Licence: MIT (Kionix/Rohm).";

pub(super) fn provenance(ctx: &Context) -> anyhow::Result<String> {
    Ok(PROVENANCE.replace("{revision}", &submodule_provenance_line(ctx, "fbink")))
}

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    Ok(Some(Unit {
        name: "kx122",
        headers: vec!["#include <kx122-kobo.h>".to_owned()],
        include_dirs: vec![ctx.root.join("thirdparty/fbink/eink")],
        allow_functions: vec![],
        allow_types: vec![],
        allow_vars: vec!["^KX122_(INS2|STATUS_REG|INT_REL|STATUS_REG_INT|INS2_TPS)$"],
        macro_types: vec![("^KX122_.*$", IntKind::U8)],
        linux_only: true,
        ..Default::default()
    }))
}
