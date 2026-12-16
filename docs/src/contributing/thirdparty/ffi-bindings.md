<!-- i18n:skip-start -->

# FFI bindings

The Rust declarations for FreeType, HarfBuzz, DjVuLibre, MuPDF (plus
`mupdf_wrapper`), the Linux UAPI headers and the Kobo e-ink drivers are not
written by hand. [bindgen](https://github.com/rust-lang/rust-bindgen) generates
them from the C headers at build time. This page explains what is generated,
how to bind something new, and which declarations are the exceptions.

## What is generated

The generator is `build_deps::bindings`, in `crates/build-deps/src/bindings/`.
It has one unit file per header group, and each unit writes
`OUT_DIR/<unit>.rs`.

| Unit                                                    | Wrapper headers                                                                                                                                   |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `freetype`                                              | `ft2build.h`, `freetype/freetype.h`, `freetype/ftmm.h`, `freetype/ftsnames.h`, `freetype/tttables.h`, `freetype/ftglyph.h`, `freetype/ttnameid.h` |
| `harfbuzz`                                              | `hb.h`, `hb-ft.h` (pulls in the FreeType headers)                                                                                                 |
| `djvulibre`                                             | `libdjvu/ddjvuapi.h`, `libdjvu/miniexp.h`                                                                                                         |
| `mupdf`                                                 | `mupdf/fitz.h`, `mupdf/ucdn.h`, `mupdf_wrapper.h`                                                                                                 |
| `linux` (Linux only)                                    | `linux/fb.h`, `linux/rtc.h`, `linux/input.h`, `linux/i2c.h`, `linux/i2c-dev.h`, `time.h`                                                          |
| `mxcfb`, `hwtcon`, `sunxi`, `ion`, `kx122` (Linux only) | `mxcfb-kobo.h`, `mtk-kobo.h`, `sunxi-kobo.h`, `ion-kobo.h`, `kx122-kobo.h` from FBInk's `eink/`                                                   |

Each unit reads a different header tree depending on the build mode:

| Mode                                              | FreeType, HarfBuzz, DjVuLibre                                                                                        | MuPDF                                                             | Linux UAPI        | FBInk                             |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- | ----------------- | --------------------------------- |
| Kobo (cross build)                                | `thirdparty/` submodule trees, the same sources the recipes build                                                    | Patched copy at `target/cadmus-build-deps/<triple>/mupdf/include` | Toolchain sysroot | `thirdparty/fbink/eink` + sysroot |
| Native host                                       | `pkg-config --cflags` for `freetype2`, `harfbuzz` and `ddjvuapi`                                                     | Patched copy for the host triple, same path scheme                | System headers    | `thirdparty/fbink/eink`           |
| Skip (`CADMUS_SKIP_THIRDPARTY_DEPS`, docs builds) | `thirdparty/freetype2/include`; `thirdparty/harfbuzz/src` and `thirdparty/freetype2/include`; `thirdparty/djvulibre` | Pinned `thirdparty/mupdf/include`                                 | System headers    | `thirdparty/fbink/eink`           |

Skip mode does not build the native libraries, but it still emits the link
directives for FreeType, HarfBuzz, DjVuLibre, MuPDF and `mupdf_wrapper`, so a
command that links needs compatible libraries on the linker path. The `linux`, `mxcfb`, `hwtcon`, `sunxi`,
`ion` and `kx122` units are generated only when the target OS is Linux.

## How it works

1. `crates/core/build.rs` prepares the native artifacts, or skips them, and then
   calls `build_deps::bindings::generate`.
2. `generate` runs bindgen once per unit and writes `OUT_DIR/<unit>.rs`. Each
   file starts with a comment that names its source headers and licence, and
   the pinned version or commit where the header tree is a pinned submodule.
3. The `*_sys.rs` modules in `crates/core` pull each file in with
   `include!(concat!(env!("OUT_DIR"), "/<unit>.rs"))`, under their own `#[cfg]`
   gates. bindgen emits only declarations and never `#[link]` attributes.
   Linking depends on the target and build mode, so
   `crates/core/build.rs` emits all `cargo:rustc-link-lib` directives in one
   place.
4. bindgen emits a layout check for every generated type (`layout_tests(true)`),
   as `const _: () = { ... }` items. For each struct it writes a check such as
   `const _: () = assert!(size_of::<rtc_time>() == 36);` using the size and
   layout clang computed for the target. If Rust's layout differs (for example
   a wrong field type, or 32-bit versus 64-bit), compilation fails. This runs
   at compile time on both the host and the Kobo ARM cross build, where tests
   cannot run.

`cargo build` regenerates the files automatically when headers change. The
generator emits `cargo:rerun-if-changed` for every include directory, so an
unchanged tree skips regeneration.

## Binding a new function, type or constant

Everything goes through the unit file in
`crates/build-deps/src/bindings/<unit>.rs`. Nothing is bound unless it is
listed. Running bindgen on whole headers generates thousands of unused items
and slows every build.

| You need                                                          | Add it to                                                                  |
| ----------------------------------------------------------------- | -------------------------------------------------------------------------- |
| A C function                                                      | `allow_functions`, by exact name                                           |
| A C type                                                          | `allow_types`, by exact name. Types it depends on are pulled in            |
| A constant or a plain-number macro                                | `allow_vars`, as a regex such as `^FZ_STEXT_.*` (anchor it)                |
| A constant whose Rust type must differ from bindgen's default     | `macro_types`, as `(anchored regex on the macro name, IntKind)`            |
| An ioctl request number or other function-like macro expansion    | `computed_constants`, as `(name, C expression)`                            |
| A type another unit already generates                             | `blocklist_types`                                                          |
| A type Rust only handles by pointer, which bindgen cannot lay out | `opaque_types`, by exact name                                              |

A name that is not on the list is not generated. Rust code that uses it then
fails to compile with an unresolved-name error. To check, look for the name in
the generated file under `OUT_DIR`.

### Computed constants

bindgen's macro parser evaluates plain numbers but not function-like macros
such as `_IOW('F', 0x2E, struct ...)`. Ioctl request numbers are exactly that.
bindgen can ask clang to evaluate macros it cannot parse
(`clang_macro_fallback`). That works only for plain-number macros such as
`FBIOGET_VSCREENINFO`, and it evaluated none of the `_IO*` ones, so it is not
used.

Instead, the generator writes this into the unit's wrapper header for each
entry:

```c
static const unsigned long cadmus_computed_<name> = (unsigned long)(<expr>);
```

Clang evaluates the initializer for the active target. bindgen emits the result
as `pub const <name>: c_ulong`, and a parse callback removes the
`cadmus_computed_` prefix. The prefix is needed because a macro of the same
name would expand inside its own declaration. Nothing is linked, and there is
no extra C object.

For parameterised macros such as `EVIOCGBIT(ev, len)`, add one named instance
per request Cadmus issues, for example `CADMUS_EVIOCGBIT_ABS` for
`EVIOCGBIT(EV_ABS, 8)`. The number still comes from the header. Call sites use
the `nix` `*_bad!` ioctl macros, which take the full request number.

### Blocklisted and opaque types

- A type that another unit already generates goes in `blocklist_types`. The
  including module brings that type into scope from the other unit, so one C
  type maps to one Rust type.
- A type Rust only holds behind a pointer, whose internals bindgen cannot lay
  out correctly, goes in `opaque_types`. bindgen then emits a blob of the right
  size and alignment. The example is MuPDF's `fz_context`. It contains a
  `jmp_buf` whose alignment bindgen loses on 32-bit ARM.

## Naming and enums

Names are the C names. There is no alias layer, so `hb_script_t`,
`FT_LOAD_RENDER` and `fz_new_context_imp` read the same in Rust as in the
upstream documentation.

C enums are generated as a type alias plus plain constants, for example
`pub type hb_script_t = c_uint; pub const HB_SCRIPT_ARABIC: hb_script_t = ...`.
They are not Rust enums. A Rust enum is undefined behaviour as soon as C
returns a value that is not listed, such as a script added in a newer HarfBuzz.
`#[non_exhaustive]` does not prevent that. A typed layer, if one is wanted,
belongs above the bindings.

## Kobo build specifics

- bindgen takes its clang `--target` from the Cargo `TARGET`, which is
  `arm-unknown-linux-gnueabihf` for the device.
- The generator adds `--sysroot=$(arm-linux-gnueabihf-gcc -print-sysroot)` and
  the GCC internal include directory (`-print-file-name=include`). That way
  `stddef.h`, `stdint.h` and the libc headers come from the Linaro toolchain.
  The compiler name is the `KOBO_CC` constant, which the Kobo recipes share.
- bindgen's own include-path detection is disabled for this target. It runs the
  host `clang -v`, whose wrapper reports the host libc headers, and those would
  give the wrong `long` and `size_t` widths.

## FBInk

The Kobo kernel drops in `kobolabs/Kobo-Reader` do not contain every constant
Cadmus uses. Many waveform modes and flags exist only in driver `.c` files, or
nowhere. Sunxi has no userspace header at all. FBInk's
`eink/{mxcfb,mtk,sunxi,ion,kx122}-kobo.h` gathers all of them from those drops.

## Exceptions register

These declarations are not generated. Add a row here whenever you hand-write
one, with its reason and where the value comes from.

| Item                                                                          | Reason                                                                                                                                                                                        | Upstream source                                                                                                                   |
| ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `NTX_IO_WIFI_CTRL = 208` in `crates/core/src/device/kobo/wifi/mod.rs`         | No header defines it.                                                                                                                                                                         | `kobolabs/Kobo-Reader`, `hw/imx6sll-clara/kernel.tar.bz2`, `arch/arm/mach-imx/imx_ntx_io.c:89`: `#define CM_WIFI_CTRL 208`        |
| `NTX_IO_FRONT_LIGHT_SET = 241` in `crates/core/src/frontlight/standard.rs`    | No header defines it.                                                                                                                                                                         | `kobolabs/Kobo-Reader`, `hw/imx6sll-clara/kernel.tar.bz2`, `arch/arm/mach-imx/imx_ntx_io.c:100`: `#define CM_FRONT_LIGHT_SET 241` |
| `MSC_RAW_GSENSOR_*` in `crates/core/src/device/linux/input/codes.rs`          | Raw orientation values the Kobo `kx122-accel` driver reports through `EV_MSC`/`MSC_RAW`; no header defines them, and FBInk's `kx122-kobo.h` covers only the chip registers.                   | Observed on device with `evtest`; see the rustdoc in `device/linux/input/codes.rs`                                                |
| `MINIEXP_NIL`, `MINIEXP_DUMMY` in `crates/core/src/document/djvulibre_sys.rs` | bindgen cannot emit these pointer-cast macros: `((miniexp_t)(size_t)0)` and `((miniexp_t)(size_t)2)`.                                                                                         | `libdjvu/miniexp.h` in `thirdparty/djvulibre`                                                                                     |
| `RTC_AF` stand-in in `crates/core/src/device/rtc/mod.rs`                      | Used at runtime by the emulator and test RTCs; the macOS emulator has no Linux headers. On Linux the generated value is re-exported and a compile-time assert checks the stand-in against it. | `linux/rtc.h`                                                                                                                     |

`tzset` is not an exception. `libc` declares it only for Windows, so it comes
from the `linux` unit.

<!-- i18n:skip-end -->
