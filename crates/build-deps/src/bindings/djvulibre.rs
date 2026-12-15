//! DjVuLibre unit. Wrapper headers: `libdjvu/ddjvuapi.h`, `libdjvu/miniexp.h`.
//! Include path: `thirdparty/djvulibre` (Kobo and skip), or
//! `pkg-config ddjvuapi` (native).

use super::{
    Context, Mode, Unit, includes_for, pkg_config_provenance_line, submodule_provenance_line,
};

const SOURCE_HEADERS: &str = "Source headers: libdjvu/ddjvuapi.h, libdjvu/miniexp.h (DjVuLibre).";
const LICENCE: &str = "Licence: GPL-2.0-or-later (DjVuLibre). Only interface facts are \
                       generated: function signatures, layouts and constants.";

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    let includes = includes_for(ctx, "djvulibre", "ddjvuapi")?;

    Ok(Some(Unit {
        name: "djvulibre",
        headers: vec![
            "#include <libdjvu/ddjvuapi.h>".to_owned(),
            "#include <libdjvu/miniexp.h>".to_owned(),
        ],
        include_dirs: includes.dirs,
        allow_functions: vec![
            "ddjvu_context_create",
            "ddjvu_context_release",
            "ddjvu_cache_set_size",
            "ddjvu_cache_clear",
            "ddjvu_message_wait",
            "ddjvu_message_pop",
            "ddjvu_document_job",
            "ddjvu_page_job",
            "ddjvu_job_status",
            "ddjvu_job_release",
            "ddjvu_document_create_by_filename_utf8",
            "ddjvu_document_get_pagenum",
            "ddjvu_page_create_by_pageno",
            "ddjvu_page_create_by_pageid",
            "ddjvu_page_get_width",
            "ddjvu_page_get_height",
            "ddjvu_page_get_resolution",
            "ddjvu_page_get_rotation",
            "ddjvu_page_render",
            "ddjvu_format_create",
            "ddjvu_format_release",
            "ddjvu_format_set_row_order",
            "ddjvu_format_set_y_direction",
            "ddjvu_document_get_pagetext",
            "ddjvu_document_get_outline",
            "ddjvu_document_get_anno",
            "ddjvu_document_get_pageanno",
            "ddjvu_anno_get_hyperlinks",
            "ddjvu_anno_get_metadata_keys",
            "ddjvu_anno_get_metadata",
            "ddjvu_miniexp_release",
            "miniexp_symbol",
            "miniexp_length",
            "miniexp_nth",
            "miniexp_stringp",
            "miniexp_to_str",
            "miniexp_to_name",
        ],
        allow_types: vec![
            "ddjvu_context_t",
            "ddjvu_document_t",
            "ddjvu_job_t",
            "ddjvu_page_t",
            "ddjvu_format_t",
            "ddjvu_rect_t",
            "ddjvu_message_any_t",
            "ddjvu_message_t",
            "ddjvu_status_t",
            "ddjvu_message_tag_t",
            "ddjvu_format_style_t",
            "ddjvu_render_mode_t",
            "ddjvu_page_rotation_t",
            "miniexp_t",
        ],
        allow_vars: vec!["^DDJVU_.*"],
        extra_clang_args: includes.clang_args,
        linux_only: false,
        ..Default::default()
    }))
}

pub(super) fn provenance(ctx: &Context) -> anyhow::Result<String> {
    let headers = match ctx.mode {
        Mode::Native { .. } => format!(
            "Headers: system libdjvu, found through `pkg-config ddjvuapi`.\n{}",
            pkg_config_provenance_line("ddjvuapi")?
        ),
        Mode::Kobo | Mode::SkipNative => format!(
            "Headers: thirdparty/djvulibre submodule.\n{}",
            submodule_provenance_line(ctx, "djvulibre")
        ),
    };
    Ok(format!("{SOURCE_HEADERS}\n{headers}\n{LICENCE}"))
}
