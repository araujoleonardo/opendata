use crate::common;

use ide_core::remote_settings::{SshAuth, SshConfiguration};
use ide_core::{IdeEvent, SharedSink};
use ide_host::{Host, HostConfig};
use ide_ssh::{SshFiles, SshManager};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

#[tokio::test]
async fn a_failed_credential_save_warns_the_window_but_keeps_the_session_password() {
    let tmp = tempfile::tempdir().unwrap();
    let config = common::host_config(tmp.path());
    std::fs::create_dir_all(config.data_dir.join("ssh-passwords.json")).unwrap();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(HostConfig {
        sink_for: Box::new(move |_| {
            let tx = tx.clone();
            Arc::new(move |e| tx.send(e).unwrap())
        }),
        ..config
    });
    ide_host::ops::ssh::ssh_set_secret(&host, "main", "box".into(), Some("test-value".into()), true);
    let warning = rx.try_iter().find_map(|e| match e {
        IdeEvent::Notify { level: ide_core::event::NotifyLevel::Warning, body, .. } => body,
        _ => None,
    });
    let warning = warning.expect("the window should be told saving failed");
    assert!(warning.contains("session only"));
    assert!(!warning.contains("test-value"));
    assert_eq!(host.ssh.password("box").as_deref(), Some("test-value"));
}

fn read_until(rx: &mpsc::Receiver<String>, needle: &str) -> String {
    let mut all = String::new();
    while !all.contains(needle) {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(s) => all.push_str(&s),
            Err(_) => panic!("timed out waiting for {needle:?}; got {all:?}"),
        }
    }
    all
}

/// A host whose SSH configuration `box` reaches an in-process server answering `exec`.
async fn host_with_ssh_box(tmp: &Path, exec: ide_ssh::testing::ExecFn) -> (Arc<Host>, mpsc::Receiver<IdeEvent>) {
    let port = ide_ssh::testing::sshd(tmp.join("server"), exec).await;
    let ssh = Arc::new(SshManager::with_files(
        tmp.join("secrets.json"),
        SshFiles { known_hosts: tmp.join("known_hosts"), config: None },
    ));
    ssh.set_configs(vec![SshConfiguration {
        id: "box".into(),
        name: "Build box".into(),
        host: "127.0.0.1".into(),
        port: Some(port),
        user: "dev".into(),
        auth: SshAuth::Password,
        save_secret: true,
        ..Default::default()
    }]);
    ide_ssh::secrets::testing::use_memory_store();
    ssh.set_secret("box", Some("secret".into()), true).unwrap();
    assert!(ssh.session("box").await.is_err(), "unknown host key first");
    ssh.trust_host("box").await.unwrap();

    let (events_tx, events) = mpsc::channel();
    let events_tx = Mutex::new(events_tx);
    let sink: SharedSink = Arc::new(move |e: IdeEvent| {
        let _ = events_tx.lock().unwrap().send(e);
    });
    let base = tmp.join("app");
    let mut host =
        Arc::new(Host::new(HostConfig { sink_for: Box::new(move |_| sink.clone()), ..common::host_config(&base) }));
    let host_mut = Arc::get_mut(&mut host).unwrap();
    host_mut.ssh = ssh;

    (host, events)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ssh_session_opens_a_shell_with_the_saved_password() {
    let tmp = tempfile::tempdir().unwrap();
    let (host, events) = host_with_ssh_box(tmp.path(), Arc::new(|cmd| panic!("unexpected exec: {cmd}"))).await;

    let (tx, output) = mpsc::channel();
    let tx = Mutex::new(tx);
    let info = ide_host::ops::term::spawn_ssh(
        &host,
        "main",
        "box",
        None,
        100,
        30,
        Arc::new(move |s| {
            let _ = tx.lock().unwrap().send(s);
        }),
    )
    .await
    .unwrap();
    assert_eq!((info.title.as_str(), info.pid), ("Build box", None));
    assert!(read_until(&output, "$ ").contains("pty 100x30"));
    host.terminals.write(info.id, "hello ").unwrap();
    read_until(&output, "hello ");
    host.terminals.resize(info.id, 120, 40).unwrap();
    read_until(&output, "resized 120x40");
    host.terminals.write(info.id, "exit\r").unwrap();
    let code = loop {
        match events.recv_timeout(Duration::from_secs(10)).expect("exit event") {
            IdeEvent::TerminalExited { terminal, code } if terminal == info.id => break code,
            _ => {}
        }
    };
    assert_eq!(code, Some(0));
    assert!(!host.terminals.contains(info.id));

    // Closing the tab hangs up a running shell.
    let info = ide_host::ops::term::spawn_ssh(&host, "main", "box", None, 80, 24, Arc::new(|_| {})).await.unwrap();
    host.terminals.kill(info.id).unwrap();
    let code = loop {
        match events.recv_timeout(Duration::from_secs(10)).expect("exit event") {
            IdeEvent::TerminalExited { terminal, code } if terminal == info.id => break code,
            _ => {}
        }
    };
    assert_eq!(code, None);
    host.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ssh_session_in_a_directory_starts_the_login_shell_there() {
    let tmp = tempfile::tempdir().unwrap();
    let (host, _events) = host_with_ssh_box(tmp.path(), Arc::new(|cmd| (format!("ran: {cmd}\n"), 0))).await;
    let (tx, output) = mpsc::channel();
    let tx = Mutex::new(tx);
    ide_host::ops::term::spawn_ssh(
        &host,
        "main",
        "box",
        Some("~/my app's"),
        80,
        24,
        Arc::new(move |s| {
            let _ = tx.lock().unwrap().send(s);
        }),
    )
    .await
    .unwrap();
    // The server answers the PTY request ("pty 80x24") first, in its own packet on Linux.
    let out = read_until(&output, "-l\n");
    assert!(out.contains(r#"ran: cd -- ~/'my app'\''s'; exec "${SHELL:-/bin/sh}" -l"#), "{out:?}");
    host.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_ssh_host_ops_work_without_an_open_project() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("server/home/dev");
    std::fs::create_dir_all(home.join("bundle/nested")).unwrap();
    std::fs::write(home.join("bundle/nested/hello.txt"), "from mac").unwrap();
    std::fs::write(home.join("notes.md"), "# hello\n").unwrap();
    let (host, _events) = host_with_ssh_box(tmp.path(), Arc::new(|cmd| (format!("ran: {cmd}\n"), 0))).await;
    let conn = ide_ssh::FsConnection::Sftp { ssh: "box".into() };

    let entries = ide_host::ops::ssh::remote_list(&host, conn, "~".into()).await.unwrap();
    assert!(entries.iter().any(|e| e.name == "bundle" && e.is_dir));
    assert!(entries.iter().any(|e| e.name == "notes.md" && !e.is_dir));

    host.shutdown().await;
}
