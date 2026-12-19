//! Finding installed Node.js runtimes.

use crate::exec::{executables_in, search_path};
use crate::{Sdk, exe, home_dir};
#[cfg(windows)]
use ide_core::process::host_var_os;
use ide_core::version_managers::{self, Tool};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

const VERSION_TIMEOUT: Duration = Duration::from_secs(4);

/// Runs `f` over `items` on scoped threads (version queries spawn processes).
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> Option<R> + Sync) -> Vec<R> {
    std::thread::scope(|s| {
        let handles: Vec<_> = items.iter().map(|item| s.spawn(|| f(item))).collect();
        handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
    })
}

fn dedupe_by_real_path(paths: Vec<(PathBuf, &'static str)>) -> Vec<(PathBuf, &'static str)> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|(p, _)| p.is_file() && seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())))
        .collect()
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    out.sort();
    out
}

/// Node's own version managers, by where they keep installs below the home directory.
const NODE_MANAGERS: &[(&str, &str)] =
    &[(".nvm/versions/node", "nvm"), (".volta/tools/image/node", "volta"), (".local/share/fnm/node-versions", "fnm")];

/// Where a Node on the search path comes from: its version manager, "system" for one
/// of the system's own bin directories, "path" for anything else the user put on `PATH`.
pub(crate) fn node_source(path: &Path, home: Option<&Path>) -> &'static str {
    let managed = home.and_then(|home| {
        NODE_MANAGERS.iter().find(|(dir, _)| path.starts_with(home.join(dir))).map(|(_, manager)| *manager)
    });
    managed.or_else(|| version_managers::manager_of(path)).unwrap_or_else(|| {
        if path.parent().is_some_and(ide_core::tool_path::is_system_dir) { "system" } else { "path" }
    })
}

/// Installed Node SDKs, optionally including directories from a child's PATH.
pub fn detect_node(child_path: Option<&OsStr>) -> Vec<Sdk> {
    let mut found: Vec<(PathBuf, &'static str)> = Vec::new();
    #[cfg(windows)]
    let nvm = {
        let home = host_var_os("NVM_HOME").map(PathBuf::from);
        let link = host_var_os("NVM_SYMLINK").map(PathBuf::from);
        let appdata = host_var_os("APPDATA").map(PathBuf::from);
        nvm_windows_nodes(home.as_deref(), link.as_deref(), appdata.as_deref())
    };
    // Every Node on the search path, not only the first one `which` finds: an SSH
    // session's minimal PATH puts /usr/bin ahead of the user's own ~/.local/bin, so
    // /usr/bin/node would be the only install listed (#440).
    let search = search_path();
    let dirs = child_path.into_iter().flat_map(std::env::split_paths).chain(std::env::split_paths(&search));
    for p in executables_in("node", dirs.filter(|dir| dir.is_absolute())) {
        // A mise / asdf shim picks the version by directory: its installs are listed instead.
        if version_managers::is_shim(&p) {
            continue;
        }
        #[cfg(windows)]
        if let Ok(real) = dunce::canonicalize(&p)
            && nvm.iter().any(|node| dunce::canonicalize(node).is_ok_and(|node| node == real))
        {
            found.push((real, "nvm"));
            continue;
        }
        let source = node_source(&p, home_dir().as_deref());
        found.push((p, source));
    }
    if let Some(home) = home_dir() {
        for v in subdirs(&home.join(".nvm/versions/node")).into_iter().rev() {
            found.push((v.join("bin").join(exe("node")), "nvm"));
        }
        for v in subdirs(&home.join(".volta/tools/image/node")).into_iter().rev() {
            found.push((v.join("bin").join(exe("node")), "volta"));
        }
        for v in subdirs(&home.join(".local/share/fnm/node-versions")).into_iter().rev() {
            found.push((v.join("installation/bin").join(exe("node")), "fnm"));
        }
    }
    for (v, manager) in version_managers::installs(Tool::Node).into_iter().rev() {
        found.push((v.join("bin").join(exe("node")), manager));
    }
    #[cfg(windows)]
    found.extend(nvm.into_iter().map(|p| (p, "nvm")));
    let found = dedupe_by_real_path(found);
    par_map(&found, |(path, source)| {
        let version = node_version(path, None, &[])?;
        Some(Sdk {
            path: path.clone().into(),
            name: format!("Node.js {version}"),
            version: Some(version),
            source: (*source).to_owned(),
            home: path
                .parent()
                .and_then(|bin| if cfg!(windows) && *source == "nvm" { Some(bin) } else { bin.parent() })
                .map(Into::into),
            extra: None,
        })
    })
}

/// Queries a resolved Node executable with the same timeout as SDK discovery.
pub fn node_version(program: &Path, cwd: Option<&Path>, env: &[(String, String)]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command.args(["--version"]).envs(env.iter().map(|(key, value)| {
        (if cfg!(windows) && key.eq_ignore_ascii_case("PATH") { "PATH" } else { key.as_str() }, value)
    }));
    crate::exec::query_command(command, VERSION_TIMEOUT).map(|version| version.trim_start_matches('v').to_owned())
}

#[cfg(any(windows, test))]
pub(crate) fn nvm_windows_nodes(home: Option<&Path>, link: Option<&Path>, appdata: Option<&Path>) -> Vec<PathBuf> {
    let default_home = appdata.map(|dir| dir.join("nvm"));
    let active_root = link
        .and_then(|link| dunce::canonicalize(link).ok())
        .filter(|real| real.file_name().and_then(OsStr::to_str).is_some_and(is_nvm_version));
    let mut roots = [home, default_home.as_deref(), active_root.as_deref().and_then(Path::parent)]
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect::<Vec<_>>();
    let settings_roots = roots.iter().map(PathBuf::as_path).chain(link).chain(link.and_then(Path::parent));
    let configured = settings_roots
        .filter_map(|dir| {
            let settings = std::fs::read_to_string(dir.join("settings.txt")).ok()?;
            settings.trim_start_matches('\u{feff}').lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                (key.trim().eq_ignore_ascii_case("root") && !value.trim().is_empty())
                    .then(|| PathBuf::from(value.trim()))
            })
        })
        .collect::<Vec<_>>();
    roots.extend(configured);
    let mut seen = HashSet::new();
    roots
        .into_iter()
        .filter(|root| root.is_absolute() && seen.insert(root.clone()))
        .flat_map(|root| subdirs(&root))
        .filter(|dir| dir.file_name().and_then(OsStr::to_str).is_some_and(is_nvm_version))
        .map(|dir| dir.join("node.exe"))
        .filter(|program| program.is_file())
        .collect()
}

#[cfg(any(windows, test))]
fn is_nvm_version(name: &str) -> bool {
    name.strip_prefix('v').is_some_and(|version| {
        let mut parts = version.split('.');
        (0..3).all(|_| {
            parts.next().is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        }) && parts.next().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reporter of #440 has Node 26 in `~/.local/bin` and an 18 in `/usr/bin`; an SSH
    /// exec channel's PATH puts `/usr/bin` first, so only the system's Node was listed.
    #[test]
    fn node_lists_every_install_on_the_search_path_not_only_the_first() {
        let tmp = tempfile::tempdir().unwrap();
        let (system, user) = (tmp.path().join("usr-bin"), tmp.path().join("local-bin"));
        for dir in [&system, &user] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join(exe("node")), "").unwrap();
        }
        let found = executables_in("node", [system.clone(), user.clone()].into_iter());
        assert_eq!(found, [system.join(exe("node")), user.join(exe("node"))]);
        // A directory without the executable contributes nothing.
        let found = executables_in("node", [tmp.path().join("empty"), user.clone()].into_iter());
        assert_eq!(found, [user.join(exe("node"))]);
    }

    #[test]
    fn node_on_the_search_path_keeps_its_version_manager_as_source() {
        let home = Path::new("/home/me");
        let source = |p: &str| node_source(Path::new(p), Some(home));
        assert_eq!(source("/home/me/.nvm/versions/node/v24.0.0/bin/node"), "nvm");
        assert_eq!(source("/home/me/.volta/tools/image/node/24.0.0/bin/node"), "volta");
        assert_eq!(source("/home/me/.local/share/fnm/node-versions/v24/installation/bin/node"), "fnm");
        assert_eq!(source("/home/me/.local/bin/node"), "path");
        assert_eq!(source("/usr/bin/node"), "system");
    }

    #[test]
    fn nvm_windows_discovers_inactive_versions_in_the_configured_root() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("nvm home");
        let root = tmp.path().join("Node Versions");
        let symlink_location = tmp.path().join("nodejs");
        for version in [home.join("v16.20.2"), root.join("v20.18.2"), root.join("v22.20.0"), root.join("not-a-version")]
        {
            std::fs::create_dir_all(&version).unwrap();
            std::fs::write(version.join("node.exe"), "").unwrap();
        }
        std::fs::create_dir(root.join("v24.1.0")).unwrap();
        std::fs::create_dir(&symlink_location).unwrap();
        let settings = format!("\u{feff}path: {}\r\nroot: {}\r\n", symlink_location.display(), root.display());
        std::fs::write(home.join("settings.txt"), &settings).unwrap();
        std::fs::write(symlink_location.join("settings.txt"), &settings).unwrap();
        let found = nvm_windows_nodes(Some(&home), Some(&symlink_location), None);
        assert_eq!(
            found,
            [home.join("v16.20.2/node.exe"), root.join("v20.18.2/node.exe"), root.join("v22.20.0/node.exe")]
        );
        let found = nvm_windows_nodes(None, Some(&symlink_location), None);
        assert_eq!(found, [root.join("v20.18.2/node.exe"), root.join("v22.20.0/node.exe")]);
    }

    #[cfg(unix)]
    #[test]
    fn nvm_windows_finds_other_versions_from_the_active_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap().join("nvm");
        let link = tmp.path().join("nodejs");
        for version in ["v16.20.2", "v22.20.0"] {
            std::fs::create_dir_all(root.join(version)).unwrap();
            std::fs::write(root.join(version).join("node.exe"), "").unwrap();
        }
        std::os::unix::fs::symlink(root.join("v16.20.2"), &link).unwrap();
        assert_eq!(
            nvm_windows_nodes(None, Some(&link), None),
            [root.join("v16.20.2/node.exe"), root.join("v22.20.0/node.exe")]
        );
    }
}
