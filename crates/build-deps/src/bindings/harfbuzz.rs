//! HarfBuzz unit. Wrapper headers: `hb.h`, `hb-ft.h`. `hb-ft.h` includes the
//! FreeType headers, so FreeType types such as `FT_Face` are generated here too.
//! Include path: `thirdparty/harfbuzz/src` (Kobo and skip), or
//! `pkg-config harfbuzz` (native). The FreeType include path is added for
//! `hb-ft.h`.

use super::{Context, Mode, Unit, includes_for};

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    let harfbuzz = includes_for(ctx, "harfbuzz/src", "harfbuzz")?;
    let freetype = includes_for(ctx, "freetype2/include", "freetype2")?;

    let source = match ctx.mode {
        Mode::Native { .. } => {
            "Headers: system HarfBuzz and FreeType, found through `pkg-config harfbuzz` \
             and `pkg-config freetype2` (unpinned)."
                .to_owned()
        }
        Mode::Kobo | Mode::SkipNative => {
            "Headers: thirdparty/harfbuzz submodule, pinned to 15.1.0 (.gitmodules), \
             and thirdparty/freetype2 submodule, pinned to VER-2-14-1 (.gitmodules)."
                .to_owned()
        }
    };

    let provenance = format!(
        "Source headers: hb.h, hb-ft.h (HarfBuzz 15.1.0).\n\
         {source}\n\
         Licence: HarfBuzz is licensed under the Old MIT licence (COPYING). Only \
         interface facts are generated: function signatures, layouts and \
         constants."
    );

    let mut include_dirs = harfbuzz.dirs;
    include_dirs.extend(freetype.dirs);
    let mut extra_clang_args = harfbuzz.clang_args;
    extra_clang_args.extend(freetype.clang_args);

    Ok(Some(Unit {
        name: "harfbuzz",
        headers: vec![
            "#include <hb.h>".to_owned(),
            "#include <hb-ft.h>".to_owned(),
        ],
        include_dirs,
        allow_functions: vec![
            "hb_ft_font_create_referenced",
            "hb_ft_font_changed",
            "hb_font_destroy",
            "hb_font_set_ptem",
            "hb_buffer_create",
            "hb_buffer_destroy",
            "hb_buffer_clear_contents",
            "hb_buffer_add_utf8",
            "hb_buffer_set_direction",
            "hb_buffer_guess_segment_properties",
            "hb_shape",
            "hb_feature_from_string",
            "hb_buffer_get_length",
            "hb_buffer_get_glyph_infos",
            "hb_buffer_get_glyph_positions",
            "hb_buffer_get_direction",
            "hb_buffer_get_language",
            "hb_buffer_get_script",
        ],
        allow_types: vec![
            "hb_font_t",
            "hb_buffer_t",
            "hb_language_t",
            "hb_glyph_info_t",
            "hb_glyph_position_t",
            "hb_feature_t",
            "hb_direction_t",
            "hb_script_t",
            "hb_bool_t",
            "hb_tag_t",
        ],
        allow_vars: vec!["^HB_DIRECTION_.*", "^HB_SCRIPT_.*"],
        provenance,
        extra_clang_args,
        linux_only: false,
        blocklist_types: vec!["^FT_.*", "^TT_.*"],
        ..Default::default()
    }))
}
