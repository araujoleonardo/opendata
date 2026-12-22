//! Runtime discovery for Node.js and Java/JDKs (plus JDBC bridge extraction).

mod discover;
mod exec;
pub mod java;

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};

pub use discover::{detect_node, node_version};

/// One installed interpreter / toolchain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Sdk {
    /// Executable (`node`) or directory that the setting stores.
    pub path: ide_core::IpcPath,
    /// Display name, e.g. `Node.js 22.1.0`.
    pub name: String,
    pub version: Option<String>,
    /// Where it was found: `nvm` | `volta` | `fnm` | `mise` | `asdf` | `system` | `path` …
    pub source: String,
    /// Environment / toolchain root.
    pub home: Option<ide_core::IpcPath>,
    /// Optional extra path.
    pub extra: Option<ide_core::IpcPath>,
}

pub(crate) fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() }
}

/// `path` with symlinks resolved, except that a Windows mapped drive letter is kept when the
/// target stays inside that drive: canonicalizing gives `\\?\UNC\server\share\…` or another drive.
pub(crate) fn launch_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = dunce::canonicalize(path)?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let drive = |p: &Path| match p.components().next() {
            Some(Component::Prefix(x)) => match x.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(d.to_ascii_uppercase()),
                _ => None,
            },
            _ => None,
        };
        if let Some(d) = drive(path)
            && drive(&real) != Some(d)
        {
            let root = PathBuf::from(format!("{}:\\", char::from(d)));
            if let Ok(mapped) = dunce::canonicalize(&root)
                && let Ok(relative) = real.strip_prefix(mapped)
            {
                return Ok(root.join(relative));
            }
        }
    }
    Ok(real)
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}
