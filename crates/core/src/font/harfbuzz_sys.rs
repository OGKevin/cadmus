//! HarfBuzz declarations generated from `hb.h` and `hb-ft.h` by the build-deps
//! bindings unit `harfbuzz` (`crates/build-deps/src/bindings/harfbuzz.rs`).
//! FreeType types referenced by `hb-ft.h` are taken from `freetype_sys`.

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

use super::freetype_sys::FT_Face;

include!(concat!(env!("OUT_DIR"), "/harfbuzz.rs"));
include!(concat!(env!("OUT_DIR"), "/script_map.rs"));
