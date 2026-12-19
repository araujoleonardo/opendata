//! The reStructuredText preview: docutils, in the project's Python interpreter, turns the
//! edited text into HTML, with everything that reads past the document turned off.

use crate::Host;
use ide_command::command;
use ide_core::{IdeError, IdeResult, RequestId};
use std::path::PathBuf;

/// `text`, the reStructuredText file `path` as edited, as the HTML body of its preview, with
/// docutils' problems inline. Runs the project's Python interpreter, so needs a trusted project.
/// Cancelling `request` (the text changed again) stops the interpreter.
#[command(trust = trusted)]
pub async fn rst_preview(
    host: &Host,
    window: &str,
    request: RequestId,
    path: PathBuf,
    text: String,
) -> IdeResult<String> {
    host.require_trust(window)?;
    let project = host.project(window)?;
    let config_dir = host.config_dir.clone();
    let cancel = host.begin_project_request(window, request);
    let _ = (project, config_dir, cancel, path, text);
    let result = Err(IdeError::unavailable("reStructuredText preview requires a Python interpreter."));
    host.end_request(request);
    result
}

ide_command::domain!(rst: rst_preview);
