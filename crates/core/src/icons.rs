//! Compile-time checked references to the bundled icons.
//!
//! Icons used to be referenced by magic strings such as `"angle-left"`, where
//! a typo only surfaced at runtime as a missing file. [`IconName`] is generated
//! by the build script with one variant per `icons/*.svg` file, so referencing
//! an icon that does not exist is a compile error and adding or removing an
//! icon file updates the enum automatically.

include!(concat!(env!("OUT_DIR"), "/icon_names.rs"));

#[cfg(test)]
mod tests {
    use super::IconName;
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn icons_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../icons")
    }

    #[test]
    fn every_icon_name_has_a_file() {
        let dir = icons_dir();

        for icon in IconName::ALL {
            let path = dir.join(format!("{}.svg", icon.file_stem()));
            assert!(path.is_file(), "missing icon file {}", path.display());
        }
    }

    #[test]
    fn icon_names_match_directory() {
        let svg_count = std::fs::read_dir(icons_dir())
            .expect("icons directory should be readable")
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "svg"))
            .count();

        assert_eq!(IconName::ALL.len(), svg_count);

        let unique: HashSet<_> = IconName::ALL.iter().map(|icon| icon.file_stem()).collect();
        assert_eq!(unique.len(), svg_count);
    }
}
