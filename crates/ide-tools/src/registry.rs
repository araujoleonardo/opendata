//! The installable tools, keyed by the server `name` used in `languages/*.toml`.

use crate::platform::{Arch, AssetRule, Os, any_arch, rule};
use serde::Serialize;
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ToolKind {
    LanguageServer,
    Debugger,
    /// Loaded into another tool's process.
    Plugin,
    Formatter,
    /// A command the IDE itself runs.
    Cli,
}

/// Where release archives come from.
#[derive(Clone, Copy, Debug)]
pub enum ReleaseSource {
    /// One pinned archive, verified against its SHA-256 before extraction.
    Fixed { version: &'static str, url: &'static str, sha256: &'static str },
    /// Latest GitHub release of `owner/repo`; assets plus links in the release notes.
    GitHub { repo: &'static str },
    /// Assets from a specific GitHub release tag.
    GitHubTag { repo: &'static str, tag: &'static str },
    /// `api.releases.hashicorp.com` product.
    HashiCorp { product: &'static str },
    /// Latest Eclipse JDT LS milestone tarball from download.eclipse.org.
    EclipseJdtls,
    /// Latest version of a VS Code extension (`.vsix`) on open-vsx.org.
    OpenVsx { namespace: &'static str, extension: &'static str },
    /// Latest release of a Maven Central artifact (the `.jar` itself).
    MavenCentral { group: &'static str, artifact: &'static str },
}

#[derive(Clone, Copy, Debug)]
pub enum Method {
    /// An app-owned plugin jar, materialized without a network download.
    Bundled { filename: &'static str, version: &'static str, bytes: &'static [u8] },
    /// `rustup component add <component>`.
    Rustup { component: &'static str },
    /// npm / pnpm packages installed into `<tools>/node_modules`; the first is the primary one.
    Npm { packages: &'static [&'static str] },
    /// `go install <module>` with `GOBIN=<tools>/<name>/bin`.
    Go { module: &'static str },
    /// A private virtualenv at `<tools>/<name>/venv` (uv when available).
    PipVenv { package: &'static str },
    /// `python3 -m pip install --user <package>`; detected by importing `module`.
    PipUser { package: &'static str, module: &'static str },
    /// A pure-Python package unpacked into `<tools>/<name>/lib` (`pip install --target`,
    /// universal wheel), put on `PYTHONPATH` of whichever interpreter runs it.
    PipTarget { package: &'static str, module: &'static str },
    /// `gem install` into `<tools>/<name>/gems`, launched through `GEM_HOME` wrappers in `bin/`.
    Gem { gem: &'static str },
    /// `gem install <gem>` into the active Ruby.
    GemActive { gem: &'static str },
    /// `dotnet tool install --tool-path <tools>/<name>/tool <package>`.
    DotnetTool { package: &'static str, prerelease: bool, min_sdk: u32 },
    /// Platform archive download into `<tools>/<name>/`.
    Release { source: ReleaseSource, assets: &'static [AssetRule], locate: &'static [&'static str] },
}

impl Method {
    pub fn label(&self) -> &'static str {
        match self {
            Method::Bundled { .. } => "Bundled",
            Method::Rustup { .. } => "rustup",
            Method::Npm { .. } => "npm",
            Method::Go { .. } => "go install",
            Method::Gem { .. } => "gem",
            Method::GemActive { .. } => "gem (project Ruby)",
            Method::DotnetTool { .. } => "dotnet tool",
            Method::PipVenv { .. } => "pip (virtualenv)",
            Method::PipUser { .. } => "pip --user",
            Method::PipTarget { .. } => "pip (private copy)",
            Method::Release { source: ReleaseSource::HashiCorp { .. }, .. } => "HashiCorp release",
            Method::Release { source: ReleaseSource::EclipseJdtls, .. } => "Eclipse download",
            Method::Release { source: ReleaseSource::OpenVsx { .. }, .. } => "Open VSX",
            Method::Release { source: ReleaseSource::MavenCentral { .. }, .. } => "Maven Central",
            Method::Release { source: ReleaseSource::Fixed { .. }, .. } => "Verified download",
            Method::Release { .. } => "GitHub release",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ToolSpec {
    pub name: &'static str,
    pub display: &'static str,
    pub kind: ToolKind,
    /// Executables provided; the first is the one launched by the IDE.
    pub commands: &'static [&'static str],
    pub method: Method,
    /// Used when the primary installer is unavailable.
    pub fallback: Option<Method>,
    /// Version query: a command (looked up next to the main binary first) and its args.
    pub version: Option<(&'static str, &'static [&'static str])>,
    pub homepage: &'static str,
    /// Runtimes the tool runs on, found on `PATH`: command and why it is needed.
    pub needs: &'static [(&'static str, &'static str)],
}

impl ToolSpec {
    pub fn asset_rules(&self) -> &'static [AssetRule] {
        match self.method {
            Method::Release { assets, .. } => assets,
            _ => &[],
        }
    }
}

use Arch::{Arm64, X64};
use Os::{Linux, Mac, Windows};
use ToolKind::{Cli, Formatter, LanguageServer};

const V: Option<(&str, &[&str])> = None;
const NODE: &[(&str, &str)] = &[("node", "Node.js is required (https://nodejs.org)")];
const fn ver(cmd: &'static str) -> Option<(&'static str, &'static [&'static str])> {
    Some((cmd, &["--version"]))
}

pub static TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "postgres-language-server",
        display: "Postgres Language Server",
        kind: LanguageServer,
        commands: &["postgres-language-server"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "supabase-community/postgres-language-server" },
            assets: &[
                rule(Mac, Arm64, "postgres-language-server_aarch64-apple-darwin"),
                rule(Mac, X64, "postgres-language-server_x86_64-apple-darwin"),
                rule(Linux, Arm64, "postgres-language-server_aarch64-unknown-linux-gnu"),
                rule(Linux, X64, "postgres-language-server_x86_64-unknown-linux-gnu"),
                rule(Windows, Arm64, "postgres-language-server_aarch64-pc-windows-msvc.exe"),
                rule(Windows, X64, "postgres-language-server_x86_64-pc-windows-msvc.exe"),
            ],
            locate: &["postgres-language-server"],
        },
        fallback: None,
        version: ver("postgres-language-server"),
        homepage: "https://pg-language-server.com",
        needs: &[],
    },
    ToolSpec {
        name: "sqls",
        display: "sqls (MySQL / PostgreSQL / SQLite)",
        kind: LanguageServer,
        commands: &["sqls"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "sqls-server/sqls" },
            assets: &[
                any_arch(Mac, "sqls-darwin-*.zip"),
                any_arch(Linux, "sqls-linux-*.zip"),
                any_arch(Windows, "sqls-windows-*.zip"),
            ],
            locate: &["sqls"],
        },
        fallback: Some(Method::Go { module: "github.com/sqls-server/sqls@latest" }),
        version: Some(("sqls", &["--version"])),
        homepage: "https://github.com/sqls-server/sqls",
        needs: &[],
    },
    ToolSpec {
        name: "sqruff",
        display: "sqruff (SQL Linter & Formatter)",
        kind: LanguageServer,
        commands: &["sqruff"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "quarylabs/sqruff" },
            assets: &[
                rule(Mac, Arm64, "sqruff-darwin-aarch64.tar.gz"),
                rule(Mac, X64, "sqruff-darwin-x86_64.tar.gz"),
                rule(Linux, Arm64, "sqruff-linux-aarch64-musl.tar.gz"),
                rule(Linux, X64, "sqruff-linux-x86_64-musl.tar.gz"),
                rule(Windows, X64, "sqruff-windows-x86_64.zip"),
            ],
            locate: &["sqruff"],
        },
        fallback: None,
        version: ver("sqruff"),
        homepage: "https://github.com/quarylabs/sqruff",
        needs: &[],
    },
    ToolSpec {
        name: "vscode-json-language-server",
        display: "JSON Language Server",
        kind: LanguageServer,
        commands: &["vscode-json-language-server"],
        method: Method::Npm { packages: &["vscode-langservers-extracted"] },
        fallback: None,
        version: V,
        homepage: "https://github.com/hrsh7th/vscode-langservers-extracted",
        needs: &[],
    },
    ToolSpec {
        name: "yaml-language-server",
        display: "YAML Language Server",
        kind: LanguageServer,
        commands: &["yaml-language-server"],
        method: Method::Npm { packages: &["yaml-language-server"] },
        fallback: None,
        version: V,
        homepage: "https://github.com/redhat-developer/yaml-language-server",
        needs: &[],
    },
    ToolSpec {
        name: "taplo",
        display: "Taplo (TOML)",
        kind: LanguageServer,
        commands: &["taplo"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "tamasfe/taplo" },
            assets: &[
                rule(Mac, Arm64, "taplo-darwin-aarch64.gz"),
                rule(Mac, X64, "taplo-darwin-x86_64.gz"),
                rule(Linux, X64, "taplo-linux-x86_64.gz"),
                rule(Linux, Arm64, "taplo-linux-aarch64.gz"),
                rule(Windows, X64, "taplo-windows-x86_64.zip"),
                rule(Windows, Arm64, "taplo-windows-aarch64.zip"),
            ],
            locate: &["taplo"],
        },
        fallback: None,
        version: ver("taplo"),
        homepage: "https://taplo.tamasfe.dev",
        needs: &[],
    },
    ToolSpec {
        name: "lemminx",
        display: "LemMinX (XML)",
        kind: LanguageServer,
        commands: &["lemminx"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "redhat-developer/vscode-xml" },
            assets: &[
                rule(Mac, Arm64, "lemminx-osx-aarch_64.zip"),
                rule(Mac, X64, "lemminx-osx-x86_64.zip"),
                rule(Linux, X64, "lemminx-linux-x86_64.zip"),
                rule(Linux, Arm64, "lemminx-linux-aarch64.zip"),
                rule(Windows, X64, "lemminx-win32.zip"),
            ],
            locate: &["lemminx-*"],
        },
        fallback: None,
        version: V,
        homepage: "https://github.com/eclipse/lemminx",
        needs: &[],
    },
    ToolSpec {
        name: "marksman",
        display: "Marksman (Markdown)",
        kind: LanguageServer,
        commands: &["marksman"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "artempyanykh/marksman" },
            assets: &[
                any_arch(Mac, "marksman-macos"),
                rule(Linux, X64, "marksman-linux-x64"),
                rule(Linux, Arm64, "marksman-linux-arm64"),
                rule(Windows, X64, "marksman.exe"),
            ],
            locate: &["marksman"],
        },
        fallback: None,
        version: ver("marksman"),
        homepage: "https://github.com/artempyanykh/marksman",
        needs: &[],
    },
    ToolSpec {
        name: "bash-language-server",
        display: "Bash Language Server",
        kind: LanguageServer,
        commands: &["bash-language-server"],
        method: Method::Npm { packages: &["bash-language-server"] },
        fallback: None,
        version: ver("bash-language-server"),
        homepage: "https://github.com/bash-lsp/bash-language-server",
        needs: &[],
    },
    ToolSpec {
        name: "prettier",
        display: "Prettier",
        kind: Formatter,
        commands: &["prettier"],
        method: Method::Npm { packages: &["prettier"] },
        fallback: None,
        version: ver("prettier"),
        needs: NODE,
        homepage: "https://prettier.io",
    },
    ToolSpec {
        name: "gh",
        display: "GitHub CLI",
        kind: Cli,
        commands: &["gh"],
        method: Method::Release {
            source: ReleaseSource::GitHub { repo: "cli/cli" },
            assets: &[
                rule(Mac, Arm64, "gh_*_macOS_arm64.zip"),
                rule(Mac, X64, "gh_*_macOS_amd64.zip"),
                rule(Linux, Arm64, "gh_*_linux_arm64.tar.gz"),
                rule(Linux, X64, "gh_*_linux_amd64.tar.gz"),
                rule(Windows, Arm64, "gh_*_windows_arm64.zip"),
                rule(Windows, X64, "gh_*_windows_amd64.zip"),
            ],
            locate: &["gh"],
        },
        fallback: None,
        version: ver("gh"),
        needs: &[],
        homepage: "https://cli.github.com",
    },
];

/// Plugin tools and the tool that loads them.
pub const PLUGIN_HOSTS: &[(&str, &str)] = &[];

/// Command-line tools the IDE runs on one language's files or programs, listed with that language.
pub const LANGUAGE_CLIS: &[(&str, &str)] = &[];

pub fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        let mut names: Vec<_> = TOOLS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        let len = names.len();
        names.dedup();
        assert_eq!(names.len(), len);
    }

    #[test]
    fn registry_names_match_language_configs() {
        let langs = ide_language::LanguageRegistry::load(None).unwrap().all();
        let mut known = std::collections::HashSet::new();
        for l in &langs {
            for s in &l.language_servers {
                known.insert((s.name.clone(), s.command.clone()));
            }
            if let Some(d) = &l.debugger {
                known.insert((d.adapter.clone(), d.command.clone()));
            }
        }
        for t in TOOLS.iter().filter(|t| !matches!(t.kind, ToolKind::Plugin | Formatter | Cli)) {
            assert!(
                known.contains(&(t.name.to_string(), t.commands[0].to_string())),
                "{} / {} is not referenced by languages/*.toml",
                t.name,
                t.commands[0]
            );
        }
    }

    #[test]
    fn every_release_tool_covers_mac_linux_windows() {
        for t in TOOLS {
            if let Method::Release { assets, .. } = t.method {
                for os in [Mac, Linux, Windows] {
                    assert!(assets.iter().any(|r| r.os == os), "{} has no {os:?} asset", t.name);
                }
            }
        }
    }

    #[test]
    fn gh_picks_the_platform_archive_and_locates_its_binary() {
        use crate::platform::{Platform, select_asset};
        let names = [
            "gh_2.106.0_checksums.txt",
            "gh_2.106.0_linux_386.deb",
            "gh_2.106.0_linux_386.tar.gz",
            "gh_2.106.0_linux_amd64.deb",
            "gh_2.106.0_linux_amd64.rpm",
            "gh_2.106.0_linux_amd64.tar.gz",
            "gh_2.106.0_linux_arm64.deb",
            "gh_2.106.0_linux_arm64.tar.gz",
            "gh_2.106.0_linux_armv6.tar.gz",
            "gh_2.106.0_macOS_amd64.zip",
            "gh_2.106.0_macOS_arm64.zip",
            "gh_2.106.0_macOS_universal.pkg",
            "gh_2.106.0_windows_386.zip",
            "gh_2.106.0_windows_amd64.msi",
            "gh_2.106.0_windows_amd64.zip",
            "gh_2.106.0_windows_arm64.msi",
            "gh_2.106.0_windows_arm64.zip",
        ];
        let spec = find("gh").unwrap();
        assert_eq!(spec.kind, Cli);
        let rules = spec.asset_rules();
        for (os, arch, expected) in [
            (Mac, Arm64, "gh_2.106.0_macOS_arm64.zip"),
            (Mac, X64, "gh_2.106.0_macOS_amd64.zip"),
            (Linux, Arm64, "gh_2.106.0_linux_arm64.tar.gz"),
            (Linux, X64, "gh_2.106.0_linux_amd64.tar.gz"),
            (Windows, Arm64, "gh_2.106.0_windows_arm64.zip"),
            (Windows, X64, "gh_2.106.0_windows_amd64.zip"),
        ] {
            assert_eq!(select_asset(&names, rules, Platform { os, arch }), Some(expected));
        }

        let Method::Release { locate, .. } = &spec.method else { unreachable!() };
        let tmp = tempfile::tempdir().unwrap();
        let unix_bin = tmp.path().join("gh_2.106.0_macOS_arm64/bin/gh");
        std::fs::create_dir_all(unix_bin.parent().unwrap()).unwrap();
        std::fs::write(&unix_bin, "").unwrap();
        let unix_names: Vec<String> = locate.iter().map(|n| (*n).to_owned()).collect();
        assert_eq!(crate::archive::locate(tmp.path(), &unix_names), Some(unix_bin));

        let win_dir = tempfile::tempdir().unwrap();
        let win_bin = win_dir.path().join("bin/gh.exe");
        std::fs::create_dir_all(win_bin.parent().unwrap()).unwrap();
        std::fs::write(&win_bin, "").unwrap();
        let win_names: Vec<String> = locate.iter().map(|n| format!("{n}.exe")).collect();
        assert_eq!(crate::archive::locate(win_dir.path(), &win_names), Some(win_bin));
    }

    #[test]
    fn sql_release_tools_pick_platform_assets() {
        use crate::platform::{Platform, select_asset};
        let pgls = find("postgres-language-server").unwrap();
        let pgls_names = [
            "pgls.js",
            "pgls.wasm",
            "postgres-language-server_aarch64-apple-darwin",
            "postgres-language-server_x86_64-apple-darwin",
            "postgres-language-server_aarch64-unknown-linux-gnu",
            "postgres-language-server_x86_64-unknown-linux-gnu",
            "postgres-language-server_aarch64-pc-windows-msvc.exe",
            "postgres-language-server_x86_64-pc-windows-msvc.exe",
        ];
        for (os, arch, expected) in [
            (Mac, Arm64, "postgres-language-server_aarch64-apple-darwin"),
            (Mac, X64, "postgres-language-server_x86_64-apple-darwin"),
            (Linux, Arm64, "postgres-language-server_aarch64-unknown-linux-gnu"),
            (Linux, X64, "postgres-language-server_x86_64-unknown-linux-gnu"),
            (Windows, Arm64, "postgres-language-server_aarch64-pc-windows-msvc.exe"),
            (Windows, X64, "postgres-language-server_x86_64-pc-windows-msvc.exe"),
        ] {
            assert_eq!(select_asset(&pgls_names, pgls.asset_rules(), Platform { os, arch }), Some(expected));
        }

        let sqruff = find("sqruff").unwrap();
        let sqruff_names = [
            "sqruff-darwin-aarch64.tar.gz",
            "sqruff-darwin-aarch64.tar.gz.sha256",
            "sqruff-darwin-x86_64.tar.gz",
            "sqruff-linux-aarch64-musl.tar.gz",
            "sqruff-linux-x86_64-musl.tar.gz",
            "sqruff-windows-x86_64.zip",
            "sqruff.vsix",
        ];
        for (os, arch, expected) in [
            (Mac, Arm64, "sqruff-darwin-aarch64.tar.gz"),
            (Mac, X64, "sqruff-darwin-x86_64.tar.gz"),
            (Linux, Arm64, "sqruff-linux-aarch64-musl.tar.gz"),
            (Linux, X64, "sqruff-linux-x86_64-musl.tar.gz"),
            (Windows, X64, "sqruff-windows-x86_64.zip"),
        ] {
            assert_eq!(select_asset(&sqruff_names, sqruff.asset_rules(), Platform { os, arch }), Some(expected));
        }

        let sqls = find("sqls").unwrap();
        let sqls_names = ["sqls-darwin-0.2.48.zip", "sqls-linux-0.2.48.zip", "sqls-windows-0.2.48.zip"];
        for (os, arch, expected) in [
            (Mac, Arm64, "sqls-darwin-0.2.48.zip"),
            (Mac, X64, "sqls-darwin-0.2.48.zip"),
            (Linux, Arm64, "sqls-linux-0.2.48.zip"),
            (Linux, X64, "sqls-linux-0.2.48.zip"),
            (Windows, X64, "sqls-windows-0.2.48.zip"),
        ] {
            assert_eq!(select_asset(&sqls_names, sqls.asset_rules(), Platform { os, arch }), Some(expected));
        }
    }
}
