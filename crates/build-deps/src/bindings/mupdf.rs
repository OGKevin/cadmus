//! MuPDF unit. Wrapper headers: `mupdf/fitz.h`, `mupdf/ucdn.h`, `mupdf_wrapper.h`.
//! Include path: the patched MuPDF copy (Kobo and native), or the checked-out
//! submodule in skip mode, plus the `mupdf_wrapper` directory.
//! Licence: MuPDF is AGPL v3 (thirdparty/mupdf/COPYING); Cadmus is AGPL-3.0-or-later (LICENSE).

use anyhow::Result;

use super::{Context, Mode, Unit, mupdf_include_dir, submodule_provenance_line};

const SOURCE_HEADERS: &str = "Source headers: mupdf/fitz.h, mupdf/ucdn.h \
    (FZ_VERSION in mupdf/fitz/version.h) and mupdf_wrapper/mupdf_wrapper.h (Cadmus).";
const LICENCE: &str = "Licence: MuPDF is AGPL v3 (thirdparty/mupdf/COPYING); \
    Cadmus is AGPL-3.0-or-later (LICENSE).";

const FUNCTIONS: &[&str] = &[
    "fz_new_context_imp",
    "fz_drop_context",
    "fz_register_document_handlers",
    "fz_set_user_css",
    "fz_set_use_document_css",
    "fz_drop_document",
    "fz_open_memory",
    "fz_drop_stream",
    "fz_lookup_metadata",
    "fz_needs_password",
    "fz_is_document_reflowable",
    "fz_layout_document",
    "fz_drop_outline",
    "fz_device_rgb",
    "fz_device_gray",
    "fz_scale",
    "fz_set_pixmap_resolution",
    "fz_drop_pixmap",
    "fz_drop_page",
    "fz_bound_page",
    "fz_run_page",
    "fz_drop_link",
    "fz_resolve_link_dest",
    "fz_drop_stext_page",
    "fz_new_bbox_device",
    "fz_close_device",
    "fz_drop_device",
    "fz_union_rect",
    "fz_rect_from_quad",
    "fz_runetochar",
    "fz_lookup_noto_font",
    "fz_lookup_noto_math_font",
    "fz_lookup_noto_music_font",
    "fz_lookup_noto_symbol1_font",
    "fz_lookup_noto_symbol2_font",
    "fz_lookup_noto_emoji_font",
    "fz_lookup_cjk_font",
    "mp_open_document",
    "mp_open_document_with_error",
    "mp_open_document_with_stream",
    "mp_count_pages",
    "mp_page_number_from_location",
    "mp_load_outline",
    "mp_new_pixmap_from_page",
    "mp_load_page",
    "mp_load_links",
    "mp_new_stext_page_from_page",
];

const TYPES: &[&str] = &[
    "fz_context",
    "fz_document",
    "fz_stream",
    "fz_pool",
    "fz_pool_array",
    "fz_page",
    "fz_device",
    "fz_font",
    "fz_colorspace",
    "fz_alloc_context",
    "fz_locks_context",
    "fz_cookie",
    "fz_separations",
    "fz_image",
    "fz_storable",
    "fz_store_drop_fn",
    "fz_store_droppable_fn",
    "fz_link_set_rect_fn",
    "fz_link_set_uri_fn",
    "fz_link_drop_link_fn",
    "fz_rect",
    "fz_point",
    "fz_quad",
    "fz_matrix",
    "fz_location",
    "fz_link_dest",
    "fz_pixmap",
    "fz_link",
    "fz_outline",
    "fz_stext_options",
    "fz_stext_page",
    "fz_stext_block",
    "fz_stext_line",
    "fz_stext_char",
    "fz_stext_struct",
    "fz_stext_grid_positions",
    "fz_stext_grid_info",
    "fz_text_language",
];

const VARS: &[&str] = &[
    "^fz_identity$",
    "^fz_empty_rect$",
    "^FZ_STEXT_.*",
    "^FZ_MAX_COLORS$",
    "^FZ_VERSION$",
    "^FZ_META_INFO_AUTHOR$",
    "^FZ_META_INFO_TITLE$",
    "^UCDN_SCRIPT_.*",
];

pub(super) fn unit(ctx: &Context) -> Result<Option<Unit>> {
    Ok(Some(Unit {
        name: "mupdf",
        headers: vec![
            "#include <mupdf/fitz.h>".to_owned(),
            "#include <mupdf/ucdn.h>".to_owned(),
            "#include <mupdf_wrapper.h>".to_owned(),
        ],
        include_dirs: vec![
            mupdf_include_dir(&ctx.mode, &ctx.root),
            ctx.root.join("mupdf_wrapper"),
        ],
        allow_functions: FUNCTIONS.to_vec(),
        allow_types: TYPES.to_vec(),
        allow_vars: VARS.to_vec(),
        extra_clang_args: Vec::new(),
        linux_only: false,
        opaque_types: vec!["fz_context"],
        ..Default::default()
    }))
}

pub(super) fn provenance(ctx: &Context) -> Result<String> {
    let revision = submodule_provenance_line(ctx, "mupdf");
    let headers = match ctx.mode {
        Mode::Kobo | Mode::Native { .. } => format!(
            "{revision} Cadmus patches applied.\n\
             MuPDF headers come from target/cadmus-build-deps/<TARGET>/mupdf/include, \
             a patched copy of the submodule."
        ),
        Mode::SkipNative => {
            format!("{revision}\nMuPDF headers come from thirdparty/mupdf/include.")
        }
    };
    Ok(format!("{SOURCE_HEADERS}\n{headers}\n{LICENCE}"))
}
