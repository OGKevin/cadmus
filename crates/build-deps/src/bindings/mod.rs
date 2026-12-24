//! Build-time generation of the Rust FFI declarations for the C libraries
//! Cadmus links against.
//!
//! [`generate`] is the single entry point. It walks a fixed registry of unit
//! modules, one per header group. Each unit describes its wrapper headers,
//! include directories and allowlist. The result is written to
//! `OUT_DIR/<unit>.rs`, which the `*_sys.rs` modules in `crates/core` include.
//!
//! Include directories depend on the build [`Mode`]:
//!
//! * [`Mode::Kobo`] reads the thirdparty submodule sources and the patched
//!   MuPDF copy, with the cross toolchain sysroot.
//! * [`Mode::Native`] reads the patched MuPDF copy and the system libraries
//!   through `pkg-config`.
//! * [`Mode::SkipNative`] reads the checked-out submodule sources and skips
//!   native artifact preparation. The FreeType, HarfBuzz, DjVuLibre, MuPDF
//!   and `mupdf_wrapper` link directives are still emitted, so commands that
//!   link need those libraries available.

mod djvulibre;
mod freetype;
mod harfbuzz;
mod hwtcon;
mod ion;
mod kx122;
mod linux;
mod mupdf;
mod mxcfb;
mod sunxi;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context as _, Result};
use regex::Regex;

use crate::build::kobo::recipes::KOBO_CC;
use crate::build::{kobo, native};
use crate::cmd;

/// Which include tree the generated bindings read.
pub enum Mode {
    /// Cross-build for `arm-unknown-linux-gnueabihf`.
    Kobo,
    /// Host build. `mupdf_include` is the patched MuPDF include directory
    /// produced by the native artifact preparation.
    Native { mupdf_include: PathBuf },
    /// Native artifact preparation is skipped; the thirdparty link
    /// directives are still emitted.
    SkipNative,
}

/// Inputs shared by every unit.
pub struct Context {
    /// Workspace root.
    pub root: PathBuf,
    /// Cargo target triple (`TARGET`).
    pub target: String,
    /// Cargo target OS (`CARGO_CFG_TARGET_OS`).
    pub target_os: String,
    /// Directory the generated files are written to (`OUT_DIR`).
    pub out_dir: PathBuf,
    /// Build mode selecting the include trees.
    pub mode: Mode,
}

/// Configuration for one generated file.
#[derive(Default)]
pub(crate) struct Unit {
    /// Output file stem, so the file is `OUT_DIR/<name>.rs`.
    pub name: &'static str,
    /// `#include` lines for the wrapper header.
    pub headers: Vec<String>,
    /// Include directories, passed as `-I` and watched for changes.
    pub include_dirs: Vec<PathBuf>,
    /// Exact C function names to allowlist.
    pub allow_functions: Vec<&'static str>,
    /// Exact C type names to allowlist.
    pub allow_types: Vec<&'static str>,
    /// Regexes for variables and macro constants to allowlist.
    pub allow_vars: Vec<&'static str>,
    /// Macro constants emitted with an explicit integer type, as
    /// `(anchored regex on the macro name, IntKind)`.
    ///
    /// bindgen's default macro type fits these headers poorly: evdev codes
    /// need `u16`, kx122 registers need `u8`, and some fields need `c_int` or
    /// `c_ulong`. Entries are tried in order and the first matching pattern
    /// wins. Macros that do not match keep bindgen's default behaviour.
    pub macro_types: Vec<(&'static str, bindgen::callbacks::IntKind)>,
    /// Extra clang arguments, for example `pkg-config` cflags.
    pub extra_clang_args: Vec<String>,
    /// Skip the unit unless the target OS is Linux.
    pub linux_only: bool,
    /// Constants clang evaluates from a C expression, as `(name, expr)`.
    ///
    /// For function-like macro expansions such as ioctl request numbers
    /// (`_IOW(...)`), which bindgen's macro parser cannot evaluate. Each
    /// becomes `pub const <name>: c_ulong`.
    pub computed_constants: Vec<(&'static str, &'static str)>,
    /// Regexes for types another unit already generates.
    ///
    /// The including module must bring those types into scope, so one C type
    /// maps to one Rust type across units.
    pub blocklist_types: Vec<&'static str>,
    /// Exact names of types emitted as opaque blobs of the right size and
    /// alignment, for types Rust only handles by pointer whose internals
    /// bindgen cannot lay out (for example a `jmp_buf` with an aligned
    /// typedef on 32-bit ARM).
    pub opaque_types: Vec<&'static str>,
}

/// Computes a unit's header provenance after its headers are prepared.
type ProvenanceFn = fn(&Context) -> Result<String>;

type UnitFn = fn(&Context) -> Result<Option<Unit>>;

/// Every unit and its provenance builder, in generation order.
const UNITS: &[(UnitFn, ProvenanceFn)] = &[
    (mupdf::unit, mupdf::provenance),
    (freetype::unit, freetype::provenance),
    (harfbuzz::unit, harfbuzz::provenance),
    (djvulibre::unit, djvulibre::provenance),
    (linux::unit, linux::provenance),
    (mxcfb::unit, mxcfb::provenance),
    (hwtcon::unit, hwtcon::provenance),
    (sunxi::unit, sunxi::provenance),
    (ion::unit, ion::provenance),
    (kx122::unit, kx122::provenance),
];

/// Generates `OUT_DIR/<unit>.rs` for every unit that returns a [`Unit`], and
/// `OUT_DIR/script_map.rs` pairing the HarfBuzz script constants with their
/// MuPDF UCDN values.
///
/// Units returning `None` produce no file.
///
/// The thirdparty submodules whose headers the active units read are
/// initialised before bindgen runs.
pub fn generate(ctx: &Context) -> Result<()> {
    let mut units = Vec::new();
    for &(unit_fn, provenance) in UNITS {
        let Some(unit) = unit_fn(ctx)? else {
            continue;
        };
        if unit.linux_only && ctx.target_os != "linux" {
            continue;
        }
        units.push((unit, provenance));
    }

    ensure_header_submodules(ctx, &units)?;

    let seen = Rc::new(RefCell::new(ScriptSeen::default()));
    for (unit, provenance) in &units {
        let bindings = builder(ctx, unit, *provenance, &seen)?
            .generate()
            .map_err(|err| anyhow::anyhow!("bindgen failed for {}: {err}", unit.name))?;
        let path = ctx.out_dir.join(format!("{}.rs", unit.name));
        bindings
            .write_to_file(&path)
            .with_context(|| format!("failed to write {}", path.display()))?;
    }
    write_script_map(ctx, &seen.borrow())
}

/// Initialises the thirdparty submodules that supply the headers of `units`.
fn ensure_header_submodules(ctx: &Context, units: &[(Unit, ProvenanceFn)]) -> Result<()> {
    let include_dirs: Vec<PathBuf> = units
        .iter()
        .flat_map(|(unit, _)| unit.include_dirs.iter().cloned())
        .collect();
    let missing = missing_submodules(&ctx.root, &include_dirs);
    if missing.is_empty() {
        return Ok(());
    }
    crate::git::submodules::ensure_submodule_paths(&ctx.root, &missing)
}

/// Returns the sorted, de-duplicated `thirdparty/<name>` submodule paths read
/// by `include_dirs` whose checkout is uninitialised.
///
/// Include directories outside `<root>/thirdparty/` are ignored. A submodule
/// counts as missing when `<root>/thirdparty/<name>` does not open as a git
/// repository, which also catches a `.git` file pointing at a missing git dir.
fn missing_submodules(root: &Path, include_dirs: &[PathBuf]) -> Vec<String> {
    let thirdparty = root.join("thirdparty");
    let mut missing = BTreeSet::new();
    for dir in include_dirs {
        let Ok(rel) = dir.strip_prefix(&thirdparty) else {
            continue;
        };
        let Some(Component::Normal(name)) = rel.components().next() else {
            continue;
        };
        if crate::git::open_repo(&thirdparty.join(name)).is_none() {
            missing.insert(
                PathBuf::from("thirdparty")
                    .join(name)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    missing.into_iter().collect()
}

/// HarfBuzz and MuPDF script constants seen while generating the units.
#[derive(Debug, Default)]
struct ScriptSeen {
    hb: BTreeSet<String>,
    ucdn: BTreeMap<String, i64>,
}

/// Script names whose MuPDF spelling differs from the HarfBuzz one.
const SCRIPT_ALIASES: &[(&str, &str)] = &[("CANADIAN_SYLLABICS", "CANADIAN_ABORIGINAL")];

/// Pairs each HarfBuzz script constant with the MuPDF UCDN value of the same
/// script, in HarfBuzz name order.
fn pair_script_names(seen: &ScriptSeen) -> Vec<(String, i64)> {
    seen.hb
        .iter()
        .filter_map(|hb| {
            let stem = hb.strip_prefix("HB_SCRIPT_")?;
            let stem = SCRIPT_ALIASES
                .iter()
                .find(|(from, _)| *from == stem)
                .map_or(stem, |&(_, to)| to);
            let value = *seen.ucdn.get(&format!("UCDN_SCRIPT_{stem}"))?;
            Some((hb.clone(), value))
        })
        .collect()
}

/// Writes `OUT_DIR/script_map.rs`: `ucdn_script` maps a HarfBuzz script to its
/// UCDN script value, or `None` when MuPDF has no matching script.
fn write_script_map(ctx: &Context, seen: &ScriptSeen) -> Result<()> {
    let mut out = String::from(
        "/// Maps a HarfBuzz script to its MuPDF UCDN script value.\n\
         pub(crate) fn ucdn_script(script: hb_script_t) -> Option<core::ffi::c_int> {\n    \
         match script {\n",
    );
    let pairs = pair_script_names(seen);
    for (hb, value) in &pairs {
        out.push_str(&format!("        {hb} => Some({value}),\n"));
    }
    out.push_str("        _ => None,\n    }\n}\n\n");
    out.push_str("/// Every HarfBuzz script that has a MuPDF UCDN script value.\n");
    out.push_str("pub(crate) const MAPPED_SCRIPTS: &[hb_script_t] = &[\n");
    for (hb, _) in &pairs {
        out.push_str(&format!("    {hb},\n"));
    }
    out.push_str("];\n");
    let path = ctx.out_dir.join("script_map.rs");
    std::fs::write(&path, out).with_context(|| format!("failed to write {}", path.display()))
}

/// Builds a configured [`bindgen::Builder`] for `unit`.
///
/// Writes the wrapper header into `OUT_DIR` only when its contents changed,
/// and emits `rerun-if-changed` for every include directory. The
/// [`bindgen::CargoCallbacks`](struct@bindgen::CargoCallbacks) callback additionally tracks every header clang
/// reads, so edits below the include directories rerun the build.
///
/// Computes the unit's provenance after the header submodules are ready.
///
/// For Kobo, bindgen's include-path detection is off: it runs the host
/// `clang -v`, whose wrapper reports the host libc headers. The cross
/// sysroot and the GCC builtin include directory from [`kobo_cross_args`]
/// replace it.
fn builder(
    ctx: &Context,
    unit: &Unit,
    provenance: ProvenanceFn,
    seen: &Rc<RefCell<ScriptSeen>>,
) -> Result<bindgen::Builder> {
    let wrapper = ctx.out_dir.join(format!("{}_wrapper.h", unit.name));
    write_if_changed(&wrapper, &wrapper_contents(unit))
        .with_context(|| format!("failed to write {}", wrapper.display()))?;
    let provenance_text = provenance(ctx)?;

    let mut builder = bindgen::Builder::default()
        .header(wrapper.to_string_lossy())
        .clang_arg(format!("--target={}", ctx.target))
        .default_enum_style(bindgen::EnumVariation::Consts)
        .prepend_enum_name(false)
        .layout_tests(true)
        .derive_default(true)
        .generate_comments(false)
        .wrap_unsafe_ops(true)
        .parse_callbacks(Box::new(Callbacks {
            seen: Rc::clone(seen),
            macro_types: compile_macro_types(unit.name, &unit.macro_types)?,
        }))
        .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
        .raw_line(provenance_comment(unit, &provenance_text));

    if let Mode::Kobo = ctx.mode {
        builder = builder.detect_include_paths(false);
        for arg in kobo_cross_args()? {
            builder = builder.clang_arg(arg);
        }
    }

    for dir in &unit.include_dirs {
        builder = builder.clang_arg(format!("-I{}", dir.display()));
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    for arg in &unit.extra_clang_args {
        builder = builder.clang_arg(arg);
    }

    for name in &unit.allow_functions {
        builder = builder.allowlist_function(format!("^{name}$"));
    }
    for name in &unit.allow_types {
        builder = builder.allowlist_type(format!("^{name}$"));
    }
    for pattern in &unit.allow_vars {
        builder = builder.allowlist_var(pattern);
    }
    for (name, _) in &unit.computed_constants {
        builder = builder.allowlist_var(format!("^{COMPUTED_PREFIX}{name}$"));
    }
    for pattern in &unit.blocklist_types {
        builder = builder.blocklist_type(pattern);
    }
    for name in &unit.opaque_types {
        builder = builder.opaque_type(format!("^{name}$"));
    }

    Ok(builder)
}

/// Prefix of the `static const` declarations that carry computed constants.
///
/// The declaration cannot reuse the C name, because the macro of that name
/// would expand inside it; [`Callbacks`] restores the name.
const COMPUTED_PREFIX: &str = "cadmus_computed_";

/// Wrapper header: the unit's include lines, then one `static const`
/// declaration per computed constant, whose initializer clang evaluates.
fn wrapper_contents(unit: &Unit) -> String {
    let mut out = unit.headers.join("\n");
    out.push('\n');
    for (name, expr) in &unit.computed_constants {
        out.push_str(&format!(
            "static const unsigned long {COMPUTED_PREFIX}{name} = (unsigned long)({expr});\n"
        ));
    }
    out
}

/// Renames computed constants back to their C names, assigns configured
/// integer types to matching macros, and records the HarfBuzz script constants
/// and MuPDF UCDN script values for `script_map.rs`.
#[derive(Debug)]
struct Callbacks {
    seen: Rc<RefCell<ScriptSeen>>,
    macro_types: Vec<(Regex, bindgen::callbacks::IntKind)>,
}

impl bindgen::callbacks::ParseCallbacks for Callbacks {
    fn item_name(&self, item: bindgen::callbacks::ItemInfo) -> Option<String> {
        item.name.strip_prefix(COMPUTED_PREFIX).map(str::to_owned)
    }

    fn int_macro(&self, name: &str, value: i64) -> Option<bindgen::callbacks::IntKind> {
        if name.starts_with("UCDN_SCRIPT_") {
            self.seen.borrow_mut().ucdn.insert(name.to_owned(), value);
        }
        macro_int_kind(&self.macro_types, name)
    }

    fn enum_variant_name(
        &self,
        _enum_name: Option<&str>,
        original_variant_name: &str,
        _variant_value: bindgen::callbacks::EnumVariantValue,
    ) -> Option<String> {
        if original_variant_name.starts_with("HB_SCRIPT_") {
            self.seen
                .borrow_mut()
                .hb
                .insert(original_variant_name.to_owned());
        }
        None
    }
}

/// Compiles the unit's `macro_types` patterns, reporting which unit has a bad
/// regex.
fn compile_macro_types(
    unit_name: &str,
    macro_types: &[(&'static str, bindgen::callbacks::IntKind)],
) -> Result<Vec<(Regex, bindgen::callbacks::IntKind)>> {
    macro_types
        .iter()
        .map(|&(pattern, kind)| {
            Regex::new(pattern)
                .with_context(|| {
                    format!("invalid macro_types pattern {pattern:?} in unit {unit_name}")
                })
                .map(|regex| (regex, kind))
        })
        .collect()
}

/// Returns the first configured integer type whose pattern matches `name`.
fn macro_int_kind(
    macro_types: &[(Regex, bindgen::callbacks::IntKind)],
    name: &str,
) -> Option<bindgen::callbacks::IntKind> {
    macro_types
        .iter()
        .find_map(|(pattern, kind)| pattern.is_match(name).then_some(*kind))
}

/// Writes `contents` to `path` unless the file already holds those bytes.
///
/// Returns whether the file was written. Keeping an unchanged wrapper header's
/// mtime stable prevents Cargo from rerunning every build now that bindgen
/// tracks the header files it reads.
fn write_if_changed(path: &Path, contents: &str) -> std::io::Result<bool> {
    if let Ok(existing) = std::fs::read(path)
        && existing == contents.as_bytes()
    {
        return Ok(false);
    }
    std::fs::write(path, contents)?;
    Ok(true)
}

/// Formats the revision of a `thirdparty/<name>` submodule: its full commit
/// SHA and `git describe` string.
fn submodule_revision_line(label: &str, commit: &str, describe: &str) -> String {
    format!("{label} submodule commit: {commit} (git describe: {describe}).")
}

/// Returns the provenance line for headers from `thirdparty/<name>`.
pub(crate) fn submodule_provenance_line(ctx: &Context, name: &str) -> String {
    let (commit, describe) = crate::thirdparty_versions::working_tree_revision(&ctx.root, name);
    submodule_revision_line(&format!("thirdparty/{name}"), &commit, &describe)
}

/// Formats a `pkg-config --modversion` provenance line.
fn pkg_config_version_line(pkg: &str, version: &str) -> String {
    format!("pkg-config --modversion {pkg}: {version}")
}

/// Returns the provenance line for a native library resolved by `pkg-config`.
pub(crate) fn pkg_config_provenance_line(pkg: &str) -> Result<String> {
    let version = native::pkg_config_modversion(pkg)
        .with_context(|| format!("failed to read pkg-config version for {pkg}"))?;
    Ok(pkg_config_version_line(pkg, &version))
}

fn provenance_comment(unit: &Unit, provenance: &str) -> String {
    let mut out = format!(
        "// Generated by build-deps bindings ({}). Do not edit.",
        unit.name
    );
    for line in provenance.lines() {
        out.push_str("\n// ");
        out.push_str(line);
    }
    out
}

/// Where a library's headers come from for the active [`Mode`].
#[derive(Debug, PartialEq)]
pub(crate) enum IncludeSource {
    /// Directories given explicitly.
    Dirs(Vec<PathBuf>),
    /// Flags reported by `pkg-config --cflags <name>`.
    PkgConfig(&'static str),
}

/// Include directories and extra clang arguments for one library.
#[derive(Debug, Default)]
pub(crate) struct Includes {
    pub dirs: Vec<PathBuf>,
    pub clang_args: Vec<String>,
}

/// Selects the include source for a library that lives under `thirdparty/`.
///
/// Native builds use `pkg-config` with `pkg`. Kobo and skip builds use the
/// checked-out submodule tree at `thirdparty/<subpath>`.
pub(crate) fn include_source(
    mode: &Mode,
    root: &Path,
    subpath: &str,
    pkg: &'static str,
) -> IncludeSource {
    match mode {
        Mode::Native { .. } => IncludeSource::PkgConfig(pkg),
        Mode::Kobo | Mode::SkipNative => {
            IncludeSource::Dirs(vec![root.join("thirdparty").join(subpath)])
        }
    }
}

/// Splits `pkg-config --cflags` output into shell-style arguments.
fn parse_pkg_config_cflags(pkg: &str, cflags: &str) -> Result<Vec<String>> {
    shlex::split(cflags).ok_or_else(|| {
        anyhow::anyhow!("pkg-config --cflags for {pkg} returned invalid shell quoting: {cflags:?}")
    })
}

/// Resolves the include source for a thirdparty library into [`Includes`].
pub(crate) fn includes_for(ctx: &Context, subpath: &str, pkg: &'static str) -> Result<Includes> {
    match include_source(&ctx.mode, &ctx.root, subpath, pkg) {
        IncludeSource::Dirs(dirs) => Ok(Includes {
            dirs,
            clang_args: Vec::new(),
        }),
        IncludeSource::PkgConfig(name) => {
            let cflags = native::pkg_config_cflags(name)?;
            Ok(Includes {
                dirs: Vec::new(),
                clang_args: parse_pkg_config_cflags(name, &cflags)?,
            })
        }
    }
}

/// Selects the patched MuPDF include directory for the active [`Mode`].
///
/// Kobo and native builds use the patched copy under
/// `target/cadmus-build-deps/<TARGET>/mupdf/include`. Native builds use the
/// path they were given. Skip builds read the checked-out submodule.
pub(crate) fn mupdf_include_dir(mode: &Mode, root: &Path) -> PathBuf {
    match mode {
        Mode::Kobo => kobo::build_root(root).join("mupdf/include"),
        Mode::Native { mupdf_include } => mupdf_include.clone(),
        Mode::SkipNative => root.join("thirdparty/mupdf/include"),
    }
}

/// Returns the Kobo cross-toolchain sysroot path.
pub(crate) fn kobo_sysroot() -> Result<String> {
    cmd::output(KOBO_CC, &["-print-sysroot"], Path::new("."), &[])
}

/// Cross-toolchain clang arguments for the Kobo target: the sysroot and the
/// GCC internal include directory, so host headers do not leak in.
fn kobo_cross_args() -> Result<Vec<String>> {
    let sysroot = kobo_sysroot()?;
    let include = cmd::output(KOBO_CC, &["-print-file-name=include"], Path::new("."), &[])?;
    Ok(vec![
        format!("--sysroot={sysroot}"),
        "-isystem".to_owned(),
        include,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_types_match_anchored_names_in_order() {
        let table = compile_macro_types(
            "test",
            &[
                ("^EV_.*$", bindgen::callbacks::IntKind::U16),
                ("^EV_KEY$", bindgen::callbacks::IntKind::U32),
                ("^FT_STYLE_FLAG_.*$", bindgen::callbacks::IntKind::Long),
                ("^I2C_SMBUS_READ$", bindgen::callbacks::IntKind::U8),
            ],
        )
        .expect("patterns compile");
        assert_eq!(
            macro_int_kind(&table, "EV_KEY"),
            Some(bindgen::callbacks::IntKind::U16)
        );
        assert_eq!(
            macro_int_kind(&table, "FT_STYLE_FLAG_BOLD"),
            Some(bindgen::callbacks::IntKind::Long)
        );
        assert_eq!(
            macro_int_kind(&table, "I2C_SMBUS_READ"),
            Some(bindgen::callbacks::IntKind::U8)
        );
        assert_eq!(macro_int_kind(&table, "XEV_KEY"), None);
        assert_eq!(macro_int_kind(&table, "KEY_SPACE"), None);
    }

    #[test]
    fn script_names_pair_by_suffix_with_alias() {
        let mut seen = ScriptSeen::default();
        seen.hb.extend(
            [
                "HB_SCRIPT_HAN",
                "HB_SCRIPT_CANADIAN_SYLLABICS",
                "HB_SCRIPT_ONLY_HB",
            ]
            .map(str::to_owned),
        );
        seen.ucdn.insert("UCDN_SCRIPT_HAN".to_owned(), 35);
        seen.ucdn
            .insert("UCDN_SCRIPT_CANADIAN_ABORIGINAL".to_owned(), 27);
        assert_eq!(
            pair_script_names(&seen),
            vec![
                ("HB_SCRIPT_CANADIAN_SYLLABICS".to_owned(), 27),
                ("HB_SCRIPT_HAN".to_owned(), 35),
            ]
        );
    }

    #[test]
    fn thirdparty_library_uses_pkg_config_when_native() {
        let mode = Mode::Native {
            mupdf_include: PathBuf::from("/m"),
        };
        let source = include_source(&mode, Path::new("/root"), "freetype2/include", "freetype2");
        assert_eq!(source, IncludeSource::PkgConfig("freetype2"));
    }

    #[test]
    fn thirdparty_library_uses_submodule_for_kobo_and_skip() {
        let expected = IncludeSource::Dirs(vec![PathBuf::from("/root/thirdparty/harfbuzz/src")]);
        assert_eq!(
            include_source(&Mode::Kobo, Path::new("/root"), "harfbuzz/src", "harfbuzz"),
            expected
        );
        assert_eq!(
            include_source(
                &Mode::SkipNative,
                Path::new("/root"),
                "harfbuzz/src",
                "harfbuzz"
            ),
            expected
        );
    }

    #[test]
    fn mupdf_uses_given_include_when_native() {
        let mode = Mode::Native {
            mupdf_include: PathBuf::from("/host/mupdf/include"),
        };
        assert_eq!(
            mupdf_include_dir(&mode, Path::new("/root")),
            PathBuf::from("/host/mupdf/include")
        );
    }

    #[test]
    fn mupdf_uses_build_root_for_kobo() {
        assert_eq!(
            mupdf_include_dir(&Mode::Kobo, Path::new("/root")),
            kobo::build_root(Path::new("/root")).join("mupdf/include")
        );
    }

    #[test]
    fn mupdf_uses_submodule_for_skip() {
        assert_eq!(
            mupdf_include_dir(&Mode::SkipNative, Path::new("/root")),
            PathBuf::from("/root/thirdparty/mupdf/include")
        );
    }

    #[test]
    fn pkg_config_cflags_keep_escaped_spaces_together() {
        let args = parse_pkg_config_cflags("example", r"-I/tmp/with\ space/include -DFOO=1")
            .expect("valid cflags");
        assert_eq!(
            args,
            vec!["-I/tmp/with space/include".to_owned(), "-DFOO=1".to_owned()]
        );
    }

    #[test]
    fn pkg_config_cflags_reject_invalid_quoting_with_package_name() {
        let err = parse_pkg_config_cflags("ddjvuapi", "\"unterminated").unwrap_err();
        assert!(err.to_string().contains("ddjvuapi"));
    }

    #[test]
    fn write_if_changed_rewrites_only_changed_contents() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("wrapper.h");
        assert!(write_if_changed(&path, "first").expect("write"));
        assert!(!write_if_changed(&path, "first").expect("unchanged"));
        assert!(write_if_changed(&path, "second").expect("rewrite"));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "second");
    }

    #[test]
    fn submodule_revision_line_formats_commit_and_describe() {
        let line =
            submodule_revision_line("thirdparty/example", "commit-sha-value", "describe-value");
        assert_eq!(
            line,
            "thirdparty/example submodule commit: commit-sha-value \
             (git describe: describe-value)."
        );
    }

    #[test]
    fn pkg_config_version_line_formats_package_and_version() {
        assert_eq!(
            pkg_config_version_line("example-pkg", "version-value"),
            "pkg-config --modversion example-pkg: version-value"
        );
    }

    #[test]
    fn missing_submodules_tracks_uninitialised_thirdparty_checkouts() {
        let root = tempfile::tempdir().expect("tempdir");
        let root_path = root.path();
        let thirdparty = root_path.join("thirdparty");
        let freetype = thirdparty.join("freetype2/include");
        let harfbuzz = thirdparty.join("harfbuzz/src");
        let fbink = thirdparty.join("fbink/eink");
        std::fs::create_dir_all(&freetype).expect("freetype dir");
        std::fs::create_dir_all(&harfbuzz).expect("harfbuzz dir");
        std::fs::create_dir_all(&fbink).expect("fbink dir");
        gix::ThreadSafeRepository::init_opts(
            thirdparty.join("harfbuzz"),
            gix::create::Kind::WithWorktree,
            gix::create::Options::default(),
            gix::open::Options::isolated(),
        )
        .expect("init harfbuzz repo");
        std::fs::write(
            thirdparty.join("fbink/.git"),
            "gitdir: ../../.git/modules/thirdparty/fbink",
        )
        .expect("stale fbink .git file");

        let include_dirs = vec![
            freetype,
            harfbuzz,
            fbink.clone(),
            fbink.clone(),
            fbink,
            root_path.join("target/cadmus-build-deps/mupdf/include"),
            root_path.join("thirdparty/mupdf/include"),
            PathBuf::from("/usr/include"),
        ];

        assert_eq!(
            missing_submodules(root_path, &include_dirs),
            vec![
                "thirdparty/fbink".to_owned(),
                "thirdparty/freetype2".to_owned(),
                "thirdparty/mupdf".to_owned(),
            ]
        );
    }
}
