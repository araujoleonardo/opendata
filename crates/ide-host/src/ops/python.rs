use crate::project::Project;
use ide_workspace::roots::{RootKind, SourceFolder};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The project's import roots, put on `PYTHONPATH` by runs, debug sessions and consoles.
pub(super) fn paths(project: &Project) -> Vec<PathBuf> {
    import_roots(&project.root, project.content_roots(), &project.roots().roots)
}

/// `root`, the content roots, then the Source and Test roots. A detected root that is itself a
/// package (it holds `__init__.py`, like an Odoo addon or its `tests` folder) is left out:
/// importing from it would give its modules a second top-level name, and a project with
/// thousands of them made `PYTHONPATH` longer than a process environment can hold (#7083).
/// Folders the user marked always count.
fn import_roots(root: &Path, content_roots: Vec<PathBuf>, roots: &[SourceFolder]) -> Vec<PathBuf> {
    let mut paths = vec![root.to_path_buf()];
    paths.extend(content_roots);
    let mut seen: HashSet<PathBuf> = paths.iter().cloned().collect();
    for folder in roots {
        if !matches!(folder.kind, RootKind::Source | RootKind::Test) {
            continue;
        }
        let path = root.join(&folder.path);
        if folder.detected_from.is_some() && path.join("__init__.py").is_file() {
            continue;
        }
        if seen.insert(path.clone()) {
            paths.push(path);
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    #[test]
    fn detected_package_folders_are_not_import_roots() {
        use ide_workspace::roots::{RootKind, SourceFolder};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for file in ["src/pkg/__init__.py", "addon/__init__.py", "addon/tests/__init__.py", "marked/__init__.py"] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        std::fs::create_dir_all(root.join("tests")).unwrap();
        let folder = |path: &str, kind, detected: bool| SourceFolder {
            path: path.into(),
            kind,
            detected_from: detected.then(|| "pyproject.toml".into()),
        };
        let roots = [
            folder("src", RootKind::Source, true),
            folder("tests", RootKind::Test, true),
            folder("addon", RootKind::Source, true),
            folder("addon/tests", RootKind::Test, true),
            folder("marked", RootKind::Source, false),
            folder("build", RootKind::Excluded, true),
            folder("src", RootKind::Source, true),
        ];
        assert_eq!(
            super::import_roots(root, vec![], &roots),
            [root.to_path_buf(), root.join("src"), root.join("tests"), root.join("marked")],
            "detected packages are left out, a folder the user marked stays, no duplicates"
        );
    }
}
