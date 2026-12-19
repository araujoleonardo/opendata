//! Window-owned plugin operations. Instance reclamation does not end them.
use super::api::{PluginApi, PromptEntry, Waiter};
use super::{CommandAnswer, EventQueue, PluginEvent, PluginHost, WindowRequest};
use ide_core::{CancellationToken, IdeError, IdeResult};
use ide_plugin::{ContentTab, ContentTabReply, HostError, WorkbenchEvent, validate_diff, validate_label};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(super) struct Operation {
    pub plugin: String,
    pub client: String,
    pub kind: OperationKind,
    pub root: Option<std::path::PathBuf>,
    pub started: bool,
    pub closed: bool,
    pub terminal: Option<(std::sync::Weak<crate::Host>, ide_core::TerminalId)>,
}

pub(super) struct ActivePluginRun {
    pub plugin: String,
    pub client: String,
    pub run_id: ide_core::RunId,
    pub killed: bool,
}

pub(super) enum OperationKind {
    Terminal { key: String, command: ide_plugin::ProcessCommand },
}

fn body(value: &str) -> Result<(), HostError> {
    if value.encode_utf16().count() > 1 << 20 || value.contains('\0') {
        return Err(HostError::Invalid("content too large or contains NUL".into()));
    }
    Ok(())
}
pub(super) fn validate_tab(tab: &ContentTab) -> Result<(), HostError> {
    validate_label(&tab.key, 128)?;
    validate_label(&tab.title, 256)?;
    body(&tab.content)?;
    if let Some(name) = &tab.file_name {
        validate_label(name, 256)?;
        if name.contains(['/', '\\']) {
            return Err(HostError::Invalid("file-name cannot contain separators".into()));
        }
    }
    if let Some(language) = &tab.language {
        validate_label(language, 64)?;
    }
    if tab.actions.len() > 16 || tab.actions.iter().filter(|a| a.save).count() > 1 {
        return Err(HostError::Invalid("at most 16 actions and one Save action".into()));
    }
    let mut ids = std::collections::BTreeSet::new();
    for action in &tab.actions {
        validate_label(&action.id, 64)?;
        validate_label(&action.label, 128)?;
        if !ids.insert(&action.id) {
            return Err(HostError::Invalid("duplicate action id".into()));
        }
        if let Some(icon) = &action.icon {
            validate_label(icon, 128)?;
        }
    }
    Ok(())
}
pub(super) fn validate_reply(reply: &ContentTabReply) -> Result<(), HostError> {
    if let Some(content) = &reply.content {
        body(content)?;
    }
    if reply.status.as_ref().is_some_and(|s| s.len() > 512) || reply.error.as_ref().is_some_and(|s| s.len() > 1024) {
        return Err(HostError::Invalid("content status or error too long".into()));
    }
    if let Some(diff) = &reply.diff {
        validate_diff(diff)?;
    }
    Ok(())
}

impl PluginApi {
    pub(super) fn new_operation(&self, client: &str, kind: OperationKind) -> Result<String, HostError> {
        let closed = self.shared.closed_clients.lock();
        let blocked = self.shared.prompts_blocked.lock();
        if closed.contains(client) || blocked.contains(self.pkg.id()) {
            return Err(HostError::Cancelled);
        }
        let mut operations = self.shared.operations.lock();
        if operations.values().filter(|o| o.plugin == self.pkg.id()).count() >= 32 {
            return Err(HostError::Invalid("at most 32 active operations".into()));
        }
        let id = format!("plugin-op-{}", self.shared.next_prompt.fetch_add(1, Ordering::Relaxed));
        operations.insert(
            id.clone(),
            Operation {
                plugin: self.pkg.id().into(),
                client: client.into(),
                kind,
                root: self.shared.project_of(client),
                started: false,
                closed: false,
                terminal: None,
            },
        );
        Ok(id)
    }
    pub(super) fn window_request(
        &self,
        client: &str,
        request: WindowRequest,
        cancel: &CancellationToken,
        timeout: Duration,
    ) -> Result<Option<String>, HostError> {
        self.window_request_until(client, request, cancel, timeout, || false)
    }

    pub(super) fn window_request_until(
        &self,
        client: &str,
        request: WindowRequest,
        cancel: &CancellationToken,
        timeout: Duration,
        project_closed: impl Fn() -> bool,
    ) -> Result<Option<String>, HostError> {
        let id = self.shared.next_prompt.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        {
            let closed = self.shared.closed_clients.lock();
            let blocked = self.shared.prompts_blocked.lock();
            if closed.contains(client) || blocked.contains(self.pkg.id()) || project_closed() {
                return Err(HostError::Cancelled);
            }
            self.shared.prompts.lock().insert(
                id,
                PromptEntry { plugin: self.pkg.id().into(), client: client.into(), answer: Waiter::Command(tx) },
            );
        }
        self.shared.sink.emit(
            Some(client),
            PluginEvent::WindowRequest { plugin_id: self.pkg.id().into(), request_id: id.to_string(), request },
        );
        let deadline = Instant::now() + timeout;
        loop {
            let answer = rx.recv_timeout(Duration::from_millis(20));
            if project_closed() {
                self.shared.prompts.lock().remove(&id);
                return Err(HostError::Cancelled);
            }
            match answer {
                Ok(CommandAnswer::Value(value)) => return Ok(value),
                Ok(CommandAnswer::NotFound) => return Err(HostError::NotFound("window service unavailable".into())),
                Ok(CommandAnswer::Failed(error)) => return Err(HostError::Failed(error)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    if !cancel.is_cancelled() && Instant::now() < deadline => {}
                Err(_) => {
                    self.shared.prompts.lock().remove(&id);
                    return Err(HostError::Cancelled);
                }
            }
        }
    }
}

impl PluginHost {
    /// The launcher alone may finish its operation; duplicate and foreign reports are ignored.
    pub fn finish_operation(&self, client: &str, id: &str, status: Option<i32>, stopped: bool) -> bool {
        let operation = {
            let mut operations = self.shared.operations.lock();
            if !operations.get(id).is_some_and(|op| op.client == client) {
                return false;
            }
            operations.remove(id).unwrap()
        };
        let event = match operation.kind {
            OperationKind::Terminal { key, .. } => WorkbenchEvent::TerminalExited(ide_plugin::TerminalExited {
                id: id.into(),
                key,
                status,
                closed: stopped,
            }),
        };
        self.post_owned_event(&operation.plugin, client, event);
        true
    }
    /// Content actions bypass subscriptions, just like completions of owned operations.
    pub fn content_tab_action(
        &self,
        client: &str,
        plugin: &str,
        action: ide_plugin::ContentTabAction,
    ) -> IdeResult<()> {
        let tabs = self.shared.content_tabs.lock();
        let tab = tabs
            .get(&(plugin.into(), client.into(), action.key.clone()))
            .ok_or_else(|| IdeError::not_found("unknown content tab"))?;
        if !tab.actions.iter().any(|a| a.id == action.action) {
            return Err(IdeError::invalid("unknown content action"));
        }
        body(&action.content).map_err(|e| IdeError::invalid(e.to_string()))?;
        validate_label(&action.request_id, 128).map_err(|e| IdeError::invalid(e.to_string()))?;
        drop(tabs);
        let mut pending = self.shared.content_requests.lock();
        pending.retain(|_, (_, created)| created.elapsed() < Duration::from_secs(15));
        if pending.keys().filter(|(p, w, _)| p == plugin && w == client).count() >= 32 {
            return Err(IdeError::invalid("too many pending content actions"));
        }
        pending.insert((plugin.into(), client.into(), action.request_id.clone()), (action.key.clone(), Instant::now()));
        drop(pending);
        self.post_owned_event(plugin, client, WorkbenchEvent::ContentTabAction(action));
        Ok(())
    }
    pub(super) fn post_owned_event(&self, plugin: &str, client: &str, event: WorkbenchEvent) {
        if self.shared.client_closed(client) {
            return;
        }
        let now = Instant::now();
        let mut queues = self.queues.lock();
        let queue = queues.entry((plugin.into(), Some(client.into()))).or_insert_with(|| EventQueue {
            since: now,
            last_event: now,
            events: Vec::new(),
            files_source: None,
        });
        queue.last_event = now;
        queue.events.push(event);
    }
}

/// Dynamic configurations opt in with marker files, just like static detectors.
pub(super) fn configurations_declaration(
    pkg: &ide_extension::Package,
    value: toml::Value,
) -> Result<ide_extension::UiDecl, String> {
    #[derive(serde::Deserialize, serde::Serialize)]
    #[serde(deny_unknown_fields)]
    struct Decl {
        files: Vec<String>,
    }
    pkg.manifest.needs_api("contributes.runConfigurations", 4)?;
    let decl: Decl = ide_extension::decode("runConfigurations", value)?;
    if pkg.manifest.wasm.is_none() || decl.files.is_empty() || decl.files.len() > 16 {
        return Err("runConfigurations needs code and 1-16 marker files".into());
    }
    for file in &decl.files {
        ide_extension::check_relative(std::path::Path::new(file), "files")?;
    }
    Ok(ide_extension::UiDecl::new(
        serde_json::to_string(&decl.files).unwrap(),
        "Run configurations",
        serde_json::to_value(decl).unwrap(),
    ))
}

impl PluginHost {
    /// Refreshes configuration exports on the same listing path as static detectors.
    pub fn refresh_run_configurations(&self, root: &std::path::Path) {
        if !self.shared.workspace().is_some_and(|w| w.trusted(root)) {
            return;
        }
        let plugins = self.plugins.read();
        let owners: std::collections::BTreeSet<_> = self
            .ui
            .items("runConfigurations", None)
            .into_iter()
            .filter(|d| {
                plugins.get(&d.plugin_id).is_some_and(|p| p.dev_root.as_deref().is_none_or(|r| r == root))
                    && d.decl["files"]
                        .as_array()
                        .is_some_and(|files| files.iter().filter_map(|f| f.as_str()).any(|f| root.join(f).is_file()))
            })
            .map(|d| d.plugin_id)
            .collect();
        drop(plugins);
        self.shared.run_configurations.write().retain(|(p, r), _| r != root || owners.contains(p));
        for plugin in owners {
            let project = root.to_path_buf();
            let invocation = ide_plugin::Invocation { workspace_root: Some(project.clone()), ..Default::default() };
            let result = self.code_call(&plugin, invocation, "run-configurations", |rt, ctx| {
                rt.run_configurations(
                    ctx.workspace_root.unwrap().to_string_lossy().into_owned(),
                    Duration::from_secs(2),
                )
            });
            let Ok(items) = result else { continue };
            if let Err(error) = validate_configurations(root, &items) {
                tracing::warn!(%plugin, %error, "invalid run configurations");
                continue;
            }
            self.shared.run_configurations.write().insert((plugin, project), items);
        }
    }
    /// Resolves only an owned plugin test configuration in the client's trusted project.
    fn test_configuration(
        &self,
        client: &str,
        _config: &str,
    ) -> IdeResult<Option<(std::path::PathBuf, String, String)>> {
        let root = self.shared.project_of(client).ok_or_else(|| IdeError::not_found("no project"))?;
        if !self.shared.workspace().is_some_and(|w| w.trusted(&root)) {
            return Err(IdeError::invalid("project is not trusted"));
        }
        Ok(None)
    }

    /// Derives replacement argv for a user action, under the command budget.
    pub fn select_tests(&self, client: &str, config: &str, tests: Vec<Vec<String>>) -> IdeResult<Option<Vec<String>>> {
        if tests.is_empty()
            || tests.len() > 10000
            || tests.iter().any(|p| p.is_empty() || p.len() > 128)
            || serde_json::to_vec(&tests).is_ok_and(|b| b.len() > 4 << 20)
        {
            return Ok(None);
        }
        let Some((root, owner, id)) = self.test_configuration(client, config)? else { return Ok(None) };
        let plugin = self.get(&owner)?;
        let (actor, activated) = self.ensure_active(&plugin, None)?;
        if activated {
            self.changed();
        }
        let invocation = ide_plugin::Invocation { workspace_root: Some(root), ..Default::default() };
        // A user action, not the edit path: allow the command budget (a cold instance may be compiling).
        let timeout = self.limits.timeout;
        let started = Instant::now();
        let result = actor.call(Some(timeout), move |rt| rt.select_tests(id, tests, invocation, timeout));
        let args = self.finish_provider_call(&plugin, &actor, started, result).flatten();
        Ok(args.filter(|args| args.len() <= 10000 && args.iter().map(String::len).sum::<usize>() <= 4 << 20))
    }

    /// Parses a bounded batch under the editor-provider soft/hard budgets.
    pub fn parse_test_results(
        &self,
        client: &str,
        config: &str,
        chunk: String,
    ) -> IdeResult<Option<Vec<ide_plugin::PluginTestEvent>>> {
        if chunk.len() > 64 << 10 {
            return Err(IdeError::invalid("test output batch too large"));
        }
        let Some((root, owner, id)) = self.test_configuration(client, config)? else { return Ok(None) };
        let plugin = self.get(&owner)?;
        let (actor, activated) = self.ensure_active(&plugin, None)?;
        if activated {
            self.changed();
        }
        let invocation = ide_plugin::Invocation { workspace_root: Some(root.clone()), ..Default::default() };
        let (id, hard) = (id.to_owned(), self.limits.edit_hard);
        let started = Instant::now();
        let result =
            actor.call(Some(self.limits.edit_soft), move |rt| rt.parse_test_results(id, chunk, invocation, hard));
        let mut events = self.finish_provider_call(&plugin, &actor, started, result);
        if let Some(events) = &mut events {
            if serde_json::to_vec(&*events).is_ok_and(|b| b.len() > 4 << 20) {
                return Ok(None);
            }
            for event in events {
                let location = match event {
                    ide_plugin::PluginTestEvent::SuiteStarted(v) | ide_plugin::PluginTestEvent::TestStarted(v) => {
                        v.location.as_mut()
                    }
                    ide_plugin::PluginTestEvent::Failed(v) => v.location.as_mut(),
                    _ => None,
                };
                if let Some(location) = location {
                    let Ok(path) = ide_plugin::resolve_new_in_root(&root, &location.path.to_string_lossy()) else {
                        return Ok(None);
                    };
                    if location.range.end < location.range.start {
                        return Ok(None);
                    }
                    location.path = path;
                }
            }
        }
        Ok(events)
    }
}

fn validate_configurations(
    root: &std::path::Path,
    items: &[ide_plugin::PluginRunConfiguration],
) -> Result<(), HostError> {
    let mut ids = std::collections::BTreeSet::new();
    if items.len() > 1000 || serde_json::to_vec(items).is_ok_and(|b| b.len() > 4 << 20) {
        return Err(HostError::Invalid("too many run configurations".into()));
    }
    for c in items {
        ide_extension::validate_item_id(&c.id, "run configuration id").map_err(HostError::Invalid)?;
        validate_label(&c.name, 128)?;
        if !ids.insert(&c.id)
            || c.program.is_empty()
            || c.program.len() > 256
            || c.program.contains(char::is_whitespace)
            || c.args.len() > 256
            || c.args.iter().any(|a| a.len() > 4096 || a.contains('\0'))
        {
            return Err(HostError::Invalid("invalid run configuration".into()));
        }
        if let Some(cwd) = &c.cwd {
            ide_plugin::resolve_new_in_root(root, cwd).map_err(HostError::Invalid)?;
        }
        if c.test && c.output_mode == ide_plugin::PluginOutputMode::Pty {
            return Err(HostError::Invalid("test configurations cannot emulate a terminal".into()));
        }
        validate_env(&c.env)?;
        validate_debugger(c.debugger.as_ref())?;
    }
    Ok(())
}

/// Like `process` commands, a configuration only adds variables: one the IDE's own
/// environment has (`PATH`, …) would change what the approved program runs.
fn validate_env(env: &[(String, String)]) -> Result<(), HostError> {
    if env.len() > 64 {
        return Err(HostError::Invalid("at most 64 environment variables".into()));
    }
    let mut names = std::collections::BTreeSet::new();
    for (name, value) in env {
        if name.is_empty() || name.len() > 256 || name.contains(['=', '\0']) {
            return Err(HostError::Invalid(format!("{name:?} is not an environment variable name")));
        }
        if value.len() > 4096 || value.contains('\0') {
            return Err(HostError::Invalid(format!("the value of {name:?} is too long or holds a NUL")));
        }
        let key = if cfg!(windows) { name.to_ascii_uppercase() } else { name.clone() };
        if !names.insert(key) || inherited_env(name) {
            return Err(HostError::Invalid(format!(
                "environment variable {name:?} is repeated or already set; only new variables may be added"
            )));
        }
    }
    Ok(())
}

fn inherited_env(name: &str) -> bool {
    std::env::vars_os().any(|(inherited, _)| {
        if cfg!(windows) { inherited.to_string_lossy().eq_ignore_ascii_case(name) } else { inherited == name }
    })
}

/// Attach to Process kinds a configuration may attach to.
pub(super) const ATTACH_KINDS: [&str; 6] = ["dotnet", "node", "python", "go", "native", "java"];

fn validate_debugger(debugger: Option<&ide_plugin::PluginDebugger>) -> Result<(), HostError> {
    match debugger {
        Some(ide_plugin::PluginDebugger::Launch { language }) => {
            if language.is_empty()
                || language.len() > 64
                || !language.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            {
                return Err(HostError::Invalid(format!("{language:?} is not a language id")));
            }
        }
        Some(ide_plugin::PluginDebugger::AttachChild { kind, command_contains }) => {
            if !ATTACH_KINDS.contains(&kind.as_str()) {
                return Err(HostError::Invalid(format!(
                    "attach-child kind {kind:?} is not one of {}",
                    ATTACH_KINDS.join(", ")
                )));
            }
            if command_contains.as_ref().is_some_and(|t| t.is_empty() || t.len() > 256 || t.contains('\0')) {
                return Err(HostError::Invalid("attach-child command-contains must be 1-256 bytes".into()));
            }
        }
        None => {}
    }
    Ok(())
}

impl PluginHost {
    /// Resolves and rechecks the pin immediately before starting a keyed terminal's PTY.
    pub fn spawn_terminal_session(
        self: &std::sync::Arc<Self>,
        host: &std::sync::Arc<crate::Host>,
        client: &str,
        operation: &str,
        cols: u16,
        rows: u16,
        output: crate::ops::Emit<String>,
    ) -> IdeResult<ide_terminal::TerminalInfo> {
        let (plugin, command) = {
            let mut operations = self.shared.operations.lock();
            let op = operations
                .get_mut(operation)
                .filter(|op| op.client == client)
                .ok_or_else(|| IdeError::not_found("unknown terminal operation"))?;
            if op.started || op.closed || op.root != self.shared.project_of(client) {
                return Err(IdeError::invalid("terminal operation already started or project changed"));
            }
            let OperationKind::Terminal { command, .. } = &op.kind;
            op.started = true;
            (op.plugin.clone(), command.clone())
        };
        let options = super::web::WebPtyCommand {
            program: command.program,
            args: command.args,
            env: command.env.into_iter().collect(),
            cols,
            rows,
        };
        let weak = Arc::downgrade(self);
        let (id, window) = (operation.to_owned(), client.to_owned());
        let completion = Arc::new(move |status| {
            if let Some(plugins) = weak.upgrade() {
                let closed = plugins.shared.operations.lock().get(&id).is_some_and(|op| op.closed);
                plugins.finish_operation(&window, &id, status, closed);
            }
        });
        let result = self.spawn_plugin_pty(host, &plugin, client, output, Some(completion), || {
            self.pty_options(&plugin, client, options)
        });
        if let Ok(info) = &result {
            let mut operations = self.shared.operations.lock();
            if let Some(op) = operations.get_mut(operation) {
                op.terminal = Some((Arc::downgrade(host), info.id));
                if op.closed {
                    let _ = host.terminals.kill(info.id);
                }
            }
        }
        if result.is_err()
            && let Some(op) = self.shared.operations.lock().get_mut(operation)
        {
            op.started = false;
        }
        result
    }
}

impl PluginHost {
    /// Closing a tab marks the operation before killing its PTY. The real exit emits the event.
    pub fn close_terminal_session(&self, client: &str, id: &str) -> IdeResult<()> {
        let terminal = {
            let mut operations = self.shared.operations.lock();
            let Some(op) = operations
                .get_mut(id)
                .filter(|op| op.client == client && matches!(op.kind, OperationKind::Terminal { .. }))
            else {
                return Ok(());
            };
            op.closed = true;
            op.terminal.clone()
        };
        if let Some((host, id)) = terminal
            && let Some(host) = host.upgrade()
        {
            host.terminals.kill(id)?;
        }
        Ok(())
    }
}

pub(super) fn is_loader_env(name: &str) -> bool {
    ide_extension::is_code_injection_env(name)
        || matches!(name.to_ascii_uppercase().as_str(), "NODE_PATH" | "PYTHONPATH" | "RUBYLIB" | "PERL5LIB")
}

impl PluginHost {
    /// Authorizes reading a log file for `plugin_id` in `project_root` via either
    /// `project.read` (inside the project) or an active `fs.read:<dir>` grant.
    /// Returns `(resolved_path, exists)`.
    pub(crate) fn authorize_run_log_read(
        &self,
        plugin_id: &str,
        project_root: &std::path::Path,
        asked: &str,
    ) -> IdeResult<(std::path::PathBuf, bool)> {
        if asked.trim().is_empty() || asked.contains('\0') {
            return Err(IdeError::invalid("invalid log file path"));
        }
        let loaded = self.get(plugin_id)?;
        if !loaded.status().is_live() {
            return Err(IdeError::new(
                ide_core::error::ErrorKind::PermissionDenied,
                format!("plugin {plugin_id:?} is not enabled"),
            ));
        }
        let grant = self.ledger.lock().get(&loaded.subject()).cloned();
        let Some(grant) = grant.filter(|g| g.confirmed) else {
            return Err(IdeError::new(
                ide_core::error::ErrorKind::PermissionDenied,
                format!("plugin {plugin_id:?} is not confirmed"),
            ));
        };
        if grant.has(&ide_extension::Capability::ProjectRead) {
            if let Ok(existing) = ide_plugin::resolve_in_root(project_root, asked) {
                return Ok((existing, true));
            }
            if let Ok(missing) = ide_plugin::resolve_writable_in_root(project_root, asked) {
                return Ok((missing, false));
            }
        }
        let read_caps: Vec<ide_extension::Capability> = loaded
            .manifest()
            .capabilities
            .all()
            .filter(|c| matches!(c, ide_extension::Capability::FsRead(_)) && grant.has(c))
            .cloned()
            .collect();
        if !read_caps.is_empty() {
            match ide_plugin::resolve_granted(&read_caps, asked) {
                Ok(real) => return Ok((real, true)),
                Err(ide_plugin::Refusal::Denied(cap)) => {
                    return Err(IdeError::new(ide_core::error::ErrorKind::PermissionDenied, format!("denied {cap}")));
                }
                Err(ide_plugin::Refusal::Invalid(_) | ide_plugin::Refusal::NotFound(_)) => {
                    let write_caps: Vec<_> = read_caps
                        .iter()
                        .filter_map(|c| match c {
                            ide_extension::Capability::FsRead(p) => Some(ide_extension::Capability::FsWrite(p.clone())),
                            _ => None,
                        })
                        .collect();
                    if let Ok(missing) = ide_plugin::resolve_writable(&write_caps, asked) {
                        return Ok((missing, false));
                    }
                }
            }
        }
        Err(IdeError::new(
            ide_core::error::ErrorKind::PermissionDenied,
            format!("plugin {plugin_id:?} lacks project.read or fs.read permission for {asked}"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(
        env: Vec<(&str, &str)>,
        debugger: Option<ide_plugin::PluginDebugger>,
    ) -> ide_plugin::PluginRunConfiguration {
        ide_plugin::PluginRunConfiguration {
            id: "app".into(),
            name: "App".into(),
            program: "tool".into(),
            env: env.into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
            debugger,
            ..Default::default()
        }
    }

    #[test]
    fn configurations_only_add_environment_variables() {
        let root = std::env::temp_dir();
        let ok = |c| validate_configurations(&root, &[c]).is_ok();
        assert!(ok(launch(vec![("OPENIDEA_TEST_NEW_VARIABLE", "1")], None)));
        let (inherited, _) = std::env::vars().next().expect("the test runs with an environment");
        assert!(!ok(launch(vec![(inherited.as_str(), "x")], None)));
        assert!(!ok(launch(vec![("A_B", "1"), ("A_B", "2")], None)));
        for name in ["", "A=B", "A\0"] {
            assert!(!ok(launch(vec![(name, "1")], None)), "{name:?}");
        }
        assert!(!ok(launch(vec![("OPENIDEA_TEST_NUL", "a\0")], None)));
        let many: Vec<_> = (0..65).map(|i| (format!("OPENIDEA_TEST_{i}"), String::new())).collect();
        let mut config = launch(vec![], None);
        config.env = many;
        assert!(!ok(config));
    }

    #[test]
    fn configurations_name_a_language_or_an_attach_to_process_kind() {
        use ide_plugin::PluginDebugger::{AttachChild, Launch};
        let root = std::env::temp_dir();
        let ok = |d| validate_configurations(&root, &[launch(vec![], Some(d))]).is_ok();
        assert!(ok(Launch { language: "csharp".into() }));
        assert!(!ok(Launch { language: String::new() }));
        assert!(!ok(Launch { language: "c sharp".into() }));
        for kind in ATTACH_KINDS {
            assert!(ok(AttachChild { kind: kind.into(), command_contains: None }), "{kind}");
        }
        assert!(ok(AttachChild { kind: "java".into(), command_contains: None }));
        assert!(!ok(AttachChild { kind: "ruby".into(), command_contains: None }));
        assert!(ok(AttachChild { kind: "dotnet".into(), command_contains: Some("Worker.dll".into()) }));
        assert!(!ok(AttachChild { kind: "dotnet".into(), command_contains: Some(String::new()) }));
    }

    #[test]
    fn configurations_reject_pty_on_test_configurations() {
        let root = std::env::temp_dir();
        let mut c = launch(vec![], None);
        c.output_mode = ide_plugin::PluginOutputMode::Pty;
        assert!(validate_configurations(&root, std::slice::from_ref(&c)).is_ok());
        c.test = true;
        assert!(validate_configurations(&root, std::slice::from_ref(&c)).is_err());
        c.output_mode = ide_plugin::PluginOutputMode::Pipes;
        assert!(validate_configurations(&root, &[c]).is_ok());
    }
}
