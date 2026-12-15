//! Bindgen unit `ion`. Wrapper header: `<ion-kobo.h>`, included from
//! `thirdparty/fbink/eink` in every mode. Linux only. Licence: GPL-2.0-only.

use super::{Context, Unit};

const PROVENANCE: &str = "\
Source: thirdparty/fbink/eink/ion-kobo.h (FBInk, submodule pinned by the superproject).
FBInk submodule pinned commit: bab62e96716ef978dab52048eb4d1c79a8eecfa7.
Derived from drivers/staging/android/uapi/ion.h (Copyright (C) 2011 Google, Inc.).
Licence: GPL-2.0-only.";

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    Ok(Some(Unit {
        name: "ion",
        headers: vec!["#include <ion-kobo.h>".to_owned()],
        include_dirs: vec![ctx.root.join("thirdparty/fbink/eink")],
        allow_functions: vec![],
        allow_types: vec![
            "ion_allocation_data",
            "ion_handle_data",
            "ion_fd_data",
            "ion_user_handle_t",
            "ion_heap_mask",
        ],
        computed_constants: vec![
            ("ION_IOC_ALLOC", "ION_IOC_ALLOC"),
            ("ION_IOC_FREE", "ION_IOC_FREE"),
            ("ION_IOC_MAP", "ION_IOC_MAP"),
        ],
        provenance: PROVENANCE.to_owned(),
        linux_only: true,
        ..Default::default()
    }))
}
