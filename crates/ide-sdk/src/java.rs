//! Installed JDKs and JDBC bridge extraction.

use crate::home_dir;
use ide_language::LanguageServerConfig;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A JDK home and its feature version (8, 11, 17, 21…).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jdk {
    pub major: u32,
    pub home: PathBuf,
}

/// `JAVA_VERSION="21.0.3"` (or `"1.8.0_372"`) from a JDK's `release` file.
pub fn parse_release(release: &str) -> Option<u32> {
    let line = release.lines().find_map(|l| l.trim().strip_prefix("JAVA_VERSION="))?;
    parse_version(line)
}

/// The feature version of `21.0.3` or `1.8.0_372` (quotes and spaces allowed).
fn parse_version(version: &str) -> Option<u32> {
    let v = version.trim().trim_matches('"');
    let mut parts = v.split(['.', '_', '-', '+']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 { parts.next()?.parse().ok() } else { Some(first) }
}

/// The JDK at `home` (or a macOS bundle), if it has a `release` file and `bin/java`.
pub fn jdk_at(home: &Path) -> Option<Jdk> {
    let bundle_home = home.join("Contents/Home");
    let home = if bundle_home.is_dir() { bundle_home.as_path() } else { home };
    if !home.join("bin").join(crate::exe("java")).is_file() {
        return None;
    }
    let major = std::fs::read_to_string(home.join("release")).ok().and_then(|release| parse_release(&release))?;
    Some(Jdk { major, home: crate::launch_path(home).unwrap_or_else(|_| home.to_path_buf()) })
}

/// The JDK at `path`, or in its only subfolder: a folder chosen one level above the JDK home
/// (vfox's `v-21.0.2/` holding `java-21.0.2/`, an archive unpacked into a folder of its own).
pub fn jdk_at_or_inside(path: &Path) -> Option<Jdk> {
    jdk_at(path).or_else(|| {
        let mut dirs = std::fs::read_dir(path).ok()?.flatten().filter(|e| e.path().is_dir());
        let only = dirs.next()?;
        if dirs.next().is_some() {
            return None;
        }
        jdk_at(&only.path())
    })
}

/// vfox's Java installs: `<home>/cache/java/v-<version>/<name>-<version>`, with `<home>` from
/// `VFOX_HOME`, else `~/.vfox` (`~/.version-fox` in older releases).
fn vfox_jdk_homes(env: &dyn Fn(&str) -> Option<std::ffi::OsString>, home: Option<&Path>) -> Vec<PathBuf> {
    let vfox_homes: Vec<PathBuf> = match env("VFOX_HOME") {
        Some(dir) => vec![PathBuf::from(dir)],
        None => home.map(|h| vec![h.join(".vfox"), h.join(".version-fox")]).unwrap_or_default(),
    };
    let mut out = Vec::new();
    for versions in vfox_homes.iter().map(|h| h.join("cache/java")) {
        let Ok(entries) = std::fs::read_dir(&versions) else { continue };
        let mut versions: Vec<PathBuf> =
            entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("v-")).map(|e| e.path()).collect();
        versions.sort();
        for version in versions {
            let Ok(inner) = std::fs::read_dir(&version) else { continue };
            for dir in inner.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
                out.extend([dir.join("Contents/Home"), dir]);
            }
        }
    }
    out
}

struct JavaProbe {
    modified: std::time::SystemTime,
    len: u64,
    permissions: std::fs::Permissions,
    at: Instant,
    runnable: bool,
}

static JAVA_PROBES: Mutex<BTreeMap<PathBuf, JavaProbe>> = Mutex::new(BTreeMap::new());

/// How long `java -version` may take before the JDK counts as unable to run.
const JAVA_PROBE_TIMEOUT: Duration = if cfg!(test) { Duration::from_secs(8) } else { Duration::from_secs(30) };

/// Metadata can describe a JDK built for another architecture. Probe the executable
/// with a short cache shared by runtime selection.
fn java_runs(java: &Path) -> bool {
    let Ok(metadata) = java.metadata() else { return false };
    let Ok(modified) = metadata.modified() else { return false };
    {
        let probes = JAVA_PROBES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(probe) = probes.get(java)
            && probe.modified == modified
            && probe.len == metadata.len()
            && probe.permissions == metadata.permissions()
            && (probe.runnable || probe.at.elapsed() < RESCAN_AFTER)
        {
            return probe.runnable;
        }
    }
    let runnable = crate::exec::query(java, &["-version"], JAVA_PROBE_TIMEOUT).is_some();
    JAVA_PROBES.lock().unwrap_or_else(|e| e.into_inner()).insert(
        java.to_path_buf(),
        JavaProbe { modified, len: metadata.len(), permissions: metadata.permissions(), at: Instant::now(), runnable },
    );
    runnable
}

/// First runnable Java installation in discovery order, including standalone JREs.
pub fn java_runtime(jdks: &[Jdk], min_java: u32) -> Option<&Jdk> {
    jdks.iter().find(|j| j.major >= min_java && java_runs(&java_executable(&j.home)))
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    out.sort();
    out
}

fn jdk_homes(root: &Path) -> impl Iterator<Item = PathBuf> {
    children(root)
        .into_iter()
        .flat_map(|dir| [dir.join("Contents/Home"), dir.join("libexec/openjdk.jdk/Contents/Home"), dir])
}

/// Vendor directories JDK installers use on Windows, under `Program Files`
/// and (per-user installs) `%LOCALAPPDATA%\Programs`.
const WINDOWS_VENDORS: &[&str] =
    &["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "Amazon Corretto", "BellSoft", "Semeru", "OpenJDK"];

/// Folders the IDE downloads JDKs into ([`add_jdk_root`]).
static EXTRA_ROOTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Scans the JDKs in `dir` (one per subfolder) too, e.g. where Download JDK puts them.
pub fn add_jdk_root(dir: &Path) {
    let mut roots = EXTRA_ROOTS.lock().unwrap_or_else(|e| e.into_inner());
    if !roots.iter().any(|r| r == dir) {
        roots.push(dir.to_path_buf());
    }
}

/// JDK homes added by hand (Settings › SDKs › Add JDK from Disk…).
static ADDED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Sets the JDK homes added by hand; the next scan lists them (a change drops the cached scan).
pub fn set_added_jdks(homes: impl IntoIterator<Item = PathBuf>) {
    let homes: Vec<PathBuf> = homes.into_iter().filter(|h| !h.as_os_str().is_empty()).collect();
    let mut added = ADDED.lock().unwrap_or_else(|e| e.into_inner());
    if *added != homes {
        *added = homes;
        drop(added);
        *JDKS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Whether `home` is a JDK added by hand.
pub fn is_added(home: &Path) -> bool {
    let added = ADDED.lock().unwrap_or_else(|e| e.into_inner());
    added.iter().any(|h| jdk_at(h).is_some_and(|j| j.home == home))
}

/// Whether `home` lies in a folder registered with [`add_jdk_root`].
pub fn is_downloaded(home: &Path) -> bool {
    let roots = EXTRA_ROOTS.lock().unwrap_or_else(|e| e.into_inner());
    roots.iter().any(|r| home.starts_with(r) || dunce::canonicalize(r).is_ok_and(|r| home.starts_with(r)))
}

/// JDK homes in the usual install locations (macOS `JavaVirtualMachines`,
/// `/usr/lib/jvm`, SDKMAN, mise, asdf, vfox, IDEA's `~/.jdks`, Homebrew, Windows vendor
/// directories, the IDE's downloads), `JAVA_HOME` first, then the `java` on `PATH`.
fn scan() -> Vec<Jdk> {
    let mut homes: Vec<PathBuf> = Vec::new();
    if let Some(h) = std::env::var_os("JAVA_HOME") {
        homes.push(PathBuf::from(h));
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Some(java) = std::env::split_paths(&path).map(|d| d.join(crate::exe("java"))).find(|j| j.is_file()) {
        // Through symlinks (`/usr/bin/java`, Homebrew, SDKMAN `current`) to `<home>/bin/java`.
        if let Some(home) = crate::launch_path(&java).ok().and_then(|j| j.parent()?.parent().map(Path::to_path_buf)) {
            homes.push(home);
        }
    }
    let home = home_dir();
    let mut roots: Vec<PathBuf> = vec![
        PathBuf::from("/Library/Java/JavaVirtualMachines"),
        PathBuf::from("/usr/lib/jvm"),
        PathBuf::from("/opt/homebrew/opt"),
        PathBuf::from("/usr/local/opt"),
    ];
    if let Some(h) = &home {
        roots.extend([h.join("Library/Java/JavaVirtualMachines"), h.join(".jdks"), h.join(".sdkman/candidates/java")]);
    }
    roots.extend(EXTRA_ROOTS.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned());
    if cfg!(windows) {
        let bases = ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"].into_iter().filter_map(|v| {
            let dir = PathBuf::from(std::env::var_os(v)?);
            Some(if v == "LOCALAPPDATA" { dir.join("Programs") } else { dir })
        });
        for base in bases {
            roots.extend(WINDOWS_VENDORS.iter().map(|v| base.join(v)));
        }
    }
    for (i, root) in roots.iter().enumerate() {
        // `ProgramFiles` and `ProgramW6432` are usually the same directory.
        if roots[..i].contains(root) {
            continue;
        }
        homes.extend(jdk_homes(root));
    }
    // mise keeps a macOS JDK as its bundle (`<version>/Contents/Home`), asdf flattens it.
    for (dir, _) in ide_core::version_managers::installs(ide_core::version_managers::Tool::Java) {
        homes.extend([dir.join("Contents/Home"), dir]);
    }
    homes.extend(vfox_jdk_homes(&|name| std::env::var_os(name), home.as_deref()));
    homes.extend(ADDED.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned());
    let mut out: Vec<Jdk> = Vec::new();
    for h in homes {
        if let Some(jdk) = jdk_at(&h)
            && !out.iter().any(|j| j.home == jdk.home)
        {
            out.push(jdk);
        }
    }
    out
}

/// How long a scan that found no suitable JDK is reused before [`jdtls_jdks`] scans again.
const RESCAN_AFTER: Duration = Duration::from_secs(10);

struct Scan {
    at: Instant,
    jdks: Arc<[Jdk]>,
}

static JDKS: Mutex<Option<Scan>> = Mutex::new(None);

fn rescan(slot: &mut Option<Scan>) -> Arc<[Jdk]> {
    slot.insert(Scan { at: Instant::now(), jdks: scan().into() }).jdks.clone()
}

/// Scans for installed JDKs again.
pub fn rescan_jdks() -> Arc<[Jdk]> {
    rescan(&mut JDKS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Installed JDKs (scanned on first use; [`jdtls_jdks`] may refresh them).
pub fn installed_jdks() -> Arc<[Jdk]> {
    let mut slot = JDKS.lock().unwrap_or_else(|e| e.into_inner());
    match &*slot {
        Some(s) => s.jdks.clone(),
        None => rescan(&mut slot),
    }
}

/// Like [`installed_jdks`], but while none can run on Java `min_java` the list is
/// rescanned (at most every [`RESCAN_AFTER`]).
pub fn jdtls_jdks(min_java: u32, data_dir: &Path) -> Arc<[Jdk]> {
    let (installed, expired) = {
        let mut slot = JDKS.lock().unwrap_or_else(|e| e.into_inner());
        match &*slot {
            Some(s) => (s.jdks.clone(), s.at.elapsed() >= RESCAN_AFTER),
            None => (rescan(&mut slot), false),
        }
    };
    let installed = if expired && jdtls_runtime(&installed, min_java).is_none() { rescan_jdks() } else { installed };
    runtime_candidates(&installed, data_dir).into()
}

/// Runtime-only downloads are never registered as project discovery roots.
pub fn language_server_runtimes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("language-server-runtimes")
}

fn runtime_candidates(installed: &[Jdk], data_dir: &Path) -> Vec<Jdk> {
    let mut jdks = installed.to_vec();
    jdks.extend(jdk_homes(&language_server_runtimes_dir(data_dir)).filter_map(|home| jdk_at(&home)));
    jdks
}

const JDTLS_MIN_JAVA: u32 = 21;

/// First runnable full JDK of at least `min_java` (`JAVA_HOME` wins).
pub fn jdtls_runtime(jdks: &[Jdk], min_java: u32) -> Option<&Jdk> {
    jdks.iter().find(|j| {
        j.major >= min_java
            && ide_core::java_runtime::supports_java_bundles(&j.home)
            && java_runs(&java_executable(&j.home))
    })
}

/// Minimum Java version for a language server runtime.
pub fn jdtls_min_java(_cfg: &LanguageServerConfig) -> u32 {
    JDTLS_MIN_JAVA
}

/// The `java` launcher of a JDK home.
pub fn java_executable(home: &Path) -> PathBuf {
    home.join("bin").join(crate::exe("java"))
}

/// Extracts the JDBC bridge into the application's data directory.
pub fn jdbc_bridge_jar(data_dir: &Path) -> Option<PathBuf> {
    install_bundle(
        data_dir,
        "jdbc-bridge",
        "2.0.0",
        include_bytes!("../../../java/jdbc-bridge/openidea-jdbc-bridge.jar"),
    )
}

fn install_bundle(data_dir: &Path, stem: &str, version: &str, bytes: &'static [u8]) -> Option<PathBuf> {
    let extension = data_dir.join(format!("{stem}-{version}.jar"));
    if std::fs::read(&extension).is_ok_and(|old| old == bytes) {
        clean_bundles(data_dir, stem, &extension);
        return Some(extension);
    }
    // Write then rename: another window must never read a partially written jar.
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let temporary = data_dir.join(format!("{stem}-{}-{nonce}.tmp", std::process::id()));
    let result = std::fs::create_dir_all(data_dir)
        .and_then(|_| std::fs::write(&temporary, bytes))
        .and_then(|_| std::fs::rename(&temporary, &extension));
    match result {
        Ok(()) => {
            clean_bundles(data_dir, stem, &extension);
            Some(extension)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temporary);
            if std::fs::read(&extension).is_ok_and(|old| old == bytes) {
                clean_bundles(data_dir, stem, &extension);
                return Some(extension);
            }
            tracing::warn!("Java bundle {stem} unavailable: {e}");
            None
        }
    }
}

fn clean_bundles(data_dir: &Path, stem: &str, current: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir) else { return };
    let prefix = format!("{stem}-");
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(suffix) = name.strip_prefix(prefix.as_str()) else { continue };
        let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        let old_jar = suffix.strip_suffix(".jar").is_some_and(|v| {
            let parts: Vec<_> = v.split('.').collect();
            parts.len() == 3 && parts.into_iter().all(numeric)
        }) && path != current;
        // Preserve recent temporary files: another window may still be installing.
        let stale_temp = suffix
            .strip_suffix(".tmp")
            .and_then(|v| v.split_once('-'))
            .is_some_and(|(pid, nonce)| numeric(pid) && numeric(nonce))
            && entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 24 * 60 * 60);
        if old_jar || stale_temp {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_java(home: &Path) {
        let java = java_executable(home);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&java, "#!/bin/sh\necho 'openjdk version 25'\n").unwrap();
            std::fs::set_permissions(java, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(windows)]
        {
            static BINARY: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
            let dir = BINARY.get_or_init(|| {
                let dir = tempfile::tempdir().unwrap();
                let source = dir.path().join("java.rs");
                std::fs::write(&source, "fn main() {}\n").unwrap();
                assert!(
                    std::process::Command::new("rustc")
                        .arg(source)
                        .arg("-o")
                        .arg(dir.path().join("java.exe"))
                        .status()
                        .unwrap()
                        .success()
                );
                dir
            });
            std::fs::copy(dir.path().join("java.exe"), java).unwrap();
        }
    }

    fn test_jdk(root: &Path, major: u32, name: &str) -> Jdk {
        let home = root.join(name.trim_start_matches('/'));
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(
            home.join("release"),
            format!("JAVA_VERSION=\"{major}\"\nMODULES=\"java.base jdk.compiler jdk.jdi jdk.unsupported\"\n"),
        )
        .unwrap();
        write_test_java(&home);
        std::fs::write(home.join("bin").join(crate::exe("javac")), "").unwrap();
        let home = dunce::canonicalize(home).unwrap();
        Jdk { major, home }
    }

    #[test]
    fn release_versions() {
        assert_eq!(parse_release("IMPLEMENTOR=\"x\"\nJAVA_VERSION=\"21.0.3\"\n"), Some(21));
        assert_eq!(parse_release("JAVA_VERSION=\"1.8.0_372\""), Some(8));
        assert_eq!(parse_release("JAVA_VERSION=\"25\""), Some(25));
        assert_eq!(parse_release("OTHER=1"), None);
    }

    #[test]
    fn vfox_installs_are_found_under_its_home() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("user");
        let jdk21 = test_jdk(&home, 21, ".vfox/cache/java/v-21.0.2/java-21.0.2");
        let jdk17 = test_jdk(&home, 17, ".version-fox/cache/java/v-17.0.9/java-17.0.9");
        test_jdk(&home, 11, ".vfox/cache/java/current/java-11");
        let found = |env: &dyn Fn(&str) -> Option<std::ffi::OsString>| -> Vec<Jdk> {
            vfox_jdk_homes(env, Some(&home)).iter().filter_map(|h| jdk_at(h)).collect()
        };
        assert_eq!(found(&|_| None), [jdk21.clone(), jdk17]);
        let moved = tmp.path().join("elsewhere");
        let jdk25 = test_jdk(&moved, 25, "cache/java/v-25/java-25");
        let env = |name: &str| (name == "VFOX_HOME").then(|| moved.clone().into_os_string());
        assert_eq!(found(&env), [jdk25]);
    }

    #[test]
    fn a_jdk_is_found_in_the_only_folder_of_the_one_chosen() {
        let tmp = tempfile::tempdir().unwrap();
        let jdk = test_jdk(tmp.path(), 21, "v-21.0.2/java-21.0.2");
        assert_eq!(jdk_at(&tmp.path().join("v-21.0.2")), None);
        assert_eq!(jdk_at_or_inside(&tmp.path().join("v-21.0.2")), Some(jdk.clone()));
        assert_eq!(jdk_at_or_inside(&jdk.home), Some(jdk));
        test_jdk(tmp.path(), 17, "v-21.0.2/other");
        assert_eq!(jdk_at_or_inside(&tmp.path().join("v-21.0.2")), None);
    }

    #[test]
    fn java_runtime_accepts_a_jre_without_a_compiler() {
        let tmp = tempfile::tempdir().unwrap();
        let jre = test_jdk(tmp.path(), 17, "jre");
        std::fs::remove_file(jre.home.join("bin").join(crate::exe("javac"))).unwrap();
        let jdks = [test_jdk(tmp.path(), 11, "old"), jre.clone()];
        assert_eq!(java_runtime(&jdks, 17), Some(&jre));
        assert_eq!(java_runtime(&jdks, 21), None);
    }

    #[test]
    fn downloaded_jdks_are_found() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("jdks/temurin-25.0.1");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join("release"), "JAVA_VERSION=\"25.0.1\"\n").unwrap();
        std::fs::write(home.join("bin").join(crate::exe("java")), "").unwrap();
        let bundle = tmp.path().join("jdks/temurin-21.0.5/Contents/Home");
        std::fs::create_dir_all(bundle.join("bin")).unwrap();
        std::fs::write(bundle.join("release"), "JAVA_VERSION=\"21.0.5\"\n").unwrap();
        std::fs::write(bundle.join("bin").join(crate::exe("java")), "").unwrap();
        add_jdk_root(&tmp.path().join("jdks"));
        let found = rescan_jdks();
        let home = dunce::canonicalize(&home).unwrap();
        let bundle = dunce::canonicalize(&bundle).unwrap();
        assert!(found.iter().any(|j| j.home == home && j.major == 25), "{found:?}");
        assert!(found.iter().any(|j| j.home == bundle && j.major == 21), "{found:?}");
        assert!(is_downloaded(&home) && !is_downloaded(Path::new("/elsewhere")));
    }

    #[test]
    fn jdks_added_by_hand_are_listed_until_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("odd place/my-jdk.jdk");
        let home = bundle.join("Contents/Home");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join("release"), "JAVA_VERSION=\"17.0.9\"\nIMPLEMENTOR=\"Acme\"\n").unwrap();
        std::fs::write(home.join("bin").join(crate::exe("java")), "").unwrap();
        let home = dunce::canonicalize(&home).unwrap();
        set_added_jdks([bundle.clone()]);
        assert!(installed_jdks().iter().any(|j| j.home == home && j.major == 17));
        assert!(is_added(&home));
        set_added_jdks(Vec::new());
        assert!(!installed_jdks().iter().any(|j| j.home == home));
        assert!(!is_added(&home));
    }

    #[cfg(unix)]
    #[test]
    fn a_java_that_ran_is_not_probed_again_while_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let jdk = test_jdk(tmp.path(), 25, "busy25");
        let java = java_executable(&jdk.home);
        let busy = tmp.path().join("busy");
        let probes = tmp.path().join("probes");
        std::fs::write(
            &java,
            format!(
                "#!/bin/sh\necho >> '{}'\n[ -f '{}' ] && exec /bin/sleep 10\nexit 0\n",
                probes.display(),
                busy.display()
            ),
        )
        .unwrap();
        assert!(java_runs(&java));
        std::fs::write(&busy, "").unwrap();
        let long_ago = Instant::now().checked_sub(RESCAN_AFTER * 2).unwrap();
        JAVA_PROBES.lock().unwrap().get_mut(&java).unwrap().at = long_ago;
        assert!(java_runs(&java), "a JDK that ran stays usable");
        assert_eq!(std::fs::read_to_string(&probes).unwrap().lines().count(), 1, "probed once");
    }

    #[cfg(unix)]
    #[test]
    fn slow_java_probe_does_not_hold_the_cache_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let jdk = test_jdk(tmp.path(), 25, "slow25");
        let ready = tmp.path().join("ready");
        std::fs::write(
            java_executable(&jdk.home),
            format!("#!/bin/sh\ntouch '{}'\nexec /bin/sleep 2\n", ready.display()),
        )
        .unwrap();
        std::thread::scope(|scope| {
            let probe = scope.spawn(|| java_runs(&java_executable(&jdk.home)));
            let started = Instant::now();
            while !ready.exists() && started.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(ready.exists(), "the probe must start");
            assert!(
                JAVA_PROBES.try_lock().is_ok(),
                "a running java -version must not lock out cached or unrelated probes"
            );
            assert!(probe.join().unwrap());
        });
    }

    #[test]
    fn jdbc_bridge_jar_installs_reuses_and_cleans_old_versions() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("jdbc-bridge-1.0.0.jar");
        let stale = dir.path().join("jdbc-bridge-123-456.tmp");
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&stale, b"partial").unwrap();
        let times = std::fs::FileTimes::new()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 60 * 60));
        std::fs::File::options().write(true).open(&stale).unwrap().set_times(times).unwrap();
        let jar = jdbc_bridge_jar(dir.path()).unwrap();
        assert_eq!(jar, dir.path().join("jdbc-bridge-2.0.0.jar"));
        assert_eq!(std::fs::read(&jar).unwrap(), include_bytes!("../../../java/jdbc-bridge/openidea-jdbc-bridge.jar"));
        assert!(!old.exists());
        assert!(!stale.exists());
        assert_eq!(jdbc_bridge_jar(dir.path()), Some(jar));
    }
}
