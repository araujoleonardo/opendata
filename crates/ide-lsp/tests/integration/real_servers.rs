//! Integration tests against real language servers. The server tests are
//! `#[ignore]`d; run with `cargo test -p ide-lsp --test real_servers -- --ignored`.

use ide_core::event::ServerStatus;
use ide_core::{DocId, IdeEvent, LanguageId, Pos, Range};
use ide_language::{LanguageConfig, LanguageRegistry, LanguageServerConfig};
use ide_lsp::LspManager;
use ide_lsp::types::GotoKind;
use ide_text::AppliedChange;
use parking_lot::Mutex;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Events = Arc<Mutex<Vec<IdeEvent>>>;

fn manager(root: &Path, registry: LanguageRegistry) -> (Arc<LspManager>, Events) {
    let events: Events = Arc::default();
    let sink = {
        let events = events.clone();
        Arc::new(move |e: IdeEvent| events.lock().push(e))
    };
    (LspManager::new(root.to_path_buf(), Arc::new(registry), sink), events)
}

fn last_status(events: &Events, name: &str) -> Option<(ServerStatus, Option<String>)> {
    events.lock().iter().rev().find_map(|e| match e {
        IdeEvent::LanguageServer { name: n, status, message, .. } if n == name => Some((*status, message.clone())),
        _ => None,
    })
}

/// Retries `f` until it yields `Some` (servers answer emptily while indexing).
async fn retry<T, F: Future<Output = Option<T>>>(what: &str, timeout: Duration, mut f: impl FnMut() -> F) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(v) = f().await {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn lang(id: &str, ext: &str, server: LanguageServerConfig) -> LanguageConfig {
    LanguageConfig {
        id: LanguageId::new(id),
        name: id.into(),
        extensions: vec![ext.into()],
        filenames: vec![],
        first_line: None,
        line_comment: None,
        block_comment: None,
        indent: None,
        ui_mode: None,
        framework_ui_modes: Vec::new(),
        framework_files: Vec::new(),
        formatter: None,
        scratch_template: None,
        rainbow_brackets: Default::default(),
        editing: Default::default(),
        tree_sitter: None,
        language_servers: vec![server],
        debugger: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_binary_is_reported_with_install_hint() {
    let dir = tempfile::tempdir().unwrap();
    let server = LanguageServerConfig {
        name: "nope-ls".into(),
        command: "openidea-definitely-not-installed-ls".into(),
        args: vec![],
        env: Default::default(),
        requires_env: Vec::new(),
        root_markers: vec![],
        require_root_marker: false,
        initialization_options: None,
        settings: None,
        install_hint: Some("npm i -g nope-ls".into()),
        connect: None,
        fallback: false,
        replaces: Vec::new(),
        dynamic_documents: false,
        language_id: None,
        joins: None,
        files: Vec::new(),
        features: Vec::new(),
        code_action_kinds: Vec::new(),
        max_java: None,
        launch_error: None,
        tsserver_project: false,
        tsserver_project_extras: Default::default(),
        resync_on_configuration: false,
        ignored_progress_token_prefixes: vec![],
        display_name: None,
        pinned: None,
    };
    let (mgr, events) = manager(dir.path(), LanguageRegistry::from_configs(vec![lang("nope", "nope", server)]));
    let path = dir.path().join("a.nope");
    mgr.did_open(DocId::next(), &path, &LanguageId::new("nope"), 1, "x");
    retry("missing status", Duration::from_secs(10), || {
        let s = last_status(&events, "nope-ls");
        async move { (s.as_ref().map(|s| s.0) == Some(ServerStatus::Missing)).then_some(()) }
    })
    .await;
    assert_eq!(last_status(&events, "nope-ls").unwrap().1.as_deref(), Some("npm i -g nope-ls"));
}

const MAIN_RS: &str = "struct Point {
    x: i32,
    y: i32,
}

/// Adds two numbers.
fn add(a: i32, b: i32) -> i32 {
    a + b
}

fn main() {
    let p = Point { x: 1, y: 2 };
    let s = add(p.x, p.y);
    println!(\"{s}\");
}
";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ty on PATH"]
async fn ty_python_end_to_end() {
    python_server_end_to_end("ty").await;
}

/// Pyright loads the workspace only after `workspace/didChangeConfiguration`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires pyright-langserver on PATH"]
async fn pyright_python_end_to_end() {
    python_server_end_to_end("pyright").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires basedpyright on PATH"]
async fn basedpyright_python_end_to_end() {
    python_server_end_to_end("basedpyright").await;
}

/// Definition and diagnostics from `name` alone, in a project without configuration.
async fn python_server_end_to_end(name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("example.py");
    let source = "def greet(name: str) -> str:\n    return name\n\nresult = greet('Ada')\nbad: int = 'wrong'\n";
    std::fs::write(&path, source).unwrap();
    let mut python = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("python")).unwrap();
    python.language_servers.retain(|server| server.name == name);
    assert_eq!(python.language_servers.len(), 1);
    python.language_servers[0].fallback = false;
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![python]));
    let doc = DocId::next();
    mgr.did_open(doc, &path, &LanguageId::new("python"), 1, source);
    retry(&format!("{name} ready"), Duration::from_secs(30), || {
        let status = last_status(&events, name);
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
            panic!("{name} failed: {msg:?}");
        }
        async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;
    let defs = retry(&format!("{name} definition"), Duration::from_secs(30), || {
        let mgr = mgr.clone();
        async move { mgr.goto(doc, Pos::new(3, 10), GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
    })
    .await;
    assert_eq!(defs[0].path, path);
    assert_eq!(defs[0].range.start.line, 0);
    retry(&format!("{name} diagnostics"), Duration::from_secs(30), || {
        let found = events.lock().iter().any(
            |event| matches!(event, IdeEvent::Diagnostics { source, items, .. } if source == name && !items.is_empty()),
        );
        async move { found.then_some(()) }
    })
    .await;
}

/// Ruff next to basedpyright in a project configured for Ruff: its lint
/// diagnostics, the only formatter and the only Organize Imports and Fix All.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ruff and basedpyright on PATH"]
async fn ruff_next_to_basedpyright_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("pyproject.toml"), "[tool.ruff.lint]\nselect = [\"F\", \"I\"]\n").unwrap();
    let path = root.join("example.py");
    let source = "import sys\nimport os\n\nx  =  os.getcwd( )\n";
    std::fs::write(&path, source).unwrap();
    let mut python = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("python")).unwrap();
    python.language_servers.retain(|server| matches!(server.name.as_str(), "basedpyright" | "ruff"));
    assert_eq!(python.language_servers.len(), 2);
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![python]));
    let doc = DocId::next();
    mgr.did_open(doc, &path, &LanguageId::new("python"), 1, source);
    for name in ["basedpyright", "ruff"] {
        retry(name, Duration::from_secs(60), || {
            let status = last_status(&events, name);
            if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
                panic!("{name} failed: {msg:?}");
            }
            async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
        })
        .await;
    }
    // F401 (`sys` unused) and I001 (unsorted imports).
    let codes = retry("ruff diagnostics", Duration::from_secs(30), || {
        let codes: Option<Vec<String>> = events.lock().iter().rev().find_map(|e| match e {
            IdeEvent::Diagnostics { source, items, .. } if source == "ruff" && !items.is_empty() => {
                Some(items.iter().filter_map(|d| d.code.clone()).collect())
            }
            _ => None,
        });
        async move { codes }
    })
    .await;
    assert!(codes.iter().any(|c| c == "F401") && codes.iter().any(|c| c == "I001"), "{codes:?}");

    let options = ide_lsp::types::FormatOptions { tab_size: 4, insert_spaces: true, on_save: false, tool: None };
    let edits = mgr.format(doc, None, options).await.unwrap();
    assert!(!edits.is_empty() && edits.iter().all(|e| e.range.start.line == 3), "{edits:?}");

    let whole = Range::new(Pos::new(0, 0), Pos::new(4, 0));
    for kind in ["source.organizeImports", "source.fixAll"] {
        let actions = mgr.code_actions(doc, whole, vec![kind.into()]).await.unwrap();
        let kinds: Vec<&str> = actions.iter().filter_map(|a| a.kind.as_deref()).collect();
        assert_eq!(kinds, [format!("{kind}.ruff")], "{actions:?}");
        let action = mgr.resolve_code_action(doc, actions[0].clone()).await.unwrap();
        let edit = action.edit.expect("an edit");
        assert!(!edited_lines(&edit, &path).is_empty(), "{edit:?}");
    }
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires pyrefly on PATH"]
async fn pyrefly_python_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("example.py");
    let source = "def greet(name: str) -> str:\n    return name\n\nresult = greet('Ada')\nbad: int = 'wrong'\n";
    std::fs::write(&path, source).unwrap();
    // Pyrefly only reports type errors in projects with a Pyrefly configuration.
    std::fs::write(root.join("pyrefly.toml"), "").unwrap();
    let mut python = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("python")).unwrap();
    python.language_servers.retain(|server| server.name == "pyrefly");
    assert_eq!(python.language_servers.len(), 1);
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![python]));
    let doc = DocId::next();
    mgr.did_open(doc, &path, &LanguageId::new("python"), 1, source);
    retry("pyrefly ready", Duration::from_secs(30), || {
        let status = last_status(&events, "pyrefly");
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
            panic!("pyrefly failed: {msg:?}");
        }
        async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;
    let defs = retry("pyrefly definition", Duration::from_secs(30), || {
        let mgr = mgr.clone();
        async move { mgr.goto(doc, Pos::new(3, 10), GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
    })
    .await;
    assert_eq!(defs[0].path, path);
    assert_eq!(defs[0].range.start.line, 0);
    retry("pyrefly diagnostics", Duration::from_secs(30), || {
        let found = events.lock().iter().any(
            |event| matches!(event, IdeEvent::Diagnostics { source, items, .. } if source == "pyrefly" && !items.is_empty()),
        );
        async move { found.then_some(()) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires rust-analyzer"]
async fn rust_analyzer_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n")
        .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    let main = root.join("src/main.rs");
    std::fs::write(&main, MAIN_RS).unwrap();

    // `OPENIDEA_TEST_RUST_ANALYZER` overrides the binary (e.g. when the rustup proxy
    // has no rust-analyzer component for the default toolchain).
    let mut rust = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("rust")).unwrap();
    if let Ok(bin) = std::env::var("OPENIDEA_TEST_RUST_ANALYZER") {
        rust.language_servers[0].command = bin;
    }
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![rust]));
    let doc = DocId::next();
    mgr.did_open(doc, &main, &LanguageId::new("rust"), 1, MAIN_RS);
    retry("rust-analyzer ready", Duration::from_secs(60), || {
        let s = last_status(&events, "rust-analyzer");
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &s {
            panic!("rust-analyzer failed: {msg:?}");
        }
        async move { matches!(s, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;
    let servers = mgr.servers();
    assert_eq!(servers[0].root, root);

    // Hover over `add` in `add(p.x, p.y)` (line 12, col 12).
    let hover = retry("hover", Duration::from_secs(120), || {
        let mgr = mgr.clone();
        async move { mgr.hover(doc, Pos::new(12, 13), Default::default()).await.ok().flatten() }
    })
    .await;
    assert!(hover.contents.value.contains("fn add"), "{}", hover.contents.value);
    assert!(hover.contents.value.contains("Adds two numbers"));

    let defs = retry("definition", Duration::from_secs(60), || {
        let mgr = mgr.clone();
        async move { mgr.goto(doc, Pos::new(12, 13), GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
    })
    .await;
    assert_eq!(defs[0].path, main);
    assert_eq!(defs[0].range.start.line, 6);

    // Type `p.` on a new line inside main and complete fields.
    let insert_at = Pos::new(13, 0);
    mgr.did_change(
        doc,
        2,
        &[AppliedChange { range: Range::point(insert_at), text: "    p.\n".into() }],
        &|| unreachable!(),
    );
    let list = retry("completion", Duration::from_secs(60), || {
        let mgr = mgr.clone();
        async move {
            let list = mgr.completion(doc, Pos::new(13, 6), Some(".".into()), Default::default()).await.ok()?;
            list.items.iter().any(|i| i.label == "x").then_some(list)
        }
    })
    .await;
    let x = list.items.iter().find(|i| i.label == "x").unwrap();
    assert_eq!(x.replace_range.map(|r| r.start), Some(Pos::new(13, 6)));
    let resolved = mgr.resolve_completion(doc, x.clone()).await.unwrap();
    assert_eq!(resolved.label, "x");

    let symbols = mgr.document_symbols(doc).await.unwrap().unwrap();
    assert!(symbols.iter().any(|s| s.name == "add"));
    let tokens = mgr.semantic_tokens(doc).await.unwrap().unwrap();
    assert!(!tokens.data.is_empty() && tokens.data.len() % 5 == 0);

    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
    assert_eq!(last_status(&events, "rust-analyzer").unwrap().0, ServerStatus::Stopped);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires typescript-language-server"]
async fn typescript_language_server_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("tsconfig.json"), "{ \"compilerOptions\": { \"strict\": true } }").unwrap();
    let file = root.join("a.ts");
    let text =
        "export function greet(name: string): string {\n  return `hi ${name}`;\n}\nconst n: number = greet(\"x\");\n";
    std::fs::write(&file, text).unwrap();
    let server = LanguageServerConfig {
        name: "typescript-language-server".into(),
        command: "typescript-language-server".into(),
        args: vec!["--stdio".into()],
        env: Default::default(),
        requires_env: Vec::new(),
        root_markers: vec!["tsconfig.json".into()],
        require_root_marker: false,
        initialization_options: None,
        settings: None,
        install_hint: None,
        connect: None,
        fallback: false,
        replaces: Vec::new(),
        dynamic_documents: false,
        language_id: None,
        joins: None,
        files: Vec::new(),
        features: Vec::new(),
        code_action_kinds: Vec::new(),
        max_java: None,
        launch_error: None,
        tsserver_project: false,
        tsserver_project_extras: Default::default(),
        resync_on_configuration: false,
        ignored_progress_token_prefixes: vec![],
        display_name: None,
        pinned: None,
    };
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![lang("typescript", "ts", server)]));
    let doc = DocId::next();
    mgr.did_open(doc, &file, &LanguageId::new("typescript"), 1, text);

    let hover = retry("hover", Duration::from_secs(60), || {
        let mgr = mgr.clone();
        async move { mgr.hover(doc, Pos::new(3, 19), Default::default()).await.ok().flatten() }
    })
    .await;
    assert!(hover.contents.value.contains("greet"), "{}", hover.contents.value);

    let defs = mgr.goto(doc, Pos::new(3, 19), GotoKind::Definition).await.unwrap();
    assert_eq!(defs[0].path, file);
    assert_eq!(defs[0].range.start.line, 0);

    // Type error: string assigned to number.
    retry("diagnostics", Duration::from_secs(30), || {
        let found = events
            .lock()
            .iter()
            .any(|e| matches!(e, IdeEvent::Diagnostics { path, items, .. } if path == &file && !items.is_empty()));
        async move { found.then_some(()) }
    })
    .await;
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

const APP_VUE: &str = "<script setup lang=\"ts\">\nconst count: number = 1\n</script>\n\n<template>\n  <div>{{ count }}</div>\n</template>\n";

fn npm_server(tools: &Path, name: &str, bin: &str, init: Option<serde_json::Value>) -> LanguageServerConfig {
    LanguageServerConfig {
        name: name.into(),
        command: tools.join("node_modules/.bin").join(bin).to_string_lossy().into_owned(),
        args: vec!["--stdio".into()],
        env: Default::default(),
        requires_env: Vec::new(),
        root_markers: vec!["package.json".into()],
        require_root_marker: false,
        initialization_options: init.map(|v| toml::Value::try_from(v).unwrap()),
        settings: None,
        install_hint: None,
        connect: None,
        fallback: false,
        replaces: Vec::new(),
        dynamic_documents: false,
        language_id: None,
        joins: None,
        files: Vec::new(),
        features: Vec::new(),
        code_action_kinds: Vec::new(),
        max_java: None,
        launch_error: None,
        tsserver_project: false,
        tsserver_project_extras: Default::default(),
        resync_on_configuration: false,
        ignored_progress_token_prefixes: vec![],
        display_name: None,
        pinned: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires OPENIDEA_TEST_NPM_TOOLS (vtsls and typescript-language-server) and OPENIDEA_TEST_TS7 (native tsc)"]
async fn typescript_servers_distinguish_global_and_local_function_calls() {
    let tools = std::env::var_os("OPENIDEA_TEST_NPM_TOOLS").expect("set OPENIDEA_TEST_NPM_TOOLS");
    let tools = Path::new(&tools);
    let mut native = npm_server(tools, "typescript-7", "tsc", None);
    native.command = std::env::var("OPENIDEA_TEST_TS7").expect("set OPENIDEA_TEST_TS7");
    native.args.insert(0, "--lsp".into());

    let text = "function outer(x) { return x; }\nexport function run() {\n  function local() { return 1; }\n  return outer(local());\n}\n";
    for server in [
        native,
        npm_server(tools, "vtsls", "vtsls", None),
        npm_server(tools, "typescript-language-server", "typescript-language-server", None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
        std::fs::write(root.join("tsconfig.json"), r#"{"compilerOptions":{"allowJs":true}}"#).unwrap();
        let name = server.name.clone();
        let registry = LanguageRegistry::from_configs(vec![
            lang("typescript", "ts", server.clone()),
            lang("javascript", "js", server),
        ]);
        let (mgr, _) = manager(&root, registry);
        for (language, ext) in [("typescript", "ts"), ("javascript", "js")] {
            let file = root.join(format!("sample.{ext}"));
            std::fs::write(&file, text).unwrap();
            let doc = DocId::next();
            mgr.did_open(doc, &file, &LanguageId::new(language), 1, text);
            let tokens = retry(&format!("{name} {language} tokens"), Duration::from_secs(8), || async {
                mgr.semantic_tokens(doc).await.ok().flatten().filter(|t| !t.data.is_empty())
            })
            .await;
            let local = tokens.token_modifiers.iter().position(|m| m == "local").expect(&name);
            for (column, is_local) in [(9, false), (15, true)] {
                let token = tokens.data.as_chunks::<5>().0.iter().find(|t| t[0] == 3 && t[1] == column).unwrap();
                assert_eq!(tokens.token_types[token[3] as usize], "function", "{name} {language}");
                assert_eq!(token[4] & (1 << local) != 0, is_local, "{name} {language}:{column}");
            }
        }
        mgr.shutdown_all().await;
    }
}

/// Vue Language Server 3 in hybrid mode: its `tsserver/request`s go through the
/// client to vtsls with `@vue/typescript-plugin` (issue #25). Set
/// `OPENIDEA_TEST_NPM_TOOLS` to a dir with `npm i @vue/language-server typescript@6 @vtsls/language-server`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires @vue/language-server and @vtsls/language-server (OPENIDEA_TEST_NPM_TOOLS)"]
async fn vue_hybrid_mode_end_to_end() {
    let tools = std::path::PathBuf::from(std::env::var("OPENIDEA_TEST_NPM_TOOLS").expect("OPENIDEA_TEST_NPM_TOOLS"));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("package.json"), "{\"name\":\"app\",\"private\":true}").unwrap();
    std::fs::write(root.join("tsconfig.json"), "{\"compilerOptions\":{\"strict\":true},\"include\":[\"src/**/*\"]}")
        .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    let file = root.join("src/App.vue");
    std::fs::write(&file, APP_VUE).unwrap();

    let plugin = serde_json::json!({ "vtsls": { "tsserver": { "globalPlugins": [{
        "name": "@vue/typescript-plugin",
        "location": tools.join("node_modules/@vue/language-server").to_string_lossy(),
        "languages": ["vue"],
        "configNamespace": "typescript",
        "enableForWorkspaceTypeScriptVersions": true,
    }] } } });
    for with_vtsls in [false, true] {
        let mut vue = lang("vue", "vue", npm_server(&tools, "vue-language-server", "vue-language-server", None));
        if with_vtsls {
            vue.language_servers.push(npm_server(&tools, "vtsls", "vtsls", Some(plugin.clone())));
        }
        let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![vue]));
        let doc = DocId::next();
        mgr.did_open(doc, &file, &LanguageId::new("vue"), 1, APP_VUE);
        // `count` in `{{ count }}`.
        let pos = Pos::new(5, 12);
        if with_vtsls {
            let hover = retry("hover", Duration::from_secs(90), || {
                let mgr = mgr.clone();
                async move { mgr.hover(doc, pos, Default::default()).await.ok().flatten() }
            })
            .await;
            assert!(hover.contents.value.contains("count: number"), "{}", hover.contents.value);
        }
        retry("vue-language-server ready", Duration::from_secs(30), || {
            let s = last_status(&events, "vue-language-server");
            async move { matches!(s, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
        })
        .await;
        // Every request of vue-language-server waits for a tsserver answer (the
        // project info); without vtsls it is `null` and the server falls back.
        let symbols = tokio::time::timeout(Duration::from_secs(20), mgr.document_symbols(doc)).await;
        assert!(matches!(symbols, Ok(Ok(_))), "vue-language-server did not answer: {symbols:?}");
        let crashed = matches!(last_status(&events, "vue-language-server"), Some((ServerStatus::Crashed, _)));
        assert!(!crashed, "{:?}", last_status(&events, "vue-language-server"));
        tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
    }
}

/// JavaScript and TypeScript inlay hints with the bundled vtsls settings (#7326), as in WebStorm:
/// parameter names at literal and function arguments only, and inferred variable types. Set
/// `OPENIDEA_TEST_NPM_TOOLS` to a dir with `npm i @vtsls/language-server@0.3.0 typescript@6`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires @vtsls/language-server and typescript@6 (OPENIDEA_TEST_NPM_TOOLS)"]
async fn vtsls_parameter_hints_follow_webstorm() {
    let tools = std::path::PathBuf::from(std::env::var("OPENIDEA_TEST_NPM_TOOLS").expect("OPENIDEA_TEST_NPM_TOOLS"));
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    std::fs::write(root.join("package.json"), "{\"name\":\"app\",\"private\":true}").unwrap();
    let text = "function run(task: () => void, count: number, label?: string) {}\n\
                const n = 2;\n\
                run(function () {}, 2);\n\
                run(() => {}, n, 'x');\n\
                const total = n * 2;\n";
    std::fs::write(root.join("main.ts"), text).unwrap();
    let bundled = LanguageRegistry::load(None).unwrap();
    let bundled = bundled.get(&LanguageId::new("typescript")).unwrap().language_servers;
    let bundled = bundled.iter().find(|s| s.name == "vtsls").unwrap();
    let mut server = npm_server(&tools, "vtsls", "vtsls", None);
    server.initialization_options = bundled.initialization_options.clone();
    server.tsserver_project = true;
    let (mgr, _events) = manager(&root, LanguageRegistry::from_configs(vec![lang("typescript", "ts", server)]));
    let doc = DocId::next();
    mgr.did_open(doc, &root.join("main.ts"), &LanguageId::new("typescript"), 1, text);
    let range = Range::new(Pos::new(0, 0), Pos::new(5, 0));
    let hints = retry("inlay hints", Duration::from_secs(90), || {
        let mgr = mgr.clone();
        async move { mgr.inlay_hints(doc, range).await.ok().filter(|h| !h.is_empty()) }
    })
    .await;
    let mut labels: Vec<_> = hints.iter().map(|h| (h.position.line, h.label.trim().to_owned())).collect();
    labels.sort();
    // `run(function () {}, 2)`: both; `run(() => {}, n, 'x')`: not `count:` before the variable.
    assert_eq!(
        labels,
        [(2, "count:".into()), (2, "task:".into()), (3, "label:".into()), (3, "task:".into()), (4, ": number".into()),],
        "{hints:?}"
    );
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

/// vtsls' own commands (#6922): Go to Source Definition opens a library's JavaScript instead
/// of its `.d.ts`, Go to Project Configuration and Open TS Server Log answer with
/// `window/showDocument`, JSDoc `{@link}` in hovers is a `file://…#L1,1` link, and Move to File
/// suggests the project's files and moves a function with its imports in one applied edit. Set
/// `OPENIDEA_TEST_NPM_TOOLS` to a dir with `npm i @vtsls/language-server@0.3.0 typescript@6`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires @vtsls/language-server and typescript@6 (OPENIDEA_TEST_NPM_TOOLS)"]
async fn vtsls_commands_open_sources_configs_logs_and_move_to_file() {
    let tools = std::path::PathBuf::from(std::env::var("OPENIDEA_TEST_NPM_TOOLS").expect("OPENIDEA_TEST_NPM_TOOLS"));
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    for dir in ["src", "node_modules/greeting"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let files = [
        ("package.json", "{\"name\":\"app\",\"private\":true}"),
        ("tsconfig.json", "{\"files\":[],\"references\":[{\"path\":\"./src/tsconfig.app.json\"}]}"),
        (
            "src/tsconfig.app.json",
            "{\"compilerOptions\":{\"strict\":true,\"composite\":true,\"module\":\"ESNext\",\"moduleResolution\":\"Bundler\"},\"include\":[\"./**/*.ts\"]}",
        ),
        (
            "node_modules/greeting/package.json",
            "{\"name\":\"greeting\",\"main\":\"index.js\",\"types\":\"index.d.ts\"}",
        ),
        ("node_modules/greeting/index.d.ts", "export declare function shout(s: string): string;\n"),
        ("node_modules/greeting/index.js", "export function shout(s) {\n  return s.toUpperCase();\n}\n"),
        (
            "src/main.ts",
            "import { shout } from \"greeting\";\nimport { greet, Greeter } from \"./util\";\n\n/** Uses {@link Greeter} to say hello. */\nexport function hello(name: string) {\n  return shout(greet(name));\n}\n\nexport const g = new Greeter();\n",
        ),
        (
            "src/util.ts",
            "export class Greeter {\n  greet(name: string) {\n    return `Hello, ${name}`;\n  }\n}\n\nexport function greet(name: string) {\n  return new Greeter().greet(name);\n}\n",
        ),
        ("src/strings.ts", "export const upper = (s: string) => s.toUpperCase();\n"),
        ("src/app.ts", "import { greet } from \"./util\";\n\nconsole.log(greet(\"app\"));\n"),
    ];
    for (path, text) in files {
        std::fs::write(root.join(path), text).unwrap();
    }
    // The IDE's settings hook: Move to File on, a TypeScript 6 lib, the log on.
    let init = serde_json::json!({
        "vtsls": { "enableMoveToFileCodeAction": true, "autoUseWorkspaceTsdk": true },
        "typescript": {
            "tsdk": tools.join("node_modules/typescript/lib").to_string_lossy(),
            "tsserver": { "log": "verbose" },
        },
    });
    let ts = lang("typescript", "ts", npm_server(&tools, "vtsls", "vtsls", Some(init)));
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![ts]));
    let applied: Arc<Mutex<Vec<ide_core::WorkspaceEdit>>> = Arc::default();
    mgr.set_apply_edit_hook(Box::new({
        let applied = applied.clone();
        move |edit| {
            applied.lock().push(edit);
            true
        }
    }));
    let open = |path: &str| {
        let doc = DocId::next();
        let file = root.join(path);
        mgr.did_open(doc, &file, &LanguageId::new("typescript"), 1, &std::fs::read_to_string(&file).unwrap());
        doc
    };
    let (main, util) = (open("src/main.ts"), open("src/util.ts"));

    // `shout`: Go to Declaration is the `.d.ts`, Go to Source Definition the `.js`.
    let at = Pos::new(0, 10);
    // The syntax server answers with the import itself until the project is loaded.
    let dts = |d: &ide_core::Location| d.path.to_string_lossy().ends_with("greeting/index.d.ts");
    let declaration = retry("declaration", Duration::from_secs(90), || {
        let mgr = mgr.clone();
        async move { mgr.goto(main, at, GotoKind::Definition).await.ok().filter(|d| d.iter().any(dts)) }
    })
    .await;
    assert!(declaration.iter().all(dts), "{declaration:?}");
    let source = mgr.source_definition(main, at, Default::default()).await.unwrap();
    assert_eq!(source.len(), 1, "{source:?}");
    assert_eq!(*source[0].path, *root.join("node_modules/greeting/index.js"));
    assert_eq!(source[0].range.start, Pos::new(0, 16));

    let shown = |events: &Events, suffix: &str| {
        events
            .lock()
            .iter()
            .any(|e| matches!(e, IdeEvent::LspShowDocument { path: Some(path), .. } if path.to_string_lossy().ends_with(suffix)))
    };
    mgr.open_typescript_file(main, ide_lsp::types::TypeScriptFile::ProjectConfig).await.unwrap();
    retry("tsconfig.app.json shown", Duration::from_secs(10), || {
        let found = shown(&events, "src/tsconfig.app.json").then_some(());
        async move { found }
    })
    .await;
    mgr.open_typescript_file(main, ide_lsp::types::TypeScriptFile::ServerLog).await.unwrap();
    retry("tsserver.log shown", Duration::from_secs(10), || {
        let found = shown(&events, "tsserver.log").then_some(());
        async move { found }
    })
    .await;

    let hover = mgr.hover(main, Pos::new(4, 17), Default::default()).await.unwrap();
    let hover = format!("{hover:?}");
    assert!(hover.contains("src/util.ts#L1%2C1"), "{hover}");

    // Move to File on `greet`: tsserver suggests the other files, the move updates the importers.
    let caret = Pos::new(6, 16);
    let actions = mgr.code_actions(util, Range::new(caret, caret), vec!["refactor.move".into()]).await.unwrap();
    let command = actions
        .iter()
        .find_map(|a| a.command.clone().filter(|c| c.command == "_typescript.moveToFileRefactoring"))
        .unwrap_or_else(|| panic!("no Move to File: {actions:?}"));
    let targets = mgr.move_to_file_targets(util, command.clone(), Default::default()).await.unwrap();
    let strings = root.join("src/strings.ts");
    assert!(targets.contains(&strings) && targets.contains(&root.join("src/app.ts")), "{targets:?}");
    let mut moving = command;
    moving.arguments.push(serde_json::json!(strings));
    mgr.execute_command(util, moving).await.unwrap();
    let edits = applied.lock().clone();
    assert_eq!(edits.len(), 1, "{edits:?}");
    let edit = format!("{:?}", edits[0]);
    for file in ["src/util.ts", "src/strings.ts", "src/app.ts", "src/main.ts"] {
        assert!(edit.contains(&*root.join(file).to_string_lossy()), "{file}: {edit}");
    }
    assert!(edit.contains("export function greet(name: string)"), "{edit}");
    assert!(edit.contains("import { greet } from \\\"./strings\\\""), "{edit}");
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

const MDX_BUTTON: &str =
    "export function Button(props: { label: string }) {\n  return <button>{props.label}</button>;\n}\n";
const MDX_DOC: &str = "import { Button } from \"./Button\"\n\nexport const count = 2\n\n# Hello\n\n<Button label=\"hi\" />\n\n<Button label={count} />\n\n{count.toFixed()}\n";

/// The MDX Language Server with the `typescript.tsdk` the launcher adds. Set
/// `OPENIDEA_TEST_NPM_TOOLS` to a dir with `npm i @mdx-js/language-server
/// typescript@6 @types/react`; the project is created inside it, so that it
/// resolves the React types.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires @mdx-js/language-server, typescript and @types/react (OPENIDEA_TEST_NPM_TOOLS)"]
async fn mdx_language_server_end_to_end() {
    let tools = std::path::PathBuf::from(std::env::var("OPENIDEA_TEST_NPM_TOOLS").expect("OPENIDEA_TEST_NPM_TOOLS"));
    let dir = tempfile::tempdir_in(&tools).unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        "{\"compilerOptions\":{\"strict\":true,\"jsx\":\"react-jsx\",\"moduleResolution\":\"bundler\",\"module\":\"esnext\"},\"mdx\":{\"checkMdx\":true}}",
    )
    .unwrap();
    let (button, file) = (root.join("Button.tsx"), root.join("doc.mdx"));
    std::fs::write(&button, MDX_BUTTON).unwrap();
    std::fs::write(&file, MDX_DOC).unwrap();

    let mut mdx = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("mdx")).unwrap();
    let server = &mut mdx.language_servers[0];
    server.command = tools.join("node_modules/.bin/mdx-language-server").to_string_lossy().into_owned();
    let tsdk = tools.join("node_modules/typescript/lib").to_string_lossy().into_owned();
    server.initialization_options.as_mut().unwrap()["typescript"]
        .as_table_mut()
        .unwrap()
        .insert("tsdk".into(), toml::Value::String(tsdk));
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![mdx]));
    let doc = DocId::next();
    mgr.did_open(doc, &file, &LanguageId::new("mdx"), 1, MDX_DOC);

    // `Button` in `<Button label="hi" />`.
    let hover = retry("hover", Duration::from_secs(90), || {
        let mgr = mgr.clone();
        async move { mgr.hover(doc, Pos::new(6, 3), Default::default()).await.ok().flatten() }
    })
    .await;
    assert!(hover.contents.value.contains("label: string"), "{}", hover.contents.value);
    let defs = mgr.goto(doc, Pos::new(6, 3), GotoKind::Definition).await.unwrap();
    assert!(defs.iter().any(|d| d.path == button), "{defs:?}");

    // Members of `count` inside `{…}`, and the imported component in JSX.
    for (pos, label) in [(Pos::new(10, 7), "toFixed"), (Pos::new(6, 3), "Button")] {
        retry(label, Duration::from_secs(30), || {
            let mgr = mgr.clone();
            async move {
                let list = mgr.completion(doc, pos, None, Default::default()).await.ok()?;
                list.items.iter().any(|i| i.label == label).then_some(())
            }
        })
        .await;
    }

    // Markdown headings come from the server too (marksman skips `.mdx` by default).
    let symbols = mgr.document_symbols(doc).await.unwrap().unwrap();
    assert!(symbols.iter().any(|s| s.name.contains("Hello")), "{symbols:?}");

    // `label={count}`: number is not assignable to string.
    retry("prop type error", Duration::from_secs(60), || {
        let found = events.lock().iter().any(|e| {
            matches!(e, IdeEvent::Diagnostics { path, items, .. }
                if path == &file && items.iter().any(|d| d.range.start.line == 8 && d.message.contains("string")))
        });
        async move { found.then_some(()) }
    })
    .await;
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

const NG_APP_TS: &str = "import { Component } from '@angular/core';\n\n@Component({\n  selector: 'app-root',\n  templateUrl: './app.html',\n})\nexport class App {\n  title = 'demo';\n}\n";
const NG_APP_HTML: &str = "<h1>{{ title }}</h1>\n<p>{{ missing }}</p>\n";
const NG_INLINE_TS: &str = "import { Component } from '@angular/core';\n\n@Component({\n  selector: 'app-inline',\n  template: `<b>{{ count }}</b>`,\n})\nexport class Inline {\n  count = 1;\n}\n";

/// The lines `edit` changes in `path`, in order.
fn edited_lines(edit: &ide_core::WorkspaceEdit, path: &Path) -> Vec<u32> {
    let mut lines: Vec<u32> = edit
        .files
        .iter()
        .filter_map(|f| match f {
            ide_core::FileEdit::Edit { path: p, edits, .. } if p.to_path_buf() == path => {
                Some(edits.iter().map(|e| e.range.start.line))
            }
            _ => None,
        })
        .flatten()
        .collect();
    lines.sort();
    lines
}

/// The Angular Language Server next to vtsls, in an external and an inline
/// template. Set `OPENIDEA_TEST_NPM_TOOLS` to a dir with `npm i
/// @angular/language-server @vtsls/language-server @angular/core @angular/common
/// @angular/compiler rxjs`; the project is created inside it, so that it
/// resolves `@angular/core`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires @angular/language-server, @vtsls/language-server and @angular/core (OPENIDEA_TEST_NPM_TOOLS)"]
async fn angular_language_server_end_to_end() {
    let tools = std::path::PathBuf::from(std::env::var("OPENIDEA_TEST_NPM_TOOLS").expect("OPENIDEA_TEST_NPM_TOOLS"));
    let dir = tempfile::tempdir_in(&tools).unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("angular.json"), "{\"version\":1,\"projects\":{}}").unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        "{\"compilerOptions\":{\"strict\":true},\"angularCompilerOptions\":{\"strictTemplates\":true},\"include\":[\"src/**/*.ts\"]}",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("src/app")).unwrap();
    let app_ts = root.join("src/app/app.ts");
    let app_html = root.join("src/app/app.html");
    let inline_ts = root.join("src/app/inline.ts");
    for (path, text) in [(&app_ts, NG_APP_TS), (&app_html, NG_APP_HTML), (&inline_ts, NG_INLINE_TS)] {
        std::fs::write(path, text).unwrap();
    }

    // The built-in definitions, with vtsls and the Angular server, and the probe
    // locations the settings hook adds.
    let builtin = LanguageRegistry::load(None).unwrap();
    let probes = tools.join("node_modules/@angular/language-server").to_string_lossy().into_owned();
    let languages = ["typescript", "html"].map(|id| {
        let mut cfg = builtin.get(&LanguageId::new(id)).unwrap();
        cfg.language_servers.retain(|s| s.name == "angular-language-server" || s.name == "vtsls");
        for server in &mut cfg.language_servers {
            let bin = if server.name == "vtsls" { "vtsls" } else { "ngserver" };
            server.command = tools.join("node_modules/.bin").join(bin).to_string_lossy().into_owned();
        }
        let server = cfg.language_servers.iter_mut().find(|s| s.name == "angular-language-server").unwrap();
        server.args.extend(["--ngProbeLocations".into(), probes.clone(), "--tsProbeLocations".into(), probes.clone()]);
        cfg
    });
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(languages.to_vec()));
    let (html, ts, inline) = (DocId::next(), DocId::next(), DocId::next());
    mgr.did_open(ts, &app_ts, &LanguageId::new("typescript"), 1, NG_APP_TS);
    mgr.did_open(html, &app_html, &LanguageId::new("html"), 1, NG_APP_HTML);
    mgr.did_open(inline, &inline_ts, &LanguageId::new("typescript"), 1, NG_INLINE_TS);

    // `title` in `{{ title }}`.
    let hover = retry("hover", Duration::from_secs(90), || {
        let mgr = mgr.clone();
        async move { mgr.hover(html, Pos::new(0, 8), Default::default()).await.ok().flatten() }
    })
    .await;
    assert!(hover.contents.value.contains("title"), "{}", hover.contents.value);
    let defs = mgr.goto(html, Pos::new(0, 8), GotoKind::Definition).await.unwrap();
    assert_eq!(defs[0].path, app_ts);
    assert_eq!(defs[0].range.start.line, 7);

    // `missing` is no member of `App`.
    retry("template diagnostics", Duration::from_secs(60), || {
        let found = events
            .lock()
            .iter()
            .any(|e| matches!(e, IdeEvent::Diagnostics { path, items, .. } if path == &app_html && !items.is_empty()));
        async move { found.then_some(()) }
    })
    .await;

    // `count` in the inline template, which vtsls can't rename: renamed there
    // and in the class.
    let count = Pos::new(4, 20);
    let range = mgr.prepare_rename(inline, count).await.unwrap();
    assert_eq!(range, Some(Range::new(Pos::new(4, 19), Pos::new(4, 24))));
    let edit = mgr.rename(inline, count, "total".into(), Default::default()).await.unwrap().edit;
    assert_eq!(edited_lines(&edit, &inline_ts), [4, 7], "{edit:?}");

    // `title` in the class, which both servers rename: vtsls's edit and the
    // template's from the Angular server.
    let title = Pos::new(7, 3);
    let edit = mgr.rename(ts, title, "heading".into(), Default::default()).await.unwrap().edit;
    assert_eq!((edited_lines(&edit, &app_ts), edited_lines(&edit, &app_html)), (vec![7], vec![0]), "{edit:?}");
    // Its usage in the template, the declaration left out, from either file.
    for (doc, pos) in [(ts, title), (html, Pos::new(0, 8))] {
        let refs = mgr.references_streaming(doc, pos, false, false, true, Default::default(), None).await.unwrap();
        let found: Vec<(std::path::PathBuf, u32)> =
            refs.locations.iter().map(|l| (l.path.to_path_buf(), l.range.start.line)).collect();
        assert_eq!(found, [(app_html.clone(), 0)]);
    }
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

/// The Tailwind CSS server on `fixtures/tailwind-app` (Tailwind 4, `@theme` colours), with
/// the built-in definitions: class completion in JSX and `@apply`, hover with the generated
/// CSS, and the class conflict warning. Set `OPENIDEA_TEST_NPM_TOOLS` to a dir with
/// `npm i @tailwindcss/language-server`; the fixture's own `tailwindcss` isn't needed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires @tailwindcss/language-server (OPENIDEA_TEST_NPM_TOOLS)"]
async fn tailwindcss_language_server_end_to_end() {
    let tools = std::path::PathBuf::from(std::env::var("OPENIDEA_TEST_NPM_TOOLS").expect("OPENIDEA_TEST_NPM_TOOLS"));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/tailwind-app");
    for file in ["package.json", "index.html", "src/app.css", "src/App.tsx"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::copy(fixture.join(file), root.join(file)).unwrap();
    }
    let builtin = LanguageRegistry::load(None).unwrap();
    let languages = ["typescriptreact", "css"].map(|id| {
        let mut cfg = builtin.get(&LanguageId::new(id)).unwrap();
        cfg.language_servers.retain(|s| s.name == "tailwindcss-language-server");
        let bin = tools.join("node_modules/.bin/tailwindcss-language-server");
        cfg.language_servers[0].command = bin.to_string_lossy().into_owned();
        cfg
    });
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(languages.to_vec()));
    let (tsx, css) = (DocId::next(), DocId::next());
    let tsx_path = root.join("src/App.tsx");
    let css_path = root.join("src/app.css");
    let tsx_text = std::fs::read_to_string(&tsx_path).unwrap();
    let css_text = std::fs::read_to_string(&css_path).unwrap();
    mgr.did_open(tsx, &tsx_path, &LanguageId::new("typescriptreact"), 1, &tsx_text);
    mgr.did_open(css, &css_path, &LanguageId::new("css"), 1, &css_text);
    let at = |text: &str, needle: &str, offset: usize| {
        let (line, l) = text.lines().enumerate().find(|(_, l)| l.contains(needle)).unwrap();
        Pos::new(line as u32, (l.find(needle).unwrap() + offset) as u32)
    };

    // The project's own `@theme` colour, in `className` and after `@apply`.
    let in_class = at(&tsx_text, "className=\"flex flex-col", "className=\"".len());
    let in_apply = at(&css_text, "@apply rounded-md", "@apply ".len());
    for (doc, pos) in [(tsx, in_class), (css, in_apply)] {
        retry("class completion", Duration::from_secs(60), || {
            let mgr = mgr.clone();
            async move {
                let list = mgr.completion(doc, pos, None, Default::default()).await.ok()?;
                list.items.iter().any(|i| i.label == "bg-brand-500").then_some(())
            }
        })
        .await;
    }
    let hover = mgr.hover(tsx, at(&tsx_text, "bg-white", 1), Default::default()).await.unwrap().unwrap();
    assert!(hover.contents.value.contains("background-color"), "{}", hover.contents.value);
    let hover = mgr.hover(tsx, at(&tsx_text, "text-brand-700", 1), Default::default()).await.unwrap().unwrap();
    assert!(hover.contents.value.contains("--color-brand-700"), "{}", hover.contents.value);

    // `flex block`: both set `display`.
    retry("class conflict", Duration::from_secs(30), || {
        let found = events.lock().iter().any(|e| {
            matches!(e, IdeEvent::Diagnostics { path, items, .. }
                if path.ends_with("src/App.tsx")
                    && items.iter().any(|d| d.message.contains("applies the same CSS properties")))
        });
        async move { found.then_some(()) }
    })
    .await;
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

/// A notebook's code cells on basedpyright and Ruff (LSP 3.17 notebook sync): names flow from
/// earlier cells, IPython magics parse, and locations and diagnostics name the cells.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ruff and basedpyright on PATH"]
async fn basedpyright_and_ruff_serve_notebook_cells() {
    use ide_lsp::{NotebookCell, cell_uri};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let root = dunce::simplified(&root).to_path_buf();
    std::fs::write(root.join("pyproject.toml"), "[tool.ruff.lint]\nselect = [\"F\"]\n").unwrap();
    let path = root.join("analysis.ipynb");
    std::fs::write(&path, "{}").unwrap();
    let mut python = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("python")).unwrap();
    python.language_servers.retain(|server| matches!(server.name.as_str(), "basedpyright" | "ruff"));
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![python]));
    let cell = |id: &str, source: &str| NotebookCell { id: id.into(), source: source.into() };
    let first = "import os\nimport sys\n\ndef area(r: float) -> float:\n    return 3.14 * r * r\n";
    let second = "%matplotlib inline\nsize: int = area(2)\nos.pa";
    mgr.sync_notebook(&path, &LanguageId::new("python"), &[cell("first", first), cell("second", second)]);
    for name in ["basedpyright", "ruff"] {
        retry(name, Duration::from_secs(60), || {
            let status = last_status(&events, name);
            if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
                panic!("{name} failed: {msg:?}");
            }
            async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
        })
        .await;
    }
    let docs = mgr.notebook_cells(&path);
    let b = docs[1].doc;
    let (a_uri, b_uri) = (cell_uri(&path, "first"), cell_uri(&path, "second"));
    assert_eq!((docs[0].uri.as_str(), docs[1].uri.as_str()), (a_uri.as_str(), b_uri.as_str()));

    // `os`, imported in the first cell, completes in the second.
    let labels = retry("completion in a cell", Duration::from_secs(30), || {
        let mgr = mgr.clone();
        async move {
            let list = mgr.completion(b, Pos::new(2, 5), Some(".".into()), Default::default()).await.ok()?;
            let labels: Vec<String> = list.items.into_iter().map(|i| i.label).collect();
            labels.iter().any(|l| l == "path").then_some(labels)
        }
    })
    .await;
    assert!(labels.iter().any(|l| l == "path"), "{labels:?}");

    let hover = mgr.hover(b, Pos::new(1, 13), Default::default()).await.unwrap().expect("hover on `area`");
    assert!(
        hover.contents.value.contains("area") && hover.contents.value.contains("float"),
        "{}",
        hover.contents.value
    );

    let defs = mgr.goto(b, Pos::new(1, 13), GotoKind::Definition).await.unwrap();
    assert_eq!(defs.len(), 1, "{defs:?}");
    assert_eq!((defs[0].path.to_path_buf(), defs[0].range.start.line), (std::path::PathBuf::from(&a_uri), 3));

    let diagnostics = |source: &'static str, uri: String| {
        let events = events.clone();
        move || {
            let items = events.lock().iter().rev().find_map(|e| match e {
                IdeEvent::Diagnostics { path, source: s, items } if s == source && path.0 == Path::new(&uri) => {
                    Some(items.clone())
                }
                _ => None,
            });
            async move { items.filter(|items| !items.is_empty()) }
        }
    };
    // `float` is not assignable to `int`; the magic on line 0 is no error.
    let typed =
        retry("basedpyright cell diagnostics", Duration::from_secs(30), diagnostics("basedpyright", b_uri)).await;
    assert!(typed.iter().any(|d| d.range.start.line == 1), "{typed:?}");
    assert!(typed.iter().all(|d| d.range.start.line != 0), "{typed:?}");
    // F401: `sys` is unused.
    let linted = retry("ruff cell diagnostics", Duration::from_secs(30), diagnostics("ruff", a_uri)).await;
    assert!(linted.iter().any(|d| d.code.as_deref() == Some("F401") && d.range.start.line == 1), "{linted:?}");

    // An edit reaches both servers: the error is fixed.
    let fixed = "%matplotlib inline\nsize: float = area(2)\nos.path";
    mgr.sync_notebook(&path, &LanguageId::new("python"), &[cell("first", first), cell("second", fixed)]);
    retry("diagnostics after the fix", Duration::from_secs(30), || {
        let uri = cell_uri(&path, "second");
        let clear = events.lock().iter().rev().find_map(|e| match e {
            IdeEvent::Diagnostics { path, source, items } if source == "basedpyright" && path.0 == Path::new(&uri) => {
                Some(items.is_empty())
            }
            _ => None,
        });
        async move { (clear == Some(true)).then_some(()) }
    })
    .await;
    mgr.close_notebook(&path);
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

/// In a Drupal project Phoxite registers for the YAML files of its modules: it is sent a
/// `*.services.yml`, and answers there, though no YAML server is asked to.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires phoxite-lsp (OPENIDEA_TEST_PHOXITE_LSP) and its fixtures (OPENIDEA_TEST_PHOXITE_FIXTURES)"]
async fn phoxite_reads_the_yaml_of_a_drupal_project_it_registers_for() {
    let fixtures = std::env::var("OPENIDEA_TEST_PHOXITE_FIXTURES").expect("OPENIDEA_TEST_PHOXITE_FIXTURES");
    let root = Path::new(&fixtures).join("drupal-app").canonicalize().unwrap();
    let root = dunce::simplified(&root).to_path_buf();
    let registry = LanguageRegistry::load(None).unwrap();
    let mut php = registry.get(&LanguageId::new("php")).unwrap();
    php.language_servers.retain(|s| s.name == "phoxite");
    assert!(php.language_servers[0].dynamic_documents);
    if let Ok(bin) = std::env::var("OPENIDEA_TEST_PHOXITE_LSP") {
        php.language_servers[0].command = bin;
    }
    let mut yaml = registry.get(&LanguageId::new("yaml")).unwrap();
    yaml.language_servers.clear();
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![php, yaml]));
    let open = |relative: &str, language: &str| {
        let path = root.join(relative);
        let doc = DocId::next();
        mgr.did_open(doc, &path, &LanguageId::new(language), 1, &std::fs::read_to_string(&path).unwrap());
        doc
    };
    let services = open("modules/shop/shop.services.yml", "yaml");
    open("modules/shop/src/Catalog.php", "php");
    retry("phoxite ready", Duration::from_secs(30), || {
        let status = last_status(&events, "phoxite");
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
            panic!("phoxite failed: {msg:?}");
        }
        async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;
    // On `Prices` in `class: Drupal\shop\Prices`, once the project is indexed and found to be Drupal's.
    let defs = retry("the service's class", Duration::from_secs(90), || {
        let mgr = mgr.clone();
        async move { mgr.goto(services, Pos::new(5, 26), GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
    })
    .await;
    assert_eq!(Path::new(&*defs[0].path).file_name().unwrap(), "Prices.php", "{defs:?}");
    mgr.shutdown_all().await;
}

/// Phoxite as the project's PHP server also reads its Twig templates: a template opened
/// before any PHP file starts it, as a `twig` document, and it answers there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires phoxite-lsp on PATH (or OPENIDEA_TEST_PHOXITE_LSP)"]
async fn phoxite_serves_the_twig_templates_of_the_project_it_serves_php_in() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("templates/blog")).unwrap();
    std::fs::write(root.join("composer.json"), r#"{"require":{"symfony/framework-bundle":"^7.0"}}"#).unwrap();
    let base = root.join("templates").join("base.html.twig");
    std::fs::write(&base, "<main>{% block body %}{% endblock %}</main>\n").unwrap();
    let path = root.join("templates").join("blog").join("show.html.twig");
    let source = "{% extends 'base.html.twig' %}\n{% block body %}<h1>{{ title }}</h1>{% endblock %}\n";
    std::fs::write(&path, source).unwrap();
    let registry = LanguageRegistry::load(None).unwrap();
    let twig = registry.detect(&path, None);
    assert_eq!(twig.as_str(), "twig");
    // Phoxite alone, as when the other PHP servers are not installed.
    let languages = ["php", "twig"].map(|id| {
        let mut language = registry.get(&LanguageId::new(id)).unwrap();
        language.language_servers.retain(|s| s.name == "phoxite");
        assert_eq!(language.language_servers.len(), 1, "{id}");
        if let Ok(bin) = std::env::var("OPENIDEA_TEST_PHOXITE_LSP") {
            language.language_servers[0].command = bin;
        }
        language
    });
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(languages.to_vec()));
    let doc = DocId::next();
    mgr.did_open(doc, &path, &twig, 1, source);
    retry("phoxite ready", Duration::from_secs(30), || {
        let status = last_status(&events, "phoxite");
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
            panic!("phoxite failed: {msg:?}");
        }
        async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;
    // On `base.html.twig` in `extends`.
    let defs = retry("the extended template", Duration::from_secs(60), || {
        let mgr = mgr.clone();
        async move { mgr.goto(doc, Pos::new(0, 15), GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
    })
    .await;
    assert_eq!(Path::new(&*defs[0].path).file_name(), base.file_name(), "{defs:?}");
    mgr.shutdown_all().await;
}

/// Intelephense serves a Blade view as the PHP document it knows: it starts for one opened
/// before any PHP file, and answers there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires intelephense on PATH"]
async fn intelephense_reads_a_blade_view_as_php() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let root = dunce::simplified(&root).to_path_buf();
    std::fs::create_dir_all(root.join("resources/views")).unwrap();
    std::fs::write(root.join("composer.json"), "{}").unwrap();
    let path = root.join("resources").join("views").join("home.blade.php");
    let source = "<?php function greet(string $name): string { return $name; } ?>
<p><?= greet('a') ?></p>
";
    std::fs::write(&path, source).unwrap();
    let registry = LanguageRegistry::load(None).unwrap();
    let blade = registry.detect(&path, None);
    assert_eq!(blade.as_str(), "blade");
    let mut language = registry.get(&blade).unwrap();
    language.language_servers.retain(|s| s.name == "intelephense");
    assert_eq!(language.language_servers[0].language_id.as_deref(), Some("php"));
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![language]));
    let doc = DocId::next();
    mgr.did_open(doc, &path, &blade, 1, source);
    retry("intelephense ready", Duration::from_secs(30), || {
        let status = last_status(&events, "intelephense");
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
            panic!("intelephense failed: {msg:?}");
        }
        async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;
    // On the `greet` call in the PHP echo tag: Blade's own `{{ }}` is markup to it.
    let defs = retry("the function", Duration::from_secs(60), || {
        let mgr = mgr.clone();
        async move { mgr.goto(doc, Pos::new(1, 8), GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
    })
    .await;
    assert_eq!(defs[0].range.start.line, 0, "{defs:?}");
    mgr.shutdown_all().await;
}

/// Indented Sass through the built-in `sass` definition: completion, Go to
/// Declaration and hover across `@use`, and syntax errors as diagnostics.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires some-sass-language-server on PATH"]
async fn some_sass_indented_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let theme = root.join("_theme.sass");
    std::fs::write(
        &theme,
        "/// Brand colour\n$brand: #336699\n\n/// Rounded corners\n@mixin rounded($r: 4px)\n  border-radius: $r\n",
    )
    .unwrap();
    let main = root.join("main.sass");
    let source = "@use \"theme\"\n\n.button\n  color: theme.$brand\n  +theme.rounded(2px)\n";
    std::fs::write(&main, source).unwrap();
    let sass = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("sass")).unwrap();
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![sass]));
    let doc = DocId::next();
    mgr.did_open(doc, &main, &LanguageId::new("sass"), 1, source);
    let name = "some-sass-language-server";
    retry("some-sass ready", Duration::from_secs(30), || {
        let status = last_status(&events, name);
        if let Some((ServerStatus::Crashed | ServerStatus::Missing | ServerStatus::Misconfigured, msg)) = &status {
            panic!("some-sass failed: {msg:?}");
        }
        async move { matches!(status, Some((ServerStatus::Ready | ServerStatus::Busy, _))).then_some(()) }
    })
    .await;

    // `theme.$brand` and the `+theme.rounded` mixin, both in `_theme.sass`.
    for (pos, line) in [(Pos::new(3, 17), 1), (Pos::new(4, 10), 4)] {
        let defs = retry("definition", Duration::from_secs(30), || {
            let mgr = mgr.clone();
            async move { mgr.goto(doc, pos, GotoKind::Definition).await.ok().filter(|d| !d.is_empty()) }
        })
        .await;
        assert_eq!((defs[0].path.to_path_buf(), defs[0].range.start.line), (theme.clone(), line), "{pos:?}");
    }
    // The `@use` path is a document link, which Go to Declaration follows.
    let links = mgr.document_links(doc).await.unwrap();
    assert!(
        links
            .iter()
            .any(|l| l.range.start.line == 0 && l.path.as_ref().map(|p| p.to_path_buf()) == Some(theme.clone())),
        "{links:?}"
    );
    let hover = mgr.hover(doc, Pos::new(3, 17), Default::default()).await.unwrap().unwrap();
    assert!(hover.contents.value.contains("#336699") && hover.contents.value.contains("Brand colour"));
    let hover = mgr.hover(doc, Pos::new(4, 10), Default::default()).await.unwrap().unwrap();
    assert!(hover.contents.value.contains("Rounded corners"), "{}", hover.contents.value);

    // `$` lists the module's variables, `+` its mixins.
    let edited = format!("{source}  margin: theme.$\n  +theme.\n");
    mgr.did_change(
        doc,
        2,
        &[AppliedChange { range: Range::point(Pos::new(5, 0)), text: edited[source.len()..].into() }],
        &|| unreachable!(),
    );
    let labels = |list: ide_lsp::types::CompletionList| list.items.into_iter().map(|i| i.label).collect::<Vec<_>>();
    let vars = labels(mgr.completion(doc, Pos::new(5, 16), Some("$".into()), Default::default()).await.unwrap());
    assert!(vars.iter().any(|l| l.contains("$brand")), "{vars:?}");
    let mixins = labels(mgr.completion(doc, Pos::new(6, 9), Some(".".into()), Default::default()).await.unwrap());
    assert!(mixins.iter().any(|l| l.contains("rounded")), "{mixins:?}");

    let errors = retry("diagnostics", Duration::from_secs(30), || {
        let found = events.lock().iter().rev().find_map(|event| match event {
            IdeEvent::Diagnostics { source, items, .. } if source == name && !items.is_empty() => Some(items.clone()),
            _ => None,
        });
        async move { found }
    })
    .await;
    assert!(errors.iter().any(|d| d.range.start.line >= 5), "{errors:?}");
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}

/// Project and Libraries with java-analyzer: a library class used by other classes of its
/// jar (a Minecraft screen registered by `MenuScreens`), by name and through a subclass.
/// Needs a java-analyzer that announces `java-analyzer/findUsagesInLibraries`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires OPENIDEA_TEST_JAVA_ANALYZER (with findUsagesInLibraries), javac and jar on PATH"]
async fn java_analyzer_finds_usages_in_libraries() {
    let analyzer = std::env::var("OPENIDEA_TEST_JAVA_ANALYZER").expect("set OPENIDEA_TEST_JAVA_ANALYZER");
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    write("lib-src/demo/Screen.java", "package demo;\npublic class Screen {\n  public void draw() {}\n}\n");
    write("lib-src/demo/Furnace.java", "package demo;\npublic class Furnace extends Screen {}\n");
    write(
        "lib-src/demo/Menus.java",
        "package demo;\npublic class Menus {\n  static final Object FURNACE = (Runnable) Screen::new;\n}\n",
    );
    write(
        "lib-src/demo/Kitchen.java",
        "package demo;\npublic class Kitchen {\n  void cook(Furnace f) { f.draw(); }\n}\n",
    );
    let source = "package app;\nimport demo.Screen;\nclass App {\n  void run(Screen s) { s.draw(); }\n}\n";
    let app = write("src/app/App.java", source);
    write("java-analyzer.toml", "[[module]]\nname = \"app\"\nsources = [\"src\"]\nclasspath = [\"lib/*.jar\"]\n");
    std::fs::create_dir(root.join("lib")).unwrap();
    let run = |command: &mut std::process::Command| assert!(command.current_dir(&root).status().unwrap().success());
    run(std::process::Command::new("javac")
        .args(["-d", "classes"])
        .args(["Screen", "Furnace", "Menus", "Kitchen"].map(|name| format!("lib-src/demo/{name}.java"))));
    run(std::process::Command::new("jar").args(["--create", "--file", "lib/demo.jar", "-C", "classes", "."]));

    let mut java = LanguageRegistry::load(None).unwrap().get(&LanguageId::new("java")).unwrap();
    java.language_servers.retain(|s| s.name == "java-analyzer");
    java.language_servers[0].command = analyzer;
    let (mgr, events) = manager(&root, LanguageRegistry::from_configs(vec![java]));
    let doc = DocId::next();
    mgr.did_open(doc, &app, &LanguageId::new("java"), 1, source);
    retry("java-analyzer ready", Duration::from_secs(60), || {
        let status = last_status(&events, "java-analyzer");
        async move { matches!(status, Some((ServerStatus::Ready, _))).then_some(()) }
    })
    .await;
    let usages = |doc, pos, libraries| {
        let mgr = &mgr;
        async move {
            let found =
                mgr.references_streaming(doc, pos, false, true, libraries, Default::default(), None).await.unwrap();
            let mut files: Vec<String> =
                found.locations.iter().map(|l| l.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
            files.sort();
            files.dedup();
            (files, found.libraries_skipped)
        }
    };
    let class = Pos::new(3, source.lines().nth(3).unwrap().find("Screen").unwrap() as u32);
    let method = Pos::new(3, source.lines().nth(3).unwrap().find("draw").unwrap() as u32);
    let project = retry("project usages", Duration::from_secs(60), || async {
        let found = usages(doc, class, false).await;
        (!found.0.is_empty()).then_some(found)
    })
    .await;
    assert_eq!(project, (vec!["App.java".to_owned()], true));
    let (files, skipped) = usages(doc, class, true).await;
    assert!(!skipped);
    assert!(["App.java", "Furnace.java", "Menus.java"].iter().all(|f| files.iter().any(|x| x == f)), "{files:?}");
    let (files, _) = usages(doc, method, true).await;
    assert!(["App.java", "Kitchen.java"].iter().all(|f| files.iter().any(|x| x == f)), "{files:?}");
    // The classes opened for a search are closed again.
    assert_eq!(usages(doc, class, false).await.0, ["App.java"]);

    // Asked from the library class itself, which belongs to no module.
    let found = mgr.goto(doc, class, GotoKind::Definition).await.unwrap();
    let screen = found[0].path.to_path_buf();
    let text = std::fs::read_to_string(&screen).unwrap();
    let in_library = DocId::next();
    mgr.did_open(in_library, &screen, &LanguageId::new("java"), 1, &text);
    let (line, column) = text.lines().enumerate().find_map(|(i, l)| Some((i, l.find("class Screen")? + 6))).unwrap();
    let (files, _) = usages(in_library, Pos::new(line as u32, column as u32), true).await;
    assert!(files.iter().any(|f| f == "Menus.java"), "{files:?}");
    tokio::time::timeout(Duration::from_secs(10), mgr.shutdown_all()).await.unwrap();
}
