use crate::common;

use ide_core::{ChangeSet, RequestId, TextChange};
use ide_host::{Host, ops, ops::project::WorkspaceCreated};
use ide_workspace::workspace::Workspace;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn linked_projects_share_navigation_but_keep_files_and_repositories() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let roots = vec![base.join("frontend"), base.join("backend")];
    for (index, root) in roots.iter().enumerate() {
        std::fs::create_dir(root).unwrap();
        assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(root).status().unwrap().success());
        std::fs::write(root.join("same.txt"), format!("shared needle {index}\n")).unwrap();
        std::fs::write(root.join("package.json"), r#"{"scripts":{"test":"echo test"}}"#).unwrap();
    }
    let root = base.join("workspace");
    Workspace::save(&root, "Full stack", vec![roots[0].clone()], true).unwrap();
    let host = Host::new(common::host_config(&base));
    std::fs::write(root.join("internal-needle.txt"), "needle").unwrap();
    host.trust.decide(&root, true, false).unwrap();
    for member in &roots {
        host.trust.decide(member, true, false).unwrap();
    }
    let project = host.open_project("main", &root).unwrap();
    assert_eq!(ops::project::info(&project).name, "Full stack");
    assert_eq!(ops::project::attach_workspace(&host, "main", &roots[1]).unwrap().as_ref(), root.as_path());
    ops::project::attach_workspace(&host, "main", &roots[1]).unwrap();
    assert_eq!(project.content_roots(), roots);
    assert!(!root.join(".openidea/.gitignore").exists());
    assert!(project.index.wait_idle(Duration::from_secs(10)));
    assert!(project.index.find_files("internal-needle", 100).is_empty());
    assert!(project.index.find_files("workspace.json", 100).is_empty());
    assert_eq!(project.index.find_files("same.txt", 100).len(), 2);
    for _ in 0..500 {
        if project.repos().all().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(project.repos().all().len(), 2);
    let a = ops::doc::doc_open(&host, "main", roots[0].join("same.txt")).await.unwrap();
    let b = ops::doc::doc_open(&host, "main", roots[1].join("same.txt")).await.unwrap();
    assert_ne!(a.id, b.id);
    ops::doc::doc_edit(
        &host,
        "main",
        a.id,
        a.version,
        ChangeSet { changes: vec![TextChange { from: 0, to: 0, insert: "unsaved ".into() }] },
    )
    .await
    .unwrap();
    let hits = Arc::new(Mutex::new(Vec::new()));
    let out = hits.clone();
    let query = serde_json::from_value(serde_json::json!({"pattern":"needle", "isRegex":false, "caseSensitive":false,"wholeWord":false,"include":[],"exclude":[],"scope":{"kind":"project"},"maxMatches":100})).unwrap();
    ops::search::search_start(
        &host,
        "main",
        RequestId::next(),
        query,
        ops::Channel::new(move |event| {
            if let ops::search::SearchEvent::File { file } = event {
                out.lock().unwrap().push(file);
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(hits.lock().unwrap().len(), 2);
    let found = hits.lock().unwrap().iter().map(|f| f.rel_path.clone()).collect::<Vec<_>>();
    assert!(found.contains(&"frontend/same.txt".to_owned()));
    assert!(found.contains(&"backend/same.txt".to_owned()));
    let updated = ops::project::save_workspace(&host, "main", "Frontend", vec![roots[0].clone()]).unwrap();
    assert_eq!(updated.workspace.unwrap().projects, vec![roots[0].clone()]);
    assert_eq!(project.content_roots(), vec![roots[0].clone()]);
    assert!(project.documents.text_of(&roots[0].join("same.txt")).unwrap().starts_with("unsaved"));
    assert!(roots[1].join("same.txt").exists());
    assert!(!roots[1].join(".openidea").exists());
    let invalid = base.join("invalid");
    std::fs::create_dir_all(invalid.join(".openidea")).unwrap();
    std::fs::write(invalid.join(ide_workspace::workspace::FILE), "broken").unwrap();
    assert!(host.open_project("main", &invalid).is_err());
    assert!(Arc::ptr_eq(&host.project("main").unwrap(), &project));
    host.close_project("main");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_project_attached_inside_the_root_is_searched_and_indexed_once() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let root = base.join("app");
    // `.wt/feature` is its own repository, which the outer one ignores; `lib` is not ignored.
    let (ignored, covered) = (root.join(".wt/feature"), root.join("lib"));
    for dir in [&root, &ignored, &covered] {
        std::fs::create_dir_all(dir).unwrap();
    }
    for repo in [&root, &ignored] {
        assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(repo).status().unwrap().success());
    }
    std::fs::write(root.join(".git/info/exclude"), "/.wt/\n").unwrap();
    std::fs::write(root.join("main.txt"), "needle\n").unwrap();
    std::fs::write(ignored.join("feature.txt"), "needle\n").unwrap();
    std::fs::write(covered.join("lib.txt"), "needle\n").unwrap();
    let host = Host::new(common::host_config(&base));
    for dir in [&root, &ignored, &covered] {
        host.trust.decide(dir, true, false).unwrap();
    }
    let project = host.open_project("main", &root).unwrap();
    ops::project::attach_workspace(&host, "main", &ignored).unwrap();
    ops::project::attach_workspace(&host, "main", &covered).unwrap();
    assert_eq!(project.content_roots(), vec![ignored.clone()], "the root's walk covers `lib`");

    assert!(project.index.wait_idle(Duration::from_secs(10)));
    let files = project.index.find_files(".txt", 100);
    let mut indexed = files.iter().map(|f| f.rel_path.clone()).collect::<Vec<_>>();
    indexed.sort();
    assert_eq!(indexed, [".wt/feature/feature.txt", "lib/lib.txt", "main.txt"]);

    let hits = Arc::new(Mutex::new(Vec::new()));
    let out = hits.clone();
    let query = serde_json::from_value(serde_json::json!({"pattern":"needle", "isRegex":false, "caseSensitive":false,"wholeWord":false,"include":[],"exclude":[],"scope":{"kind":"project"},"maxMatches":100})).unwrap();
    ops::search::search_start(
        &host,
        "main",
        RequestId::next(),
        query,
        ops::Channel::new(move |event| {
            if let ops::search::SearchEvent::File { file } = event {
                out.lock().unwrap().push(file.rel_path);
            }
        }),
    )
    .await
    .unwrap();
    let mut found = hits.lock().unwrap().clone();
    found.sort();
    assert_eq!(found, [".wt/feature/feature.txt", "lib/lib.txt", "main.txt"]);
    host.close_project("main");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attach_and_detach_preserve_the_primary_project_session() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let roots = vec![base.join("primary"), base.join("other")];
    for root in &roots {
        std::fs::create_dir(root).unwrap();
        std::fs::write(root.join("same.txt"), "needle").unwrap();
        std::fs::write(root.join("package.json"), r#"{"scripts":{"test":"echo test"}}"#).unwrap();
    }
    let host = Host::new(common::host_config(&base));
    host.trust.decide(&roots[0], true, false).unwrap();
    let project = host.open_project("main", &roots[0]).unwrap();
    assert!(project.index.wait_idle(Duration::from_secs(10)));
    let doc = ops::doc::doc_open(&host, "main", roots[0].join("same.txt")).await.unwrap();
    ops::doc::doc_edit(
        &host,
        "main",
        doc.id,
        doc.version,
        ChangeSet { changes: vec![TextChange { from: 0, to: 0, insert: "unsaved ".into() }] },
    )
    .await
    .unwrap();
    assert!(ops::project::attach_workspace(&host, "main", &roots[1]).is_err());
    host.trust.decide(&roots[1], false, false).unwrap();
    assert!(ops::project::attach_workspace(&host, "main", &roots[1]).is_err());
    assert!(!roots[0].join(ide_workspace::workspace::FILE).exists());
    let existing_index = &project.index as *const _;
    host.trust.decide(&roots[1], true, false).unwrap();
    assert_eq!(ops::project::attach_workspace(&host, "main", &roots[1]).unwrap().as_ref(), roots[0]);
    assert!(Arc::ptr_eq(&host.project("main").unwrap(), &project));
    assert_eq!(&host.project("main").unwrap().index as *const _, existing_index);
    assert_eq!(project.root, roots[0]);
    assert!(!base.join("data/workspaces").exists());
    assert_eq!(Workspace::load(&roots[0]).unwrap().unwrap().projects, roots);
    assert!(
        std::fs::read_to_string(roots[0].join(".openidea/.gitignore")).unwrap().lines().any(|l| l == "/workspace.json")
    );
    assert_eq!(project.content_roots(), vec![roots[1].clone()]);
    let attached = ops::project::info(&project);
    assert_eq!(attached.name, "primary");
    assert_eq!(attached.display_name, "primary, other");
    ops::project::set_settings(
        &host,
        "main",
        ide_workspace::SettingsScope::Project,
        "general.projectName",
        &serde_json::to_string(&attached.name).unwrap(),
    )
    .unwrap();
    assert_eq!(ops::project::info(&project).display_name, "primary, other");
    let restricted = base.join("restricted");
    std::fs::create_dir(&restricted).unwrap();
    host.trust.decide(&restricted, false, false).unwrap();
    assert!(
        ops::project::save_workspace(&host, "main", "Primary", vec![roots[0].clone(), roots[1].clone(), restricted])
            .is_err()
    );
    assert!(project.index.wait_idle(Duration::from_secs(10)));
    assert_eq!(project.index.find_files("same.txt", 100).len(), 2);
    let hits = Arc::new(Mutex::new(Vec::new()));
    let out = hits.clone();
    let query = serde_json::from_value(serde_json::json!({"pattern":"needle", "isRegex":false,"caseSensitive":false,"wholeWord":false,"include":[],"exclude":[],"scope":{"kind":"project"},"maxMatches":100})).unwrap();
    ops::search::search_start(
        &host,
        "main",
        RequestId::next(),
        query,
        ops::Channel::new(move |event| {
            if let ops::search::SearchEvent::File { file } = event {
                out.lock().unwrap().push(file);
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(hits.lock().unwrap().len(), 2);
    assert!(ops::project::save_workspace(&host, "main", "Primary", vec![roots[1].clone()]).is_err());
    let updated = ops::project::save_workspace(&host, "main", "Primary", vec![roots[0].clone()]).unwrap();
    assert!(updated.workspace.is_none());
    assert_eq!(updated.name, "primary");
    assert_eq!(updated.root.as_ref(), roots[0]);
    assert!(!roots[0].join(ide_workspace::workspace::FILE).exists());
    assert!(project.content_roots().is_empty());
    assert!(project.documents.text_of(&roots[0].join("same.txt")).unwrap().starts_with("unsaved"));
    assert!(project.index.wait_idle(Duration::from_secs(10)));
    assert_eq!(project.index.find_files("same.txt", 100).len(), 1);
    let nested = roots[0].join("nested");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(nested.join("same.txt"), "needle").unwrap();
    host.trust.decide(&nested, true, false).unwrap();
    Workspace::attach(&nested, "Nested", vec![nested.clone()]).unwrap();
    ops::project::attach_workspace(&host, "main", &nested).unwrap();
    assert!(project.content_roots().is_empty());
    let container = base.join("container");
    Workspace::save(&container, "Container", vec![], true).unwrap();
    host.trust.decide(&container, true, false).unwrap();
    assert!(ops::project::attach_workspace(&host, "main", &container).is_err());
    host.close_project("main");
    let reopened = host.open_project("main", &roots[0]).unwrap();
    assert_eq!(ops::project::info(&reopened).name, "primary");
    assert_eq!(ops::project::info(&reopened).display_name, "primary, nested");
    host.set_project_trust(&nested, false, false).await.unwrap();
    assert!(!reopened.is_trusted());
    host.close_project("main");
}

/// Issue #7433: a member whose folder is gone (its checkout moved up a level) can be removed,
/// and the folder it moved to can be attached, under the same name, before or after that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_member_whose_folder_is_gone_can_be_removed_and_its_new_folder_attached() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let primary = base.join("primary");
    let moved_to = base.join("sapp");
    let gone = moved_to.join("sapp");
    std::fs::create_dir_all(&primary).unwrap();
    std::fs::create_dir_all(&gone).unwrap();
    std::fs::write(gone.join("pom.xml"), "<project/>").unwrap();
    let host = Host::new(common::host_config(&base));
    for root in [&primary, &gone, &moved_to] {
        host.trust.decide(root, true, false).unwrap();
    }
    let project = host.open_project("main", &primary).unwrap();
    ops::project::attach_workspace(&host, "main", &gone).unwrap();
    // The checkout moves up a level: `sapp/sapp` is gone, its files are in `sapp`.
    std::fs::rename(gone.join("pom.xml"), moved_to.join("pom.xml")).unwrap();
    std::fs::remove_dir(&gone).unwrap();

    // The folder it moved to, named the same, is attached while the old entry is still there.
    ops::project::attach_workspace(&host, "main", &moved_to).unwrap();
    let members = Workspace::load(&primary).unwrap().unwrap().projects;
    assert_eq!(members, [primary.clone(), gone.clone(), moved_to.clone()]);
    assert!(ops::project::info(&project).workspace.is_some());

    // Remove from Workspace of the gone member.
    ops::project::save_workspace(&host, "main", "primary", vec![primary.clone(), moved_to.clone()]).unwrap();
    assert_eq!(Workspace::load(&primary).unwrap().unwrap().projects, [primary.clone(), moved_to.clone()]);

    // Removed first, then attached again.
    ops::project::save_workspace(&host, "main", "primary", vec![primary.clone()]).unwrap();
    ops::project::attach_workspace(&host, "main", &moved_to).unwrap();
    assert_eq!(Workspace::load(&primary).unwrap().unwrap().projects, [primary, moved_to]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_create_without_replace_keeps_the_protocol_five_path_or_error() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let host = Arc::new(Host::new(common::host_config(&base.join("app"))));
    let root = base.join("shop");
    let legacy = || ops::project::workspace_create(&host, root.clone(), "Shop".into(), vec![], None);
    let result = legacy().await.unwrap();
    assert_eq!(serde_json::to_value(result).unwrap(), serde_json::to_value(ide_core::IpcPath(root.clone())).unwrap());
    assert_eq!(legacy().await.unwrap_err().message, "This folder already contains a workspace");
    let exists = create(&host, &root, "Shop", &[], false).await.unwrap();
    assert_eq!(serde_json::to_value(exists).unwrap()["workspace"]["name"], "Shop");
}

/// Creates at `path` with the New Workspace command.
async fn create(
    host: &Arc<Host>,
    path: &std::path::Path,
    name: &str,
    projects: &[&std::path::PathBuf],
    replace: bool,
) -> ide_core::IdeResult<WorkspaceCreated> {
    let projects = projects.iter().map(|p| p.to_path_buf()).collect();
    ops::project::workspace_create(host, path.to_path_buf(), name.into(), projects, Some(replace)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn creating_over_a_workspace_reports_it_and_replaces_it_only_when_asked() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let [storefront, billing, notifications] = ["storefront", "billing", "notifications"].map(|name| {
        let path = base.join(name);
        std::fs::create_dir(&path).unwrap();
        path
    });
    let host = Arc::new(Host::new(common::host_config(&base.join("app"))));
    let root = base.join("shop");
    let file = root.join(ide_workspace::workspace::FILE);

    let created = create(&host, &root, "Shop", &[&storefront, &billing], false).await.unwrap();
    assert_eq!(created, WorkspaceCreated::Created(root.clone().into()));
    let stored = std::fs::read(&file).unwrap();
    let workspace = Workspace::load(&root).unwrap().unwrap();

    // The second create names what is there and leaves the file alone.
    let exists = |open| WorkspaceCreated::Exists { root: root.clone().into(), workspace: workspace.clone(), open };
    assert_eq!(create(&host, &root, "Other", &[&notifications], false).await.unwrap(), exists(false));
    assert_eq!(std::fs::read(&file).unwrap(), stored);

    // A window has it: replacing would change the workspace under that window.
    host.trust.decide(&notifications, true, false).unwrap();
    host.open_project("main", &root).unwrap();
    assert_eq!(create(&host, &root, "Other", &[&notifications], true).await.unwrap(), exists(true));
    assert_eq!(std::fs::read(&file).unwrap(), stored);
    host.close_project("main");

    let replaced = create(&host, &root, "Other", &[&storefront, &notifications], true).await.unwrap();
    assert_eq!(replaced, WorkspaceCreated::Created(root.clone().into()));
    let workspace = Workspace::load(&root).unwrap().unwrap();
    assert_eq!((workspace.name.as_str(), workspace.projects), ("Other", vec![storefront, notifications]));
    assert!(billing.is_dir());

    // Removed between the question and the answer: created as new.
    std::fs::remove_file(&file).unwrap();
    create(&host, &root, "Again", &[], true).await.unwrap();
    assert_eq!(Workspace::load(&root).unwrap().unwrap().name, "Again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replacing_a_workspace_requires_trust_only_for_the_projects_it_gains() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let (kept, added) = (base.join("kept"), base.join("added"));
    for path in [&kept, &added] {
        std::fs::create_dir(path).unwrap();
    }
    let host = Arc::new(Host::new(common::host_config(&base.join("app"))));
    let root = base.join("workspace");
    Workspace::save(&root, "W", vec![kept.clone()], true).unwrap();
    host.trust.decide(&root, true, false).unwrap();

    let error = create(&host, &root, "W", &[&kept, &added], true).await.unwrap_err();
    assert_eq!(error.message, "Trust the project before attaching it");
    assert_eq!(Workspace::load(&root).unwrap().unwrap().projects, std::slice::from_ref(&kept));

    host.trust.decide(&added, true, false).unwrap();
    create(&host, &root, "W", &[&kept, &added], true).await.unwrap();
    assert_eq!(Workspace::load(&root).unwrap().unwrap().projects, [kept, added]);
}

/// An agent or a phone can hold the workspace with no window showing it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_workspace_held_without_a_window_is_replaced_and_refreshed() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let (old, new) = (base.join("old"), base.join("new"));
    for path in [&old, &new] {
        std::fs::create_dir(path).unwrap();
        std::fs::write(path.join("member.txt"), "").unwrap();
    }
    let host = Arc::new(Host::new(common::host_config(&base.join("app"))));
    let root = base.join("workspace");
    Workspace::save(&root, "W", vec![old.clone()], true).unwrap();
    for path in [&root, &old, &new] {
        host.trust.decide(path, true, false).unwrap();
    }
    let project = host.open_project("main", &root).unwrap();
    let held = host.retain_project(&project);
    host.close_project("main");
    let indexed = |member: &std::path::Path| {
        assert!(project.index.wait_idle(Duration::from_secs(10)));
        project.index.find_files("member.txt", 10).iter().map(|f| f.path.starts_with(member)).collect::<Vec<_>>()
    };
    assert_eq!(indexed(&old), [true]);

    let created = create(&host, &root, "W", &[&new], true).await.unwrap();
    assert_eq!(created, WorkspaceCreated::Created(root.into()));
    assert_eq!(indexed(&new), [true]);
    host.close_project(&held);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn creating_never_replaces_attachments_or_an_unreadable_workspace_file() {
    let temp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(temp.path()).unwrap();
    let host = Arc::new(Host::new(common::host_config(&base.join("app"))));
    let (root, other) = (base.join("primary"), base.join("other"));
    for path in [&root, &other] {
        std::fs::create_dir(path).unwrap();
    }
    Workspace::attach(&root, "Primary", vec![root.clone(), other.clone()]).unwrap();
    let file = root.join(ide_workspace::workspace::FILE);
    let attached = std::fs::read_to_string(&file).unwrap();
    for (stored, message) in [
        (attached.as_str(), "This folder is a project with attached projects."),
        (r#"{"version": 1,"#, "Cannot read the workspace file "),
        (r#"{"version": 2, "name": "Newer", "projects": []}"#, "Unsupported workspace version"),
    ] {
        std::fs::write(&file, stored).unwrap();
        for replace in [false, true] {
            let error = create(&host, &root, "New", &[&other], replace).await.unwrap_err();
            assert!(error.message.contains(message), "{}", error.message);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), stored);
        }
    }
}
