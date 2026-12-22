#[path = "../common/mod.rs"]
mod common;

mod agent_approvals;
mod agent_automations;
mod agent_env_secrets;
mod agent_mcp;
#[cfg(unix)]
mod agent_model_refresh;
mod attached_excludes;
#[cfg(unix)]
mod close_project;
mod csharpier;
mod data_dirs;
mod db_consoles;
mod directory_sync;
mod external_log;
mod groovy_excluded_classpath;
mod java_analyzer_encoding;
mod jdtls_excluded_checkout;
mod light_edit;
mod mcp;
mod mcp_secrets;
mod nav_inheritance;
#[cfg(windows)]
mod network_images;
mod open_project;
mod pom_encoding;
mod properties;
mod python_move;
mod python_rename_comments;
mod python_signature;
mod python_signature_ops;
#[cfg(unix)]
#[cfg(unix)]
mod replace_all;
mod roslyn_doc_comment;
mod roslyn_editorconfig;
mod roslyn_hints;
mod roslyn_metadata_as_source;
mod roslyn_project_references;
mod roslyn_unity;
mod search_encoding;
mod settings_sync;
mod shared_project;
mod spell_check;
mod spell_dictionary;
mod ssh_terminal;
// Runs the machine's commands with `sh`.
#[cfg(unix)]
mod swarm_machines;
#[cfg(any(unix, windows))]
mod terminal_images;
mod trust;
#[cfg(unix)]
mod trust_git_binary;
mod trust_vcs_sweep;
mod vcs_backends;
mod vcs_blame_watch;
mod vcs_delete_added;
mod vcs_documents;
mod vcs_encoding;
mod vcs_flow;
mod vcs_mailmap_watch;
mod vcs_move;
mod vcs_revision_documents;
mod vcs_roots;
mod vcs_shelf_roots;
mod vcs_watcher_moved_repository;
mod vcs_worktrees;
mod web_content_refs;
mod workspace_edits;
mod workspace_framework_modes;
mod workspaces;
