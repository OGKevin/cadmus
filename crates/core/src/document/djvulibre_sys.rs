//! DjVuLibre declarations, generated from `libdjvu/ddjvuapi.h` and
//! `libdjvu/miniexp.h` by the `djvulibre` unit of the build-deps bindings.
#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

include!(concat!(env!("OUT_DIR"), "/djvulibre.rs"));

/// The empty list, `miniexp_nil`.
///
/// `libdjvu/miniexp.h` defines it as the macro `((miniexp_t)(size_t)0)`,
/// which bindgen cannot emit.
pub const MINIEXP_NIL: miniexp_t = 0usize as miniexp_t;

/// The "not yet available" marker, `miniexp_dummy`.
///
/// `libdjvu/miniexp.h` defines it as the macro `((miniexp_t)(size_t)2)`,
/// which bindgen cannot emit.
pub const MINIEXP_DUMMY: miniexp_t = 2usize as miniexp_t;

/// Size in bytes of the DjVuLibre page cache.
pub const CACHE_SIZE: libc::c_ulong = 32 * 1024 * 1024;
