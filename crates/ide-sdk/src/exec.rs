//! Running short toolchain queries with a timeout.

use ide_core::output_encoding::decode_tool_output;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(crate) use ide_core::tool_path::search_path;

/// The search path of a command about to run: the `PATH` of the project holding its working
/// directory (its direnv `.envrc`) first.
fn search_path_for(cmd: &Command) -> std::ffi::OsString {
    match cmd.get_current_dir() {
        Some(dir) => ide_core::tool_path::search_path_in(dir),
        None => search_path(),
    }
}

/// Every install of `name` on `dirs`, one per directory holding it, in `dirs` order.
/// Tool detection lists them all: a login shell's `PATH` and an SSH exec channel's minimal
/// one disagree on which comes first (#440).
pub(crate) fn executables_in(name: &str, dirs: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let pathext = ide_core::process::host_var_os("PATHEXT");
    let names = ide_core::process::executable_names(name, cfg!(windows), pathext.as_deref().and_then(|p| p.to_str()));
    dirs.filter(|d| !d.as_os_str().is_empty())
        .filter_map(|dir| names.iter().map(|n| dir.join(n)).find(|p| p.is_file()))
        .collect()
}

/// Runs `program args` and returns trimmed stdout (stderr when stdout is empty)
/// on success; `None` on failure or after `timeout`.
pub(crate) fn query(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    query_command(cmd, timeout)
}

/// [`query`] of a command built by the caller; `PATH` is the search path unless it sets one.
pub(crate) fn query_command(mut cmd: Command, timeout: Duration) -> Option<String> {
    if !cmd.get_envs().any(|(k, _)| k == "PATH") {
        cmd.env("PATH", search_path_for(&cmd));
    }
    ide_core::process::prepare_tool(&mut cmd, None);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let (tx, rx) = mpsc::channel::<(bool, Option<Vec<u8>>)>();
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let pipes: [(bool, Box<dyn Read + Send>); 2] = [(true, Box::new(stdout)), (false, Box::new(stderr))];
    for (is_out, mut pipe) in pipes {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let chunk = match pipe.read(&mut buf) {
                    Ok(0) => None,
                    Ok(n) => Some(buf[..n].to_vec()),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => None,
                };
                let end = chunk.is_none();
                if tx.send((is_out, chunk)).is_err() || end {
                    return;
                }
            }
        });
    }
    drop(tx);
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let drain_deadline = Instant::now() + Duration::from_millis(100);
    let until = deadline.max(drain_deadline);
    let (mut out, mut err, mut open) = (Vec::new(), Vec::new(), 2);
    while open > 0 {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left.min(Duration::from_millis(20))) {
            Ok((is_out, Some(chunk))) => if is_out { &mut out } else { &mut err }.extend(chunk),
            Ok((_, None)) => open -= 1,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let text = if out.trim_ascii().is_empty() { err } else { out };
    Some(decode_tool_output(&text).trim().to_owned())
}
