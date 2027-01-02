//! Build script for the `core` crate.
//!
//! All third-party dependency orchestration lives in the
//! `build_deps` crate. This script's responsibilities are limited to:
//!
//! 1. Emitting compile-time metadata (git version, PR info, build
//!    provenance).
//! 2. Asking `build_deps` to produce the MuPDF/libwebp artifacts
//!    needed for the active target.
//! 3. Translating those artifacts into `cargo:rustc-link-*`
//!    directives for the Rust compiler.
//! 4. Generating the locales and bundled asset manifests.
//!
//! The whole script returns `Result`; the single `panic!` lives in
//! [`main`] so failures surface as a coherent error chain with cargo's
//! expected non-zero exit.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use build_deps::bindings;
use build_deps::build::kobo;
use build_deps::build::{mupdf_wrapper, native};
use build_deps::build_metadata;
use build_deps::cargo_features::{cargo_feature_env_key, collect_enabled_feature_names};
use build_deps::thirdparty_versions::{collect_thirdparty_versions, submodule_git_dir};
use build_deps::versions::LIBRARY_NAMES;
use nix::unistd::{Uid, User};

/// Asset directories whose files are listed in the bundled asset manifest.
///
/// OTA removes the listed files before it installs a new bundle. Keyboard
/// layouts are compiled into the binary and no longer shipped, but releases
/// that installed `keyboard-layouts/` still need that cleanup, so it stays here.
const BUNDLED_ASSET_DIRS: &[&str] = &[
    "bin",
    "css",
    "fonts",
    "hyphenation-patterns",
    "icons",
    "keyboard-layouts",
    "resources",
];

/// Set this to any changing value to force build metadata to refresh.
const FORCE_REBUILD_ENV: &str = "FORCE_REBUILD";

/// When set, skip building third-party native dependencies. Bindings are
/// still generated and the thirdparty link directives still emitted. Used by
/// `cargo doc` and other workflows that only need Rust source analysis.
const SKIP_THIRDPARTY_DEPS_ENV: &str = "CADMUS_SKIP_THIRDPARTY_DEPS";

fn main() {
    if let Err(err) = try_main() {
        panic!("cadmus build script failed: {err:#}");
    }
}

/// Returns `true` when `CADMUS_SKIP_THIRDPARTY_DEPS` is set,
/// indicating that native dependency building should be skipped.
fn skip_thirdparty_deps() -> bool {
    env::var_os(SKIP_THIRDPARTY_DEPS_ENV).is_some()
}

fn try_main() -> Result<()> {
    ensure_device_feature()?;

    let target = env::var("TARGET").context("TARGET not set")?;

    println!("cargo:rerun-if-changed=Cargo.toml");
    for input in build_deps::git::version_inputs(&workspace_root()?) {
        println!("cargo:rerun-if-changed={}", input.display());
    }
    println!("cargo:rerun-if-env-changed={FORCE_REBUILD_ENV}");
    println!("cargo:rerun-if-env-changed={SKIP_THIRDPARTY_DEPS_ENV}");
    println!("cargo:rerun-if-env-changed=TARGET");

    let root = workspace_root()?;

    let (git_version, pr_info) = get_version_info()?;
    println!("cargo:rustc-env=GIT_VERSION={git_version}");
    if let Some(pr) = pr_info {
        println!("cargo:rustc-env=PR_INFO={pr}");
    }

    let features = enabled_features();
    let provenance = build_metadata::commit_provenance(&root);
    let timestamp = build_metadata::build_timestamp(&provenance, is_release());
    println!(
        "cargo:rustc-env=BUILD_UUID={}",
        build_metadata::build_uuid(&provenance, &features, timestamp)
    );

    let build_attributes = get_build_attributes()?;
    println!("cargo:rustc-env=BUILD_USER={}", build_attributes.user);
    println!("cargo:rustc-env=BUILD_HOST={}", build_attributes.host);
    println!("cargo:rustc-env=BUILD_TIMESTAMP={timestamp}");

    generate_cargo_features(&features)?;

    println!("cargo:rerun-if-env-changed=GH_OAUTH_CLIENT_ID");
    let client_id =
        env::var("GH_OAUTH_CLIENT_ID").unwrap_or_else(|_| "GH_OAUTH_CLIENT_ID_NOT_SET".to_string());
    println!("cargo:rustc-env=GH_OAUTH_CLIENT_ID={client_id}");

    generate_migration_hash()?;
    generate_locales()?;
    generate_keyboard_layouts(&root)?;
    generate_bundled_assets()?;
    generate_icon_names(&root)?;
    generate_cadmus_log_targets(&root)?;

    let host = env::var("HOST").context("HOST not set")?;
    if skip_thirdparty_deps() {
        if host != target {
            bail!(
                "skip mode supports host targets only: HOST={host} != TARGET={target}. Build the target normally or run on a matching host."
            );
        }
        println!("Skipping thirdparty deps");
        generate_bindings(&root, &target, bindings::Mode::SkipNative)?;
        emit_thirdparty_link_directives();
    } else {
        if target == "arm-unknown-linux-gnueabihf" {
            emit_kobo_link_directives();
            kobo::ensure_kobo_artifacts(&root)?;
            generate_bindings(&root, &target, bindings::Mode::Kobo)?;
        } else {
            if host != target {
                bail!(
                    "cross-compilation detected: HOST={host} != TARGET={target}. Set up cross-compilation support for this target."
                );
            }

            let artifacts =
                native::ensure_native_artifacts(&root).context("failed to build native deps")?;
            mupdf_wrapper::build_native_if_needed(&root, &artifacts.include)
                .context("failed to build mupdf_wrapper")?;
            emit_native_link_directives(&root, &target)?;
            generate_bindings(
                &root,
                &target,
                bindings::Mode::Native {
                    mupdf_include: artifacts.include,
                },
            )?;
        }

        emit_common_link_directives();
        emit_thirdparty_link_directives();
    }

    generate_thirdparty_versions(&root)?;

    Ok(())
}

/// Writes the `bindgen` output for the active build mode into `OUT_DIR`.
fn generate_bindings(root: &Path, target: &str, mode: bindings::Mode) -> Result<()> {
    let target_os = env::var("CARGO_CFG_TARGET_OS").context("CARGO_CFG_TARGET_OS not set")?;
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").context("OUT_DIR not set")?);
    bindings::generate(&bindings::Context {
        root: root.to_owned(),
        target: target.to_owned(),
        target_os,
        out_dir,
        mode,
    })
}

fn emit_native_link_directives(root: &Path, target: &str) -> Result<()> {
    let target_os = env::var("CARGO_CFG_TARGET_OS").context("CARGO_CFG_TARGET_OS not set")?;
    let build_deps = root.join("target/cadmus-build-deps").join(target);
    let libwebp = build_deps.join("libwebp");

    match target_os.as_ref() {
        "linux" => {
            println!("cargo:rustc-link-search=target/mupdf_wrapper/Linux");
            println!(
                "cargo:rustc-link-search=native={}/src/.libs",
                libwebp.display()
            );
            println!(
                "cargo:rustc-link-search=native={}/sharpyuv/.libs",
                libwebp.display()
            );
            println!(
                "cargo:rustc-link-search=native={}/src/demux/.libs",
                libwebp.display()
            );
            println!("cargo:rustc-link-lib=dylib=stdc++");
        }
        "macos" => {
            println!("cargo:rustc-link-search=target/mupdf_wrapper/Darwin");
            println!(
                "cargo:rustc-link-search=native={}/src/.libs",
                libwebp.display()
            );
            println!(
                "cargo:rustc-link-search=native={}/sharpyuv/.libs",
                libwebp.display()
            );
            println!(
                "cargo:rustc-link-search=native={}/src/demux/.libs",
                libwebp.display()
            );
            println!("cargo:rustc-link-lib=dylib=c++");
        }
        other => bail!("unsupported platform: {other}"),
    }

    println!("cargo:rustc-link-lib=mupdf-third");
    Ok(())
}

fn emit_kobo_link_directives() {
    println!("cargo:rustc-env=PKG_CONFIG_ALLOW_CROSS=1");
    println!("cargo:rustc-link-search=target/mupdf_wrapper/Kobo");
    println!("cargo:rustc-link-search=libs");
    println!("cargo:rustc-link-lib=dylib=stdc++");
}

fn emit_common_link_directives() {
    println!("cargo:rustc-link-lib=z");
    println!("cargo:rustc-link-lib=bz2");
    println!("cargo:rustc-link-lib=jpeg");
    println!("cargo:rustc-link-lib=png16");
    println!("cargo:rustc-link-lib=gumbo");
    println!("cargo:rustc-link-lib=openjp2");
    println!("cargo:rustc-link-lib=jbig2dec");
    println!("cargo:rustc-link-lib=webp");
    println!("cargo:rustc-link-lib=sharpyuv");
    println!("cargo:rustc-link-lib=webpdemux");
}

/// Links the thirdparty libraries whose FFI declarations are generated by
/// `build_deps::bindings`. `mupdf_wrapper` is static and must come before
/// `mupdf`, which depends on it. Emitted in skip mode as well, where the
/// libraries themselves are not built.
fn emit_thirdparty_link_directives() {
    println!("cargo:rustc-link-lib=freetype");
    println!("cargo:rustc-link-lib=harfbuzz");
    println!("cargo:rustc-link-lib=djvulibre");
    println!("cargo:rustc-link-lib=static=mupdf_wrapper");
    println!("cargo:rustc-link-lib=mupdf");
}

fn generate_locales() -> Result<()> {
    println!("cargo:rerun-if-changed=i18n/");
    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    let locales_dir = Path::new("i18n");
    let mut locales: Vec<String> = std::fs::read_dir(locales_dir)
        .with_context(|| format!("i18n/ directory not found: {}", locales_dir.display()))?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if entry.file_type().ok()?.is_dir() {
                entry.file_name().into_string().ok()
            } else {
                None
            }
        })
        .collect();
    locales.sort();
    let entries: String = locales.iter().map(|l| format!("    \"{l}\",\n")).collect();
    let generated = format!("pub const AVAILABLE_LOCALES: &[&str] = &[\n{entries}];\n");
    std::fs::write(Path::new(&out_dir).join("locales.rs"), generated)
        .context("failed to write locales.rs")?;
    Ok(())
}

fn generate_keyboard_layouts(root: &Path) -> Result<()> {
    let layouts_dir = root.join("keyboard-layouts");
    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    let mut layouts = Vec::new();
    let mut variants = BTreeSet::new();

    println!("cargo:rerun-if-changed={}", layouts_dir.display());

    for entry in fs::read_dir(&layouts_dir)
        .with_context(|| format!("failed to read {}", layouts_dir.display()))?
    {
        let entry =
            entry.with_context(|| format!("failed to read entry in {}", layouts_dir.display()))?;
        let path = entry.path();

        if !entry
            .file_type()
            .with_context(|| format!("failed to read type for {}", path.display()))?
            .is_file()
            || path.extension().and_then(|extension| extension.to_str()) != Some("json")
        {
            continue;
        }

        println!("cargo:rerun-if-changed={}", path.display());
        let document: serde_json::Value = serde_json::from_slice(
            &fs::read(&path).with_context(|| format!("failed to read {}", path.display()))?,
        )
        .with_context(|| format!("failed to parse {}", path.display()))?;
        let name = document
            .get("name")
            .and_then(serde_json::Value::as_str)
            .with_context(|| format!("layout {} has no string name", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .with_context(|| format!("layout filename is not valid UTF-8: {}", path.display()))?;
        let variant = keyboard_layout_variant(stem)
            .with_context(|| format!("invalid layout filename {}", path.display()))?;

        if !variants.insert(variant.clone()) {
            bail!("layout filename {stem:?} generates duplicate variant {variant}");
        }

        let source = fs::canonicalize(&path)
            .with_context(|| format!("failed to resolve {}", path.display()))?;
        layouts.push((variant, name.to_string(), source));
    }

    layouts.sort_by(|left, right| left.0.cmp(&right.0));
    if layouts.is_empty() {
        bail!("no keyboard layouts found in {}", layouts_dir.display());
    }

    let variants: String = layouts
        .iter()
        .map(|(variant, _, _)| format!("    {variant},\n"))
        .collect();
    let all = layouts
        .iter()
        .map(|(variant, _, _)| format!("Self::{variant}"))
        .collect::<Vec<_>>()
        .join(", ");
    let names: String = layouts
        .iter()
        .map(|(variant, name, _)| format!("            Self::{variant} => {name:?},\n"))
        .collect();
    let sources: String = layouts
        .iter()
        .map(|(variant, _, source)| {
            format!(
                "            Self::{variant} => include_str!({:?}),\n",
                source.display().to_string()
            )
        })
        .collect();
    let generated = format!(
        r#"/// A keyboard layout bundled at compile time from `keyboard-layouts/`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Layout {{
{variants}}}

impl Layout {{
    /// Every bundled layout, in variant order.
    pub fn all() -> &'static [Layout] {{
        &[{all}]
    }}

    /// The name stored in settings and shown to the user.
    pub fn name(self) -> &'static str {{
        match self {{
{names}        }}
    }}

    /// The layout definition as JSON.
    pub fn json(self) -> &'static str {{
        match self {{
{sources}        }}
    }}
}}

impl std::fmt::Display for Layout {{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{
        formatter.write_str(self.name())
    }}
}}
"#
    );

    fs::write(Path::new(&out_dir).join("keyboard_layouts.rs"), generated)
        .context("failed to write keyboard_layouts.rs")?;
    Ok(())
}

fn keyboard_layout_variant(name: &str) -> Result<String> {
    let mut variant = String::new();
    let mut capitalize = true;

    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            if variant.is_empty() && character.is_ascii_digit() {
                bail!("layout names must start with a letter");
            }
            if capitalize {
                variant.extend(character.to_uppercase());
                capitalize = false;
            } else {
                variant.push(character);
            }
        } else {
            capitalize = true;
        }
    }

    if variant.is_empty() {
        bail!("layout names must contain a letter");
    }

    Ok(variant)
}

/// Generates the schema migration content hash.
///
/// The hash is embedded in database version stamps so a downgrade is allowed
/// when the running build and database were produced from the same migration
/// set, even if their application versions differ.
fn generate_migration_hash() -> Result<()> {
    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    let migrations_dir = Path::new("migrations");
    let mut migration_files = Vec::new();

    println!("cargo:rerun-if-changed={}", migrations_dir.display());
    collect_migration_files(migrations_dir, migrations_dir, &mut migration_files)?;
    migration_files.sort_by(|a, b| a.0.cmp(&b.0));

    let doc_entries: String = migration_files
        .iter()
        .map(|(relative_path, _)| format!("/// - `{relative_path}`\n"))
        .collect();

    let mut hasher = blake3::Hasher::new();
    for (relative_path, path) in &migration_files {
        hasher.update(relative_path.as_bytes());
        hasher.update(&[0]);
        hasher.update(
            &fs::read(path)
                .with_context(|| format!("failed to read migration {}", path.display()))?,
        );
        hasher.update(&[0]);
    }

    let generated = format!(
        "/// BLAKE3 hash of schema migration files.\n///\n/// Files included in this hash:\n{doc_entries}pub const MIGRATION_HASH: &str = {:?};\n",
        hasher.finalize().to_hex().to_string()
    );

    fs::write(Path::new(&out_dir).join("migration_hash.rs"), generated)
        .context("failed to write migration_hash.rs")?;

    Ok(())
}

fn collect_migration_files(
    root: &Path,
    dir: &Path,
    migration_files: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("failed to read {}", dir.display()))? {
        let entry = entry.with_context(|| format!("failed to read entry in {}", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to read type for {}", path.display()))?;

        if file_type.is_dir() {
            println!("cargo:rerun-if-changed={}", path.display());
            collect_migration_files(root, &path, migration_files)?;
            continue;
        }

        if !file_type.is_file() {
            continue;
        }

        if path.extension().and_then(|e| e.to_str()) != Some("sql") {
            continue;
        }

        println!("cargo:rerun-if-changed={}", path.display());
        let relative_path = path
            .strip_prefix(root)
            .with_context(|| format!("{} is not under {}", path.display(), root.display()))?;
        migration_files.push((relative_path.to_string_lossy().replace('\\', "/"), path));
    }

    Ok(())
}

/// Generates the bundled asset manifest.
///
/// This is later used during OTA to delete them so that
/// the new update bundle can re-install bundled assets.
///
/// This ensures that e.g. there are no lingering scripts, fonts or libs etc
/// when they are removed.
fn generate_bundled_assets() -> Result<()> {
    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    let workspace_root = workspace_root()?;
    let is_kobo = env::var("TARGET").unwrap_or_default() == "arm-unknown-linux-gnueabihf";
    let is_release = env::var("PROFILE").unwrap_or_default() == "release";
    let mut asset_files = Vec::new();

    for dir in BUNDLED_ASSET_DIRS {
        let asset_dir = workspace_root.join(dir);

        if is_kobo
            && is_release
            && matches!(*dir, "bin" | "resources" | "hyphenation-patterns")
            && !asset_dir.is_dir()
        {
            bail!(
                "required asset directory missing: {}. Run `cadmuscli download-assets` before build.",
                asset_dir.display()
            );
        }

        println!("cargo:rerun-if-changed={}", asset_dir.display());
        collect_asset_files(&workspace_root, &asset_dir, &mut asset_files)
            .with_context(|| format!("failed to collect asset files under {}", dir))?;
    }

    asset_files.sort();

    let entries: String = asset_files
        .iter()
        .map(|path| format!("    {path:?},\n"))
        .collect();
    let generated = format!("const BUNDLED_ASSET_FILES: &[&str] = &[\n{entries}];\n");

    std::fs::write(Path::new(&out_dir).join("bundled_assets.rs"), generated)
        .context("failed to write bundled_assets.rs")?;
    Ok(())
}

/// Generates `icon_names.rs`, the `IconName` enum with one variant per
/// `icons/*.svg` file.
///
/// Variant names are the PascalCase form of the file stem, so
/// `angle-left.svg` becomes `IconName::AngleLeft`. Referencing an icon by
/// enum variant makes a missing or misspelled icon a compile error instead of
/// a runtime lookup failure.
fn generate_icon_names(root: &Path) -> Result<()> {
    let icons_dir = root.join("icons");
    println!("cargo:rerun-if-changed={}", icons_dir.display());

    if !icons_dir.is_dir() {
        bail!(
            "icons directory missing: {}. The bundled icons are required to generate `IconName`.",
            icons_dir.display()
        );
    }

    let mut variants: BTreeMap<String, String> = BTreeMap::new();
    for entry in fs::read_dir(&icons_dir)
        .with_context(|| format!("failed to read {}", icons_dir.display()))?
    {
        let path = entry
            .with_context(|| format!("failed to read entry in {}", icons_dir.display()))?
            .path();

        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
            continue;
        }

        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .with_context(|| format!("icon file name is not valid UTF-8: {}", path.display()))?
            .to_string();
        let variant = icon_variant_name(&stem)?;

        if let Some(existing) = variants.insert(variant.clone(), stem.clone()) {
            bail!("icons `{existing}.svg` and `{stem}.svg` both map to `IconName::{variant}`");
        }
    }

    let mut generated = String::from(
        "/// A bundled icon, one variant per file in the workspace `icons/` directory.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum IconName {\n",
    );
    for (variant, stem) in &variants {
        generated.push_str(&format!("    /// The `{stem}.svg` icon.\n    {variant},\n"));
    }
    generated.push_str(
        "}\n\nimpl IconName {\n    /// Every bundled icon, ordered by variant name.\n    pub const ALL: &'static [IconName] = &[\n",
    );
    for variant in variants.keys() {
        generated.push_str(&format!("        IconName::{variant},\n"));
    }
    generated.push_str(
        "    ];\n\n    /// Returns the icon file name without the `.svg` extension.\n    pub const fn file_stem(self) -> &'static str {\n        match self {\n",
    );
    for (variant, stem) in &variants {
        generated.push_str(&format!("            IconName::{variant} => {stem:?},\n"));
    }
    generated.push_str("        }\n    }\n}\n");

    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    fs::write(Path::new(&out_dir).join("icon_names.rs"), generated)
        .context("failed to write icon_names.rs")?;
    Ok(())
}

/// Converts an icon file stem into a PascalCase enum variant name.
///
/// `-` and `_` separate words and digits are kept, so `check_mark-large`
/// becomes `CheckMarkLarge`. Stems with other characters, or that would start
/// with a digit, are rejected because they cannot form a valid identifier.
fn icon_variant_name(stem: &str) -> Result<String> {
    if let Some(invalid) = stem
        .chars()
        .find(|c| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
    {
        bail!("icon `{stem}.svg` contains unsupported character {invalid:?}");
    }

    let variant: String = stem
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .flat_map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase())
                .into_iter()
                .chain(chars)
        })
        .collect();

    if variant.is_empty() || variant.starts_with(|c: char| c.is_ascii_digit()) {
        bail!("icon `{stem}.svg` does not map to a valid enum variant name");
    }
    Ok(variant)
}

/// Writes `cadmus_log_targets.rs`, listing the tracing target of every
/// workspace crate so `logging.level` can be scoped to Cadmus-owned code.
fn generate_cadmus_log_targets(root: &Path) -> Result<()> {
    let workspace_manifest = root.join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", workspace_manifest.display());

    let workspace: toml::Table = toml::from_str(&fs::read_to_string(&workspace_manifest)?)
        .context("failed to parse workspace Cargo.toml")?;
    let members = workspace
        .get("workspace")
        .and_then(|ws| ws.get("members"))
        .and_then(toml::Value::as_array)
        .context("workspace.members missing")?;

    let mut targets = BTreeSet::new();
    for member in members {
        let member = member
            .as_str()
            .context("workspace member is not a string")?;
        let manifest_path = root.join(member).join("Cargo.toml");
        println!("cargo:rerun-if-changed={}", manifest_path.display());
        let manifest: toml::Table = toml::from_str(&fs::read_to_string(&manifest_path)?)
            .with_context(|| format!("failed to parse {}", manifest_path.display()))?;
        targets.extend(crate_log_targets(&manifest)?);
    }

    let entries: String = targets
        .iter()
        .map(|target| format!("    {target:?},\n"))
        .collect();
    let generated = format!(
        "/// Tracing targets of all workspace crates (`logging.level` scope).\nconst CADMUS_LOG_TARGETS: &[&str] = &[\n{entries}];\n"
    );

    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    fs::write(Path::new(&out_dir).join("cadmus_log_targets.rs"), generated)
        .context("failed to write cadmus_log_targets.rs")?;
    Ok(())
}

/// Returns the tracing targets of a workspace crate: the package name, the
/// `[lib].name` and every `[[bin]].name`, with `-` replaced by `_`. Binaries are
/// separate crates whose names can differ from the package name.
fn crate_log_targets(manifest: &toml::Table) -> Result<Vec<String>> {
    let package_name = manifest
        .get("package")
        .and_then(|pkg| pkg.get("name"))
        .and_then(toml::Value::as_str)
        .context("crate has no [package].name")?;
    let lib_name = manifest
        .get("lib")
        .and_then(|lib| lib.get("name"))
        .and_then(toml::Value::as_str);
    let bin_names = manifest
        .get("bin")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|bin| bin.get("name").and_then(toml::Value::as_str));

    Ok(std::iter::once(package_name)
        .chain(lib_name)
        .chain(bin_names)
        .map(|name| name.replace('-', "_"))
        .collect())
}

fn workspace_root() -> Result<PathBuf> {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").context("CARGO_MANIFEST_DIR not set")?);
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .context("workspace root not found")
        .map(Path::to_path_buf)
}

fn collect_asset_files(
    workspace_root: &Path,
    dir: &Path,
    asset_files: &mut Vec<String>,
) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }

    for entry in
        std::fs::read_dir(dir).with_context(|| format!("failed to read {}", dir.display()))?
    {
        let entry = entry.with_context(|| format!("failed to read entry in {}", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to read type for {}", path.display()))?;

        if file_type.is_dir() {
            collect_asset_files(workspace_root, &path, asset_files)?;
            continue;
        }

        if !file_type.is_file() {
            continue;
        }

        let relative_path = path.strip_prefix(workspace_root).with_context(|| {
            format!(
                "{} is not under {}",
                path.display(),
                workspace_root.display()
            )
        })?;

        asset_files.push(relative_path.to_string_lossy().replace('\\', "/"));
    }
    Ok(())
}

struct BuildAttributes {
    user: String,
    host: String,
}

/// Captures build provenance values passed to rustc as compile-time env vars.
fn get_build_attributes() -> Result<BuildAttributes> {
    Ok(BuildAttributes {
        user: build_user(),
        host: or_unknown(&gethostname::gethostname().to_string_lossy()),
    })
}

/// Account name for this process from the OS user database.
fn build_user() -> String {
    User::from_uid(Uid::effective())
        .ok()
        .flatten()
        .map(|user| or_unknown(&user.name))
        .unwrap_or_else(|| "unknown".to_string())
}

fn or_unknown(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        "unknown".to_string()
    } else {
        value.to_string()
    }
}

/// Writes `OUT_DIR/thirdparty_versions.rs` from the current submodule checkouts.
///
/// Call after native or Kobo artifact preparation so stamps match the pin
/// those helpers just checked out. Still call when `CADMUS_SKIP_THIRDPARTY_DEPS`
/// is set so rustc always has the generated file.
fn generate_thirdparty_versions(root: &Path) -> Result<()> {
    println!(
        "cargo:rerun-if-changed={}",
        root.join(".gitmodules").display()
    );
    for name in LIBRARY_NAMES {
        println!(
            "cargo:rerun-if-changed={}",
            root.join("thirdparty").join(name).display()
        );
        if let Some(module_head) = submodule_git_dir(root, name)
            .map(|dir| dir.join("HEAD"))
            .filter(|path| path.exists())
        {
            println!("cargo:rerun-if-changed={}", module_head.display());
        }
    }

    let versions = collect_thirdparty_versions(root);
    let entries: String = versions
        .iter()
        .map(|(name, version)| format!("    ({name:?}, {version:?}),\n"))
        .collect();
    let generated = format!(
        "/// Bundled third-party submodule versions for this build (`git describe`).\nconst BUILD_THIRDPARTY_DEPS: &[(&str, &str)] = &[\n{entries}];\n"
    );
    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    fs::write(
        Path::new(&out_dir).join("thirdparty_versions.rs"),
        generated,
    )
    .context("failed to write thirdparty_versions.rs")?;
    Ok(())
}

/// Collects the enabled Cargo feature names for this build.
fn enabled_features() -> Vec<String> {
    collect_enabled_feature_names(env::var("CARGO_CFG_FEATURE").ok().as_deref(), env::vars())
}

/// Returns `true` when the build script runs for a release profile.
fn is_release() -> bool {
    env::var("PROFILE").unwrap_or_default() == "release"
}

fn generate_cargo_features(features: &[String]) -> Result<()> {
    for feature in features {
        println!(
            "cargo:rerun-if-env-changed={}",
            cargo_feature_env_key(feature)
        );
    }

    let out_dir = env::var("OUT_DIR").context("OUT_DIR not set")?;
    let entries: String = features
        .iter()
        .map(|feature| format!("    \"{feature}\",\n"))
        .collect();
    let generated = format!(
        "/// Enabled Cargo features for this build (sorted at compile time).\nconst BUILD_FEATURES: &[&str] = &[\n{entries}];\n"
    );
    fs::write(Path::new(&out_dir).join("cargo_features.rs"), generated)
        .context("failed to write cargo_features.rs")?;
    Ok(())
}

/// Compute the Git version and PR info to embed in the build.
fn get_version_info() -> Result<(String, Option<String>)> {
    let git_version = build_deps::git::git_version(&workspace_root()?);

    if env::var("CI").is_err() {
        return Ok((git_version, None));
    }

    if !env::var("GITHUB_EVENT_NAME")
        .unwrap_or_default()
        .starts_with("pull_request")
    {
        return Ok((git_version, None));
    }

    let pr_number = env::var("PR_NUMBER").context("PR_NUMBER not set in CI environment")?;
    let pr_head_sha = env::var("PR_HEAD_SHA").context("PR_HEAD_SHA not set in CI environment")?;
    let pr_head_short = pr_head_sha.get(..7).unwrap_or(&pr_head_sha).to_string();

    Ok((
        git_version,
        Some(format!("PR #{} ({})", pr_number, pr_head_short)),
    ))
}

fn ensure_device_feature() -> Result<()> {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").context("CARGO_MANIFEST_DIR not set")?;
    let content = fs::read_to_string(Path::new(&manifest_dir).join("Cargo.toml"))
        .context("failed to read Cargo.toml for device features")?;
    build_deps::manifest::ensure_device_feature(
        &content,
        env::var("CARGO_CFG_FEATURE").ok().as_deref(),
        env::vars(),
    )
}
