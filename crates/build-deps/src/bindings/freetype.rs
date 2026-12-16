//! FreeType unit. Wrapper headers: `ft2build.h`, `freetype/freetype.h`,
//! `freetype/ftmm.h`, `freetype/ftsnames.h`, `freetype/tttables.h`, plus
//! `freetype/ftglyph.h` for `FT_Glyph_BBox_Mode` and `freetype/ttnameid.h` for
//! the TrueType platform and language identifiers.
//! Include path: `thirdparty/freetype2/include` (Kobo and skip), or
//! `pkg-config freetype2` (native).

use bindgen::callbacks::IntKind;

use super::{
    Context, Mode, Unit, includes_for, pkg_config_provenance_line, submodule_provenance_line,
};

const SOURCE_HEADERS: &str = "Source headers: ft2build.h, freetype/freetype.h, \
                               freetype/ftmm.h, freetype/ftsnames.h, freetype/tttables.h, \
                               freetype/ftglyph.h, freetype/ttnameid.h (FreeType).";
const LICENCE: &str = "Licence: FreeType License (FTL) or GPL-2.0-or-later (dual-licensed). \
                       Only interface facts are generated: function signatures, layouts and \
                       constants.";

pub(super) fn unit(ctx: &Context) -> anyhow::Result<Option<Unit>> {
    let includes = includes_for(ctx, "freetype2/include", "freetype2")?;

    Ok(Some(Unit {
        name: "freetype",
        headers: vec![
            "#include <ft2build.h>".to_owned(),
            "#include <freetype/freetype.h>".to_owned(),
            "#include <freetype/ftmm.h>".to_owned(),
            "#include <freetype/ftsnames.h>".to_owned(),
            "#include <freetype/tttables.h>".to_owned(),
            "#include <freetype/ftglyph.h>".to_owned(),
            "#include <freetype/ttnameid.h>".to_owned(),
        ],
        include_dirs: includes.dirs,
        allow_functions: vec![
            "FT_Init_FreeType",
            "FT_Done_FreeType",
            "FT_New_Face",
            "FT_New_Memory_Face",
            "FT_Done_Face",
            "FT_Set_Char_Size",
            "FT_Set_Pixel_Sizes",
            "FT_Load_Glyph",
            "FT_Load_Char",
            "FT_Get_Char_Index",
            "FT_Get_MM_Var",
            "FT_Done_MM_Var",
            "FT_Set_Var_Design_Coordinates",
            "FT_Get_Sfnt_Name_Count",
            "FT_Get_Sfnt_Name",
            "FT_Get_Sfnt_Table",
        ],
        allow_types: vec![
            "FT_Library",
            "FT_Face",
            "FT_FaceRec",
            "FT_GlyphSlotRec",
            "FT_SizeRec",
            "FT_Size_Metrics",
            "FT_Bitmap_Size",
            "FT_Glyph_Metrics",
            "FT_Bitmap",
            "FT_Outline",
            "FT_Vector",
            "FT_BBox",
            "FT_Generic",
            "FT_Generic_Finalizer",
            "FT_ListRec",
            "FT_MM_Var",
            "FT_Var_Axis",
            "FT_Var_Named_Style",
            "FT_SfntName",
            "TT_OS2",
            "FT_Error",
            "FT_Byte",
            "FT_F26Dot6",
            "FT_Fixed",
            "FT_Pos",
            "FT_Glyph_Format",
            "FT_Glyph_BBox_Mode",
            "FT_Sfnt_Tag",
        ],
        allow_vars: vec![
            "^FT_LOAD_.*",
            "^FT_STYLE_FLAG_.*",
            "^FT_SFNT_.*",
            "^FT_GLYPH_BBOX_.*",
            "^FT_Err_Ok$",
            "^TT_PLATFORM_MICROSOFT$",
            "^TT_MS_ID_UNICODE_CS$",
            "^TT_MS_LANGID_ENGLISH_UNITED_STATES$",
        ],
        macro_types: vec![
            ("^FT_LOAD_.*$", IntKind::Int),
            ("^FT_STYLE_FLAG_.*$", IntKind::Long),
        ],
        extra_clang_args: includes.clang_args,
        linux_only: false,
        ..Default::default()
    }))
}

pub(super) fn provenance(ctx: &Context) -> anyhow::Result<String> {
    let headers = match ctx.mode {
        Mode::Native { .. } => format!(
            "Headers: system FreeType, found through `pkg-config freetype2`.\n{}",
            pkg_config_provenance_line("freetype2")?
        ),
        Mode::Kobo | Mode::SkipNative => format!(
            "Headers: thirdparty/freetype2 submodule.\n{}",
            submodule_provenance_line(ctx, "freetype2")
        ),
    };
    Ok(format!("{SOURCE_HEADERS}\n{headers}\n{LICENCE}"))
}
