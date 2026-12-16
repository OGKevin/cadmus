//! MuPDF FFI declarations, generated at build time by the `build-deps`
//! bindings from `mupdf/fitz.h`, `mupdf/ucdn.h` and `mupdf_wrapper.h`.
#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

include!(concat!(env!("OUT_DIR"), "/mupdf.rs"));

/// Checks whether the loaded MuPDF library exports `fz_load_webp`.
///
/// # Safety
///
/// `RTLD_DEFAULT` is valid because the process loader resolves
/// global symbols — MuPDF's linked library (or a dependency) exports
/// `fz_load_webp`. The byte string `b"fz_load_webp\0".as_ptr()` is
/// null-terminated and lives in static memory for the call's duration.
/// The cast to `*const _` is sound: `dlsym` expects a C string pointer,
/// and we only check `is_null()` without dereferencing the symbol.
fn has_webp_support() -> bool {
    unsafe { !libc::dlsym(libc::RTLD_DEFAULT, b"fz_load_webp\0".as_ptr() as *const _).is_null() }
}

pub fn log_mupdf_features() {
    tracing::info!(webp = has_webp_support(), "MuPDF features");
}

/// Resource store budget in bytes passed to `fz_new_context_imp`.
/// Cadmus policy; has no MuPDF header counterpart.
pub const CACHE_SIZE: usize = 32 * 1024 * 1024;
