use super::blocking;
mod nearest;

use crate::Host;
use ide_command::command;
use ide_core::error::ErrorKind;
use ide_core::{
    CancellationToken, DocId, IdeError, IdeResult, Location, Pos, Range, RequestId, ServerId, TextEdit, WorkspaceEdit,
};
use ide_lsp::types::*;
use std::path::Path;

/// Select an embedded server only for point requests; formatting and rename keep the host.
async fn position_document(host: &Host, window: &str, doc: DocId, pos: Pos) -> IdeResult<DocId> {
    let lsp = host.project(window)?.lsp.clone();
    lsp.refresh_injections(doc).await?;
    Ok(lsp.injected_document(doc, pos))
}

async fn begin_position_request(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
) -> IdeResult<(DocId, ide_core::CancellationToken)> {
    let cancel = host.begin_request(request);
    let target = tokio::select! {
        result = position_document(host, window, doc, pos) => result,
        _ = cancel.cancelled() => Err(ide_core::IdeError::cancelled()),
    };
    match target {
        Ok(target) => Ok((target, cancel)),
        Err(e) => {
            host.end_request(request);
            Err(e)
        }
    }
}

async fn prepare_actions(
    project: std::sync::Arc<crate::Project>,
    doc: DocId,
    version: u32,
    mut actions: Vec<CodeAction>,
) -> IdeResult<Vec<CodeAction>> {
    blocking(move || {
        if project.documents.version(doc)? != version {
            return Err(ide_core::IdeError::new(
                ide_core::error::ErrorKind::OutOfSync,
                "document changed while computing code actions; request them again",
            ));
        }
        for action in &mut actions {
            if let Some(edit) = &mut action.edit {
                project.documents.prepare_workspace_edit(edit)?;
            }
        }
        Ok(actions)
    })
    .await
}

#[command(trust = trusted)]
pub async fn lsp_completion(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    trigger: Option<String>,
) -> IdeResult<CompletionList> {
    let mut list = completion_answer(host, window, request, doc, pos, trigger).await?;
    // The relevance order ranks the list client-side; it needs where each candidate is declared,
    // which only the index knows. One lookup for the whole list, not one per candidate.
    nearest::annotate(host, window, doc, pos.line, &mut list.items);
    Ok(list)
}

async fn completion_answer(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    trigger: Option<String>,
) -> IdeResult<CompletionList> {
    let lsp = host.project(window)?.lsp.clone();
    let (target, cancel) = begin_position_request(host, window, request, doc, pos).await?;
    let result = lsp.completion(target, pos, trigger, cancel).await;
    host.end_request(request);
    result
}

/// Items from host-synthesized actions (like Ruff Optimize Imports) carry no server.
pub(crate) const PLUGIN_SERVER: ServerId = ServerId(0);

/// Inline (ghost text) suggestions at `pos`; `automatic` when triggered by typing.
#[command(trust = trusted)]
pub async fn lsp_inline_completion(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    automatic: bool,
) -> IdeResult<Vec<InlineCompletionItem>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = lsp.inline_completion(doc, pos, automatic, cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_resolve_completion(
    host: &Host,
    window: &str,
    doc: DocId,
    item: CompletionItem,
) -> IdeResult<CompletionItem> {
    if item.server == PLUGIN_SERVER {
        return Ok(item);
    }
    host.project(window)?.lsp.resolve_completion(doc, item).await
}

#[command(trust = trusted)]
pub async fn lsp_hover(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
) -> IdeResult<Option<Hover>> {
    Ok(hover_at(host, window, request, doc, pos).await?.0)
}

/// Mouse quick documentation.
#[command(trust = trusted)]
pub async fn lsp_mouse_hover(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
) -> IdeResult<(Option<Hover>, Option<(u32, Markup)>)> {
    hover_at(host, window, request, doc, pos).await
}

async fn hover_at(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
) -> IdeResult<(Option<Hover>, Option<(u32, Markup)>)> {
    let lsp = host.project(window)?.lsp.clone();
    let (target, cancel) = begin_position_request(host, window, request, doc, pos).await?;
    let result = lsp.hover(target, pos, cancel).await;
    host.end_request(request);
    Ok((result?, None))
}

/// Requests bounded background contributions for a mounted mouse tooltip.
#[command(trust = trusted)]
pub async fn lsp_hover_append(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _revision: u32,
    _markup: Markup,
) -> IdeResult<Vec<String>> {
    let _ = (host, window);
    Ok(Vec::new())
}

#[command(trust = trusted)]
pub async fn lsp_signature_help(host: &Host, window: &str, doc: DocId, pos: Pos) -> IdeResult<Option<SignatureHelp>> {
    let target = position_document(host, window, doc, pos).await?;
    host.project(window)?.lsp.signature_help(target, pos).await
}

/// The XML documentation comment stub for the `///` typed just before `pos` (Roslyn).
#[command(trust = trusted)]
pub async fn lsp_doc_comment_stub(
    host: &Host,
    window: &str,
    doc: DocId,
    pos: Pos,
    tab_size: u32,
    insert_spaces: bool,
) -> IdeResult<Option<TextEdit>> {
    host.project(window)?.lsp.doc_comment_stub(doc, pos, tab_size, insert_spaces).await
}

/// The Flutter Property Editor's arguments of the call at `pos`.
#[command(trust = trusted)]
pub async fn lsp_editable_arguments(
    host: &Host,
    window: &str,
    doc: DocId,
    pos: Pos,
) -> IdeResult<Option<EditableArguments>> {
    host.project(window)?.lsp.editable_arguments(doc, pos).await
}

/// Sets an argument of the call at `pos`; the edit reaches the document as the server's
/// `workspace/applyEdit`, undoable like any other.
#[command(trust = trusted)]
pub async fn lsp_edit_argument(
    host: &Host,
    window: &str,
    doc: DocId,
    pos: Pos,
    name: String,
    value: Option<ArgumentValue>,
) -> IdeResult<()> {
    host.project(window)?.lsp.edit_argument(doc, pos, name, value).await
}

/// Whether `doc` is a Git revision's blob (a `git-revision:` document).
fn is_revision_document(host: &Host, window: &str, doc: DocId) -> Option<String> {
    let (path, _) = host.project(window).ok()?.documents.identity(doc).ok()?;
    let uri = path.to_string_lossy();
    uri.starts_with("git-revision:").then(|| uri.into_owned())
}

/// The working copy's text of `path`: the open document's (unsaved edits
/// included), else the file on disk.
fn working_text(project: &crate::Project, path: &Path) -> Option<String> {
    project
        .documents
        .text_of(path)
        .or_else(|| std::fs::read(path).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

/// One diff of two texts: maps a line of `from` onto `to`. Built once per
/// request and reused for every line it maps, so answering several targets
/// does not re-run the diff per target.
struct LineMap {
    to: Vec<String>,
    ops: Vec<similar::DiffOp>,
}

impl LineMap {
    fn new(from: &str, to: &str) -> Self {
        let from: Vec<String> = from.lines().map(str::to_owned).collect();
        let to: Vec<String> = to.lines().map(str::to_owned).collect();
        let ops = similar::capture_diff_slices(similar::Algorithm::Myers, &from, &to);
        Self { to, ops }
    }

    /// The line of `to` that corresponds to 0-based `line` of `from`. A line
    /// that only `from` has lands on the line that replaced it.
    fn map(&self, line: u32) -> u32 {
        let target = line as usize;
        let (mut o, mut n) = (0usize, 0usize);
        for op in &self.ops {
            let (old_len, new_len) = (op.old_range().len(), op.new_range().len());
            if target < o + old_len {
                let offset = target - o;
                let mapped = if op.tag() == similar::DiffTag::Equal {
                    n + offset
                } else {
                    n + offset.min(new_len.saturating_sub(1))
                };
                return mapped.min(self.to.len().saturating_sub(1)) as u32;
            }
            o += old_len;
            n += new_len;
        }
        self.to.len().saturating_sub(1) as u32
    }
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The identifier containing `pos` in `text`. `pos.col` is a UTF-16 column,
/// the convention the frontend sends (CodeMirror offsets are UTF-16 too).
fn word_at(text: &str, pos: Pos) -> Option<String> {
    let line = text.split_inclusive('\n').nth(pos.line as usize)?;
    let chars: Vec<char> = line.chars().collect();
    let mut units = 0u32;
    let mut caret = chars.len();
    for (i, ch) in chars.iter().enumerate() {
        if units >= pos.col {
            caret = i;
            break;
        }
        units += ch.len_utf16() as u32;
    }
    // The caret may sit on the character right after a word: the word ending
    // there still counts, punctuation does not.
    let mut at = caret;
    if at >= chars.len() || !is_ident(chars[at]) {
        if at == 0 || !is_ident(chars[at - 1]) {
            return None;
        }
        at -= 1;
    }
    let mut start = at;
    while start > 0 && is_ident(chars[start - 1]) {
        start -= 1;
    }
    let mut end = at + 1;
    while end < chars.len() && is_ident(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

/// The UTF-16 column of the whole-identifier occurrence of `word` in `line`
/// nearest to `near`; `None` when the word is not there.
fn identifier_col(line: &str, word: &str, near: u32) -> Option<u32> {
    if word.is_empty() {
        return None;
    }
    let mut best: Option<(u32, u32)> = None;
    let mut from = 0;
    while from < line.len() {
        let Some(rel) = line[from..].find(word) else { break };
        let s = from + rel;
        let e = s + word.len();
        let before = line[..s].chars().next_back();
        let after = line.get(e..).and_then(|t| t.chars().next());
        if before.is_none_or(|c| !is_ident(c)) && after.is_none_or(|c| !is_ident(c)) {
            let col: u32 = line[..s].chars().map(|c| c.len_utf16() as u32).sum();
            if best.is_none_or(|(d, _)| col.abs_diff(near) < d) {
                best = Some((col.abs_diff(near), col));
            }
        }
        // Advance one character: `s + 1` could land inside a multi-byte char.
        from = match line[s..].chars().next() {
            Some(c) => s + c.len_utf8(),
            None => break,
        };
    }
    best.map(|(_, col)| col)
}

/// A single whole identifier in a changed segment. Repeated occurrences
/// (even on one line) do not establish a correspondence.
fn unique_identifier<'a>(lines: impl Iterator<Item = &'a str>, word: &str) -> Option<Pos> {
    let mut found = None;
    let ident = |c| is_ident(c) || c == '$';
    for (line, text) in lines.enumerate() {
        for (at, _) in text.match_indices(word) {
            if text[..at].chars().next_back().is_some_and(ident)
                || text[at + word.len()..].chars().next().is_some_and(ident)
            {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(Pos::new(line as u32, text[..at].encode_utf16().count() as u32));
        }
    }
    found
}

impl LineMap {
    /// Refine only nearby, unambiguous replacements. A deletion has no
    /// replacement rows, so the following equal row is never a candidate.
    fn replacement(&self, revision: &str, range: Range, anchor: u32) -> Option<Pos> {
        let pos = range.start;
        let op = self.ops.iter().find(|op| op.old_range().contains(&(pos.line as usize)))?;
        if op.tag() != similar::DiffTag::Replace || range.end.line != pos.line {
            return None;
        }
        let word = word_at(revision, pos)?;
        if range.end.col != pos.col + word.encode_utf16().count() as u32 {
            return None;
        }
        let old = op.old_range();
        let source = unique_identifier(revision.lines().skip(old.start).take(old.len()), &word)?;
        if source.line + old.start as u32 != pos.line || source.col != pos.col {
            return None;
        }
        let new = op.new_range();
        let mut target = unique_identifier(self.to[new.clone()].iter().map(String::as_str), &word)?;
        target.line += new.start as u32;
        // A large rewrite can contain an unrelated occurrence far from this hit.
        (target.line.abs_diff(anchor) <= 3).then_some(target)
    }

    fn map_range(&self, revision: &str, range: &mut Range) {
        let anchor = self.map(range.start.line);
        if let Some(pos) = self.replacement(revision, *range, anchor) {
            let width = range.end.col - range.start.col;
            *range = Range::new(pos, Pos::new(pos.line, pos.col + width));
            return;
        }
        let delta = i64::from(anchor) - i64::from(range.start.line);
        range.start.line = anchor;
        range.end.line = (i64::from(range.end.line) + delta).max(0) as u32;
    }
}

/// The editor opens the working copy of every target, while a server answers
/// in the text it holds for that file — its revision's when a diff panel's
/// session swapped it (this click's or another panel's). Each target checks
/// its own file and translates its line through that file's diff; a file the
/// servers hold on the working copy already carries working-copy lines.
fn reconcile_targets(project: &crate::Project, targets: &mut [Location]) {
    for target in targets.iter_mut() {
        let path: &Path = target.path.as_ref();
        if !project.lsp.is_swapped(path) {
            continue;
        }
        let Some((held, working)) = project.lsp.swapped_texts(path) else { continue };
        LineMap::new(&held, &working).map_range(&held, &mut target.range);
    }
}

/// Only an equal diff run has a counterpart for this line. `str::lines`
/// excludes LF and CRLF, preserving all other bytes and the UTF-16 column.
fn shared_position(revision: &str, working: &str, pos: Pos) -> Option<Pos> {
    let map = LineMap::new(revision, working);
    let line = pos.line as usize;
    let op = map.ops.iter().find(|op| op.old_range().contains(&line))?;
    (op.tag() == similar::DiffTag::Equal)
        .then(|| Pos::new((op.new_range().start + (line - op.old_range().start)) as u32, pos.col))
}

/// Navigates inside a Git revision's blob. Exact when the servers already hold
/// the revision's text, or when the gesture is exact (a click, which flips them
/// to it); a hover never flips — it maps its position into whatever text the
/// servers hold, and stays silent where the mapping cannot stand in for a
/// difference word the working copy lacks.
async fn revision_targets(host: &Host, window: &str, uri: &str, pos: Pos, exact: bool) -> IdeResult<Vec<Location>> {
    let project = host.project(window)?;
    let path = crate::ops::vcs::revision_blob_path(uri)?;
    // The pane that sent this request already holds the blob's text as an open
    // document (`is_revision_document` resolved its DocId), so reading it here
    // is free and is exactly the text the pane shows — it moves with the pane's
    // text, with nothing to invalidate. No document, no answer: the pane is
    // what asks, and the pane is a document.
    let Some(head) = project.documents.text_of(std::path::Path::new(uri)).filter(|t| !t.is_empty()) else {
        return Ok(Vec::new());
    };
    // Without a working copy there is nothing to swap and nothing to map onto.
    let Some(working_doc) = project.documents.by_path(&path) else {
        return Ok(Vec::new());
    };
    let working = working_text(&project, &path);

    // A left session is active: the servers hold the revision's text, so hover
    // and click both answer natively (the ensure-swap is a no-op).
    if project.lsp.is_swapped(&path) {
        let mut targets = project.lsp.revision_definition(working_doc, &head, pos).await?;
        reconcile_targets(&project, &mut targets);
        // A click lands the editor on the working copy, so the servers go back
        // with it before anything else is analysed: a held revision poisons
        // the diagnostics of every file that references this one. A click
        // without an answer goes back too: it stays on the diff.
        if exact {
            project.lsp.restore_revision_path(&path, false, None);
        }
        return Ok(targets);
    }

    // The servers hold the working copy. A click flips them only when the
    // clicked line differs from the other side's — that difference is what the
    // working copy cannot answer, and the flip re-analyses the whole file. A
    // line both texts share is asked where it already is: in the working copy,
    // at the position the diff maps it to.
    let shared = working.as_deref().and_then(|w| shared_position(&head, w, pos));
    if exact && shared.is_none() {
        let mut targets = project.lsp.revision_definition(working_doc, &head, pos).await?;
        reconcile_targets(&project, &mut targets);
        // The flip exists only to answer this click. With targets in hand the
        // editor leaves the diff for the working copy, so the servers follow
        // it back at once — the same tab would otherwise be analysed against
        // the revision's text it does not show. A click without an answer
        // goes back too: it stays on the diff, and a held revision poisons
        // the diagnostics of every file that references this one.
        project.lsp.restore_revision_path(&path, false, None);
        return Ok(targets);
    }

    // A hover on a differing line stays silent.
    let Some(mapped) = shared else { return Ok(Vec::new()) };
    if exact {
        let mut targets = project.lsp.goto_with(working_doc, mapped, GotoKind::Definition, false).await?;
        reconcile_targets(&project, &mut targets);
        return Ok(targets);
    }
    let Some(word) = word_at(&head, pos) else { return Ok(Vec::new()) };
    let mapped_line = mapped.line;
    let line = head.lines().nth(pos.line as usize).unwrap_or("");
    let Some(col) = identifier_col(line, &word, pos.col) else {
        // The word is not in the working copy's line: a difference the mapping
        // cannot stand in for. The hover stays silent rather than flipping the
        // servers for an unintended gesture.
        return Ok(Vec::new());
    };
    // Answered against the working copy: already working-copy coordinates.
    let mut targets =
        project.lsp.goto_with(working_doc, Pos { line: mapped_line, col }, GotoKind::Definition, false).await?;
    reconcile_targets(&project, &mut targets);
    Ok(targets)
}

/// Answers a hover while the servers hold a revision's text for `path`: the
/// working position maps into that text instead of putting the working copy
/// back mid-query. Each target's line is translated through its own file's
/// diff for display.
async fn mapped_working_goto(project: &crate::Project, doc: DocId, path: &Path, pos: Pos) -> IdeResult<Vec<Location>> {
    let Some((head, working)) = project.lsp.swapped_texts(path) else {
        // The state changed under us (a restore slipped in): a hover may miss.
        return Ok(Vec::new());
    };
    let Some(word) = word_at(&working, pos) else { return Ok(Vec::new()) };
    let map = LineMap::new(&working, &head);
    let mapped_line = map.map(pos.line);
    let line = head.split_inclusive('\n').nth(mapped_line as usize).unwrap_or("");
    let Some(col) = identifier_col(line, &word, pos.col) else {
        // The word is not in the revision's line: a difference the mapping
        // cannot stand in for. The hover stays silent rather than flipping.
        return Ok(Vec::new());
    };
    let mut targets = project.lsp.goto_with(doc, Pos { line: mapped_line, col }, GotoKind::Definition, false).await?;
    reconcile_targets(project, &mut targets);
    Ok(targets)
}

/// A revision's hits in the file itself carry the revision's line numbers,
/// while the editor opens the working copy: translate them through the file's
/// own diff, as [`revision_targets`] does for a jump.
fn map_revision_references(refs: &mut References, revision: &str, working: &str, path: &Path) {
    // One diff of the file's two texts, shared by every hit: re-running it per
    // location would diff the whole file again for each result.
    let lines = LineMap::new(revision, working);
    let revision_lines = lines.ops.last().map_or(0, |op| op.old_range().end);
    let map = |location: &mut Location| {
        if location.path.as_ref() != path {
            return true;
        }
        // A server can also return hits from the on-disk file. A row beyond
        // the blob cannot be a revision hit. Clamping it invents a usage.
        if location.range.start.line as usize >= revision_lines {
            return false;
        }
        lines.map_range(revision, &mut location.range);
        true
    };
    refs.locations.retain_mut(map);
    refs.classified.retain_mut(|hit| map(&mut hit.location));
}

/// Find Usages inside a Git revision's blob. A line both texts share is asked
/// in the working copy the servers already hold, exactly as a click on it is
/// (see [`revision_targets`]) — nothing to swap, nothing to translate. Any
/// other line needs the blob's text swapped onto the working document, so the
/// servers answer as if the file already read that way, and every hit mapped
/// back. The working document not being open leaves nothing to swap and no
/// results; the ordinary path would only ask the servers with a URI they reject.
#[allow(clippy::too_many_arguments)]
async fn revision_references(
    host: &Host,
    window: &str,
    uri: &str,
    pos: Pos,
    include_declaration: bool,
    project_wide: bool,
    libraries: bool,
    cancel: CancellationToken,
    on_partial: &super::Channel<References>,
) -> IdeResult<References> {
    let project = host.project(window)?;
    let path = crate::ops::vcs::revision_blob_path(uri)?;
    let Some(target) = project.documents.by_path(&path) else {
        return Ok(References::default());
    };
    // The pane already holds the blob's text as an open document: exactly what
    // it shows, decoded the way its encoding was reloaded. Reading it here (as
    // [`revision_targets`] does) keeps the search on the text the user sees.
    let Some(revision) = project.documents.text_of(std::path::Path::new(uri)).filter(|t| !t.is_empty()) else {
        return Ok(References::default());
    };
    let working = working_text(&project, &path);

    // A line both texts share is the working copy's line too, and the working
    // copy is the text the servers already hold: ask it there, at the position
    // the diff maps this one to, and the answer is already in working-copy
    // coordinates. A held revision (another pane's session) leaves the servers
    // on a text this position does not belong to, so that case still swaps.
    if !project.lsp.is_swapped(&path)
        && let Some(shared) = working.as_deref().and_then(|working| shared_position(&revision, working, pos))
    {
        return project
            .lsp
            .references_streaming(
                target,
                shared,
                include_declaration,
                project_wide,
                libraries,
                cancel,
                Some(&|refs| {
                    let _ = on_partial.send(refs);
                }),
            )
            .await;
    }

    let partial = |mut refs: References| {
        if let Some(working) = &working {
            map_revision_references(&mut refs, &revision, working, &path);
        }
        let _ = on_partial.send(refs);
    };
    let outcome = project
        .lsp
        .revision_references(
            target,
            &revision,
            pos,
            include_declaration,
            project_wide,
            libraries,
            cancel,
            Some(&partial),
        )
        .await;
    // The search is over, with or without an answer: the working copy goes
    // back at once, as a click's jump does, instead of leaving the servers
    // on the revision until the next request or edit needs it. `check_busy`
    // keeps a concurrent revision search on its text — the last one out
    // restores.
    project.lsp.restore_revision_path(&path, true, None);
    let mut result = outcome?;
    if let Some(working) = &working {
        map_revision_references(&mut result, &revision, working, &path);
    }
    Ok(result)
}

#[command(trust = trusted)]
pub async fn lsp_goto(
    host: &Host,
    window: &str,
    doc: DocId,
    pos: Pos,
    kind: GotoKind,
    exact: Option<bool>,
) -> IdeResult<Vec<Location>> {
    let exact = exact.unwrap_or(false);
    if kind == GotoKind::Definition
        && let Some(uri) = is_revision_document(host, window, doc)
    {
        return revision_targets(host, window, &uri, pos, exact).await;
    }
    let target = position_document(host, window, doc, pos).await?;
    let project = host.project(window)?;
    // The servers hold a revision's text for this working document. A hover
    // answers from that text, its position mapped into it. A click puts the
    // working copy back first: the query and the jump describe the copy it
    // points at, not the text the servers were left holding.
    if kind == GotoKind::Definition
        && let Ok((path, _)) = project.documents.identity(target)
        && project.lsp.is_swapped(&path)
    {
        if exact {
            project.lsp.restore_revision_path(&path, false, None);
        } else {
            return mapped_working_goto(&project, target, &path, pos).await;
        }
    }
    let mut result = project.lsp.goto(target, pos, kind).await;
    // An answer carries the lines of the text the servers hold per file — a
    // target's own file may sit on its revision's side in another panel's
    // session, so every target is reconciled with the text it came from.
    if let Ok(targets) = &mut result {
        reconcile_targets(&project, targets);
    }
    if kind != GotoKind::Definition {
        return result;
    }
    result.map(without_generated_helpers)
}

fn without_generated_helpers(locations: Vec<Location>) -> Vec<Location> {
    let generated = |l: &Location| {
        let path = l.path.to_string_lossy().replace('\\', "/");
        let file = path.rsplit('/').next().unwrap_or(&path);
        file.starts_with("_ide_helper") || file == ".phpstorm.meta.php" || path.contains("/vendor/_laravel_ide")
    };
    if locations.iter().all(generated) {
        return locations;
    }
    locations.into_iter().filter(|l| !generated(l)).collect()
}

/// Where other files import the document's file (Find Usages on a file, a Vue component's
/// usages). Cancel with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_file_references(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
) -> IdeResult<Vec<Location>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = tokio::select! {
        result = lsp.file_references(doc, cancel.clone()) => result,
        _ = cancel.cancelled() => Err(ide_core::IdeError::cancelled()),
    };
    host.end_request(request);
    result
}

/// The header of the document's source file or the source of its header (C, C++,
/// Objective-C) as clangd finds it; `None` without clangd or an answer. Cancel with
/// `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_switch_source_header(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
) -> IdeResult<Option<String>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = tokio::select! {
        result = lsp.switch_source_header(doc, cancel.clone()) => result,
        _ = cancel.cancelled() => Err(ide_core::IdeError::cancelled()),
    };
    host.end_request(request);
    Ok(result?.map(|path| path.to_string_lossy().into_owned()))
}

/// The document's Spring bean markers (injection points and bean declarations with their
/// targets); `None` when no server attached to it provides them. Cancel with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_spring_bean_markers(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
) -> IdeResult<Option<Vec<SpringBeanMarker>>> {
    let _ = (host, window);
    Ok(None)
}

/// The document's Spring AOP markers (advised methods with their advices, advice methods with
/// the number of the methods they advise); `None` when no server attached to it provides them.
/// Cancel with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_spring_aop_markers(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
) -> IdeResult<Option<Vec<SpringAopMarker>>> {
    let _ = (host, window);
    Ok(None)
}

/// The methods an advice at `pos` (its name) advises, fetched lazily when its marker is clicked;
/// `None` when no server attached to the document provides them. Cancel with
/// `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_spring_aop_advised(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
) -> IdeResult<Option<Vec<SpringAopTarget>>> {
    let _ = (host, window);
    Ok(None)
}

/// The document's Spring event markers (publishing calls with their listeners, listeners with the
/// places that publish their event); `None` when no server attached to it provides them. Cancel
/// with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_spring_event_markers(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
) -> IdeResult<Option<Vec<SpringEventMarker>>> {
    let _ = (host, window);
    Ok(None)
}

/// Go to Source Definition (vtsls): the JavaScript implementation of the symbol at `pos`
/// instead of its `.d.ts`. Cancel with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_source_definition(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
) -> IdeResult<Vec<Location>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = tokio::select! {
        result = lsp.source_definition(doc, pos, cancel.clone()) => result,
        _ = cancel.cancelled() => Err(ide_core::IdeError::cancelled()),
    };
    host.end_request(request);
    result
}

/// Has vtsls open the document's `tsconfig.json` / `jsconfig.json` or the TS Server log.
#[command(trust = trusted)]
pub async fn lsp_open_typescript_file(host: &Host, window: &str, doc: DocId, what: TypeScriptFile) -> IdeResult<()> {
    let lsp = host.project(window)?.lsp.clone();
    lsp.open_typescript_file(doc, what).await
}

/// The files tsserver suggests for vtsls' Move to File code action `command`. Cancel with
/// `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_move_to_file_targets(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    command: Command,
) -> IdeResult<Vec<ide_core::IpcPath>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = tokio::select! {
        result = lsp.move_to_file_targets(doc, command, cancel.clone()) => result,
        _ = cancel.cancelled() => Err(ide_core::IdeError::cancelled()),
    };
    host.end_request(request);
    Ok(result?.into_iter().map(ide_core::IpcPath::from).collect())
}

/// One `kind` of go-to request at each of `positions` (grouped by the document that answers
/// them), one list per position. Cancel with `cancel_request(request)`.
async fn goto_each(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    kind: GotoKind,
    positions: &[Pos],
) -> IdeResult<Vec<Vec<Location>>> {
    let lsp = host.project(window)?.lsp.clone();
    let (_, cancel) =
        begin_position_request(host, window, request, doc, positions.first().copied().unwrap_or_default()).await?;
    let mut groups = std::collections::BTreeMap::<DocId, Vec<(usize, Pos)>>::new();
    for (index, pos) in positions.iter().copied().enumerate() {
        groups.entry(lsp.injected_document(doc, pos)).or_default().push((index, pos));
    }
    if groups.is_empty() {
        groups.insert(doc, Vec::new());
    }
    let results = futures::future::join_all(groups.into_iter().map(|(target, entries)| {
        let (lsp, cancel) = (lsp.clone(), cancel.clone());
        async move {
            let positions: Vec<_> = entries.iter().map(|(_, p)| *p).collect();
            (entries, lsp.goto_each(kind, target, &positions, cancel).await)
        }
    }))
    .await;
    let mut out = vec![Vec::new(); positions.len()];
    let mut error = None;
    let mut succeeded = false;
    for (entries, result) in results {
        match result {
            Ok(found) => {
                succeeded = true;
                for ((index, _), locations) in entries.into_iter().zip(found) {
                    out[index] = locations;
                }
            }
            Err(e) => {
                error.get_or_insert(e);
            }
        }
    }
    let result = if cancel.is_cancelled() {
        Err(ide_core::IdeError::cancelled())
    } else if succeeded {
        Ok(out)
    } else {
        Err(error.expect("at least one request"))
    };
    host.end_request(request);
    result
}

/// Implementations of the symbols at `positions`, one list per position (the
/// editor's "is implemented / overridden" gutter markers). Cancel with
/// `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_implementations(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    positions: Vec<Pos>,
) -> IdeResult<Vec<Vec<Location>>> {
    goto_each(host, window, request, doc, GotoKind::Implementation, &positions).await
}

/// Go-to `kind` (declaration, definition) of the symbols at `positions`, one list per position:
/// the editor's "implements" gutter markers for languages without a type hierarchy (Rust).
/// Cancel with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_gotos(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    kind: GotoKind,
    positions: Vec<Pos>,
) -> IdeResult<Vec<Vec<Location>>> {
    goto_each(host, window, request, doc, kind, &positions).await
}

/// Refines the implementations `targets` of the method at `pos` to their declarations (Java
/// dependencies' class files point at the start of the class). Cancel with
/// `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_implementation_locations(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    targets: Vec<Location>,
) -> IdeResult<Vec<Location>> {
    let lsp = host.project(window)?.lsp.clone();
    let (_, cancel) = begin_position_request(host, window, request, doc, pos).await?;
    let result = lsp.implementation_locations(doc, pos, targets, cancel).await;
    host.end_request(request);
    result
}

/// Go to Implementation of the symbol at `pos`. Implementations found before a
/// slower search for the rest arrive on `on_partial`; the result has them all.
/// Cancel with `cancel_request(request)`.
#[command(trust = trusted)]
pub async fn lsp_goto_implementation(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    on_partial: super::Channel<Vec<Location>>,
) -> IdeResult<Vec<Location>> {
    // Java: the project's implementations arrive before the dependencies'.
    let lsp = host.project(window)?.lsp.clone();
    let (target, cancel) = begin_position_request(host, window, request, doc, pos).await?;
    let result = lsp
        .goto_implementation(target, pos, cancel, &|locs| {
            let _ = on_partial.send(locs);
        })
        .await;
    host.end_request(request);
    result
}

/// Contents of a read-only language-server document, including JDT library
/// classes and disk class files. Cached per project.
#[command(trust = trusted)]
pub async fn lsp_virtual_document(host: &Host, window: &str, uri: String) -> IdeResult<VirtualDocument> {
    virtual_document_content(host, window, &uri).await.map(|content| content.document)
}

pub(super) async fn virtual_document_content(
    host: &Host,
    window: &str,
    uri: &str,
) -> IdeResult<ide_lsp::VirtualDocumentContent> {
    if uri.starts_with("git-revision:") {
        let document = crate::ops::vcs::revision_virtual_document(host, window, uri, None).await?;
        return Ok(ide_lsp::VirtualDocumentContent { document, provider: None });
    }
    host.project(window)?.lsp.virtual_document_with_provider(uri).await
}

const JAVA_SOURCE_ATTACHMENTS_FILE: &str = "java-source-attachments.json";

#[allow(dead_code)]
pub(crate) fn load_java_source_attachments(
    cache_dir: &Path,
) -> std::collections::HashMap<std::path::PathBuf, std::path::PathBuf> {
    let path = cache_dir.join(JAVA_SOURCE_ATTACHMENTS_FILE);
    let Ok(bytes) = std::fs::read(path) else { return Default::default() };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

#[command(trust = trusted)]
pub async fn lsp_can_download_sources(host: &Host, window: &str, _uri: String) -> IdeResult<bool> {
    let _ = (host, window);
    Ok(false)
}

#[command(trust = trusted)]
pub async fn lsp_library_sources(
    host: &Host,
    window: &str,
    request: RequestId,
    uri: String,
    pos: Pos,
    sources: Option<std::path::PathBuf>,
) -> IdeResult<Option<Location>> {
    host.require_trust(window)?;
    let project = host.project(window)?;
    let cancel = host.begin_project_request(window, request);
    let result = match (ide_lsp::LspManager::library_archive(&uri), sources) {
        (Some(_), Some(sources)) => project.lsp.library_source_location(&uri, sources, pos, &cancel).await,
        _ => Ok(None),
    };
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_resolve_class_file(host: &Host, window: &str, _path: std::path::PathBuf) -> IdeResult<String> {
    let _ = (host, window);
    Err(IdeError::unavailable("Java class file resolution is not supported"))
}

#[command(trust = trusted)]
pub async fn lsp_library_source_origin(
    host: &Host,
    window: &str,
    _path: std::path::PathBuf,
) -> IdeResult<Option<LibrarySourceOrigin>> {
    let _ = (host, window);
    Ok(None)
}

/// References of the symbol at `pos`. `project_wide` also searches project files
/// outside the language server's analysis scope; bulk scans over many symbols
/// leave it off. Java, `project_wide`: without `libraries`, the dependencies and the JDK
/// are not searched; with it, those found in the sources arrive on `on_partial` before
/// the slower search for the rest, and the result has them all. Cancel with
/// `cancel_request(request)`.
#[allow(clippy::too_many_arguments)]
#[command(trust = trusted)]
pub async fn lsp_references(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    include_declaration: bool,
    project_wide: bool,
    libraries: bool,
    on_partial: super::Channel<References>,
) -> IdeResult<References> {
    // The revision pane's document: its `git-revision:` URI never reaches the
    // servers (they reject it), so the search runs through the working copy
    // swapped to the blob's text instead — the same isolation as a jump.
    if let Some(uri) = is_revision_document(host, window, doc) {
        let cancel = host.begin_request(request);
        let result = revision_references(
            host,
            window,
            &uri,
            pos,
            include_declaration,
            project_wide,
            libraries,
            cancel,
            &on_partial,
        )
        .await;
        host.end_request(request);
        return result;
    }
    let project = host.project(window)?;
    let lsp = project.lsp.clone();
    let (target, cancel) = begin_position_request(host, window, request, doc, pos).await?;
    let result = lsp
        .references_streaming(
            target,
            pos,
            include_declaration,
            project_wide,
            libraries,
            cancel,
            Some(&|refs| {
                let _ = on_partial.send(refs);
            }),
        )
        .await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_document_highlights(host: &Host, window: &str, doc: DocId, pos: Pos) -> IdeResult<Vec<Highlight>> {
    let target = position_document(host, window, doc, pos).await?;
    host.project(window)?.lsp.document_highlights(target, pos).await
}

#[command(trust = trusted)]
pub async fn lsp_workspace_symbols(
    host: &Host,
    window: &str,
    request: RequestId,
    query: String,
) -> IdeResult<Vec<WorkspaceSymbol>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = lsp.workspace_symbols(&query, cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_code_actions(
    host: &Host,
    window: &str,
    doc: DocId,
    range: Range,
    only: Vec<String>,
) -> IdeResult<Vec<CodeAction>> {
    let project = host.project(window)?;
    let documents = project.documents.clone();
    let version = blocking(move || documents.version(doc)).await?;
    let target = position_document(host, window, doc, range.start).await?;
    let range = project.lsp.injected_request_range(target, range);
    let result = project.lsp.code_actions(target, range, only.clone()).await;
    let actions = with_ruff_organize_imports(host, window, doc, &only, result, CancellationToken::new()).await?;
    prepare_actions(project, doc, version, actions).await
}

const ORGANIZE_IMPORTS: &str = "source.organizeImports";
pub(crate) const RUFF_ORGANIZE_IMPORTS: &str = "source.organizeImports.ruff";

/// `result` and, when organize imports is asked for and no server offers it, Ruff's Optimize
/// Imports for a Python file: for the editor and for the MCP tools alike.
async fn with_ruff_organize_imports(
    host: &Host,
    window: &str,
    doc: DocId,
    only: &[String],
    result: IdeResult<Vec<CodeAction>>,
    cancel: CancellationToken,
) -> IdeResult<Vec<CodeAction>> {
    if cancel.is_cancelled() {
        return Err(IdeError::cancelled());
    }
    if !only.iter().any(|k| k == ORGANIZE_IMPORTS) || result.as_ref().is_ok_and(|a| a.iter().any(organizes_imports)) {
        return result;
    }
    // A missing provider permits a fallback. Stale, invalid and cancelled requests must still fail.
    if result.as_ref().is_err_and(|e| !matches!(e.kind, ErrorKind::NotFound | ErrorKind::Unavailable)) {
        return result;
    }
    match ruff_organize_imports(host, window, doc, cancel).await? {
        Some(action) => {
            let mut actions = result.unwrap_or_default();
            actions.push(action);
            Ok(actions)
        }
        None => result,
    }
}

fn organizes_imports(action: &CodeAction) -> bool {
    action.kind.as_deref().is_some_and(|k| k == ORGANIZE_IMPORTS || k.starts_with("source.organizeImports."))
}

/// Optimize Imports with Ruff's CLI for a Python file no language server organizes; a missing Ruff
/// is a disabled action that says so. Like a plugin's, the action carries its edit and is applied as is.
async fn ruff_organize_imports(
    host: &Host,
    window: &str,
    doc: DocId,
    cancel: CancellationToken,
) -> IdeResult<Option<CodeAction>> {
    let (edit, disabled_reason) = match crate::formatter::python_import_edits(host, window, doc, cancel).await {
        Ok(None) => return Ok(None),
        Ok(Some((path, edits))) => {
            let files = vec![ide_core::FileEdit::Edit { path, edits, version: None }];
            (Some(WorkspaceEdit { files, preconditions: Vec::new() }), None)
        }
        Err(e) if matches!(e.data, Some(ide_core::error::ErrorData::Tool { missing: true, .. })) => {
            (None, Some("Install Ruff to optimize imports in Python files".to_owned()))
        }
        Err(e) => return Err(e),
    };
    Ok(Some(CodeAction {
        title: "Optimize Imports (Ruff)".into(),
        diagnostics: Vec::new(),
        original_diagnostics: None,
        kind: Some(RUFF_ORGANIZE_IMPORTS.into()),
        is_preferred: true,
        disabled_reason,
        edit,
        command: None,
        data: None,
        server: PLUGIN_SERVER,
    }))
}

/// A code action resolved by its language server.
async fn resolve_action(host: &Host, window: &str, doc: DocId, action: CodeAction) -> IdeResult<CodeAction> {
    if action.server == PLUGIN_SERVER {
        return Ok(action);
    }
    host.project(window)?.lsp.resolve_code_action(doc, action).await
}

/// Cancellable code actions with the kinds the servers advertise (Refactor This, refactoring availability).
#[command(trust = trusted)]
pub async fn lsp_code_action_query(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    range: Range,
    only: Vec<String>,
) -> IdeResult<CodeActionQuery> {
    let project = host.project(window)?;
    let documents = project.documents.clone();
    let version = blocking(move || documents.version(doc)).await?;
    let (target, cancel) = begin_position_request(host, window, request, doc, range.start).await?;
    let range = project.lsp.injected_request_range(target, range);
    let result = async {
        let result = project.lsp.code_action_query(target, range, only.clone(), cancel.clone()).await;
        let (actions, advertised_kinds) = match result {
            Ok(query) => (Ok(query.actions), query.advertised_kinds),
            Err(e) => (Err(e), None),
        };
        let actions = with_ruff_organize_imports(host, window, doc, &only, actions, cancel).await?;
        let actions = prepare_actions(project, doc, version, actions).await?;
        Ok(CodeActionQuery { actions, advertised_kinds })
    }
    .await;
    host.end_request(request);
    result
}

/// Resolves a code action's edit without applying it (intention preview).
#[command(trust = trusted)]
pub async fn lsp_resolve_code_action(
    host: &Host,
    window: &str,
    doc: DocId,
    action: CodeAction,
) -> IdeResult<CodeAction> {
    if action.edit.is_some() {
        return Ok(action);
    }
    let project = host.project(window)?;
    let documents = project.documents.clone();
    let version = blocking(move || documents.version(doc)).await?;
    let action = resolve_action(host, window, doc, action).await?;
    Ok(prepare_actions(project, doc, version, vec![action]).await?.remove(0))
}

/// Resolves (if needed), applies the edit, then runs the command of a code action.
#[command(trust = trusted)]
pub async fn lsp_apply_code_action(host: &Host, window: &str, doc: DocId, action: CodeAction) -> IdeResult<()> {
    let project = host.project(window)?;
    // A lazy action may carry a follow-up command beside its unresolved edit (vtsls' refactorings).
    let action = if action.edit.is_none() && (action.command.is_none() || action.data.is_some()) {
        let documents = project.documents.clone();
        let version = blocking(move || documents.version(doc)).await?;
        let action = resolve_action(host, window, doc, action).await?;
        prepare_actions(project.clone(), doc, version, vec![action]).await?.remove(0)
    } else {
        action
    };
    if let Some(reason) = &action.disabled_reason {
        return Err(ide_core::IdeError::invalid(reason.clone()));
    }
    if let Some(edit) = &action.edit {
        let documents = project.documents.clone();
        let edit = edit.clone();
        blocking(move || documents.apply_workspace_edit(&edit)).await?;
    }
    if let Some(command) = action.command
        && !(action.edit.is_some() && is_client_follow_up(&project, doc, None, &command).await)
    {
        project.lsp.execute_command(doc, command).await?;
    }
    Ok(())
}

/// A command after a code action's edit that no server provides: what other editors'
/// extensions do once the edit is applied (vtsls' `_typescript.didOrganizeImports`). The edit
/// is the action; there is nothing to run.
async fn is_client_follow_up(
    project: &crate::project::Project,
    doc: DocId,
    server: Option<ide_core::ServerId>,
    command: &Command,
) -> bool {
    let provided = project.lsp.provides_command(doc, server, &command.command).await;
    if !provided {
        tracing::debug!("skipping `{}` after the code action's edit: no server provides it", command.command);
    }
    !provided
}

#[command(trust = trusted)]
pub async fn lsp_prepare_rename(host: &Host, window: &str, doc: DocId, pos: Pos) -> IdeResult<Option<Range>> {
    host.project(window)?.lsp.prepare_rename(doc, pos).await
}

/// The Throwable class the caret at `pos` names, for the exception breakpoint intention.
#[command(trust = trusted)]
pub async fn lsp_exception_class_at(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
) -> IdeResult<Option<ExceptionClassRef>> {
    let _ = (host, window);
    Ok(None)
}

/// The class at `pos` and the members Pull Members Up / Push Members Down can move.
#[command(trust = trusted)]
pub async fn lsp_hierarchy_members(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
    _kind: HierarchyRefactoring,
) -> IdeResult<HierarchyMembers> {
    let _ = (host, window);
    Err(IdeError::unavailable("Hierarchy refactoring is not supported"))
}

/// Checks Pull Members Up / Push Members Down and computes the edit without applying it.
#[allow(clippy::too_many_arguments)]
#[command(trust = trusted)]
pub async fn lsp_hierarchy_refactor(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
    _kind: HierarchyRefactoring,
    _target: Option<String>,
    _choices: Vec<HierarchyChoice>,
) -> IdeResult<HierarchyRefactored> {
    let _ = (host, window);
    Err(IdeError::unavailable("Hierarchy refactoring is not supported"))
}

/// What can move at `pos` and where it can go.
#[command(trust = trusted)]
pub async fn lsp_move_info(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
) -> IdeResult<MoveInfo> {
    let _ = (host, window);
    Err(IdeError::unavailable("Java move refactoring is not supported"))
}

/// Checks the chosen move of `kind` and computes its edit.
#[command(trust = trusted)]
pub async fn lsp_move_edit(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
    _kind: MoveKind,
    _destination: MoveChoice,
) -> IdeResult<ServerRefactored> {
    let _ = (host, window);
    Err(IdeError::unavailable("Java move refactoring is not supported"))
}

#[command(trust = trusted)]
pub async fn lsp_signature_info(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
) -> IdeResult<MethodSignature> {
    // The signature of the method at `pos`, for Change Signature.
    let project = host.project(window)?;
    let python = project.documents.language(doc)?.as_str() == "python";
    let cancel = host.begin_request(request);
    let result = if python {
        crate::python_signature::signature_info(host, window, doc, pos, cancel).await
    } else {
        Err(IdeError::unavailable("Change Signature is not supported for this language"))
    };
    host.end_request(request);
    result
}

#[allow(clippy::too_many_arguments)]
#[command(trust = trusted)]
pub async fn lsp_change_signature(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    signature: MethodSignature,
    _delegate: bool,
    confirmation: Option<String>,
) -> IdeResult<ServerRefactored> {
    // Checks changing the method at `pos` to `signature` and computes the edit without applying it.
    let project = host.project(window)?;
    let documents = project.documents.clone();
    let version = blocking(move || documents.version(doc)).await?;
    let python = project.documents.language(doc)?.as_str() == "python";
    let cancel = host.begin_request(request);
    let result = if python {
        crate::python_signature::change_signature(host, window, doc, pos, signature, confirmation, cancel).await
    } else {
        Err(IdeError::unavailable("Change Signature is not supported for this language"))
    };
    host.end_request(request);
    let mut changed = result?;
    blocking(move || {
        if project.documents.version(doc)? != version {
            return Err(ide_core::IdeError::new(
                ide_core::error::ErrorKind::OutOfSync,
                "document changed while computing the refactoring; request it again",
            ));
        }
        if let Some(edit) = &mut changed.edit {
            project.documents.prepare_workspace_edit(edit)?;
        }
        Ok(changed)
    })
    .await
}

fn json_argument(args: &str) -> IdeResult<serde_json::Value> {
    serde_json::from_str(args).map_err(|e| IdeError::invalid(format!("invalid refactoring arguments: {e}")))
}

fn json_strings(values: Vec<serde_json::Value>) -> Vec<String> {
    values.iter().map(serde_json::Value::to_string).collect()
}

#[command(trust = trusted)]
pub async fn lsp_java_move_destinations(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    _kind: String,
    args: String,
) -> IdeResult<Vec<String>> {
    // For Python (`python_move`), the movable names of the module.
    let args = json_argument(&args)?;
    let project = host.project(window)?;
    let cancel = host.begin_request(request);
    if project.documents.language(doc)?.as_str() == "python" {
        let found = crate::python_move::symbols(host, window, doc, args, cancel).await;
        host.end_request(request);
        return found.map(json_strings);
    }
    host.end_request(request);
    Err(IdeError::unavailable("Java move refactoring is not supported"))
}

#[command(trust = trusted)]
pub async fn lsp_java_source_types(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _project_name: Option<String>,
) -> IdeResult<Vec<String>> {
    let _ = (host, window);
    Err(IdeError::unavailable("Java move refactoring is not supported"))
}

#[allow(clippy::too_many_arguments)]
#[command(trust = trusted)]
pub async fn lsp_java_move(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    _kind: String,
    args: String,
    confirmation: Option<String>,
) -> IdeResult<ServerRefactored> {
    let args = json_argument(&args)?;
    let project = host.project(window)?;
    let cancel = host.begin_request(request);
    let result = if project.documents.language(doc)?.as_str() == "python" {
        crate::python_move::move_symbols(host, window, doc, args, confirmation, cancel).await
    } else {
        Err(IdeError::unavailable("Java move refactoring is not supported"))
    };
    host.end_request(request);
    let mut moved = result?;
    blocking(move || {
        if let Some(edit) = &mut moved.edit {
            project.documents.prepare_workspace_edit(edit)?;
        }
        Ok(moved)
    })
    .await
}

#[command(trust = trusted)]
pub async fn lsp_extract_interface_info(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
) -> IdeResult<ExtractInterfaceInfo> {
    let _ = (host, window);
    Err(IdeError::unavailable("Extract Interface is not supported"))
}

#[allow(clippy::too_many_arguments)]
#[command(trust = trusted)]
pub async fn lsp_extract_interface(
    host: &Host,
    window: &str,
    _request: RequestId,
    _doc: DocId,
    _pos: Pos,
    _members: Vec<String>,
    _name: String,
    _destination: String,
    _confirmation: Option<String>,
) -> IdeResult<ServerRefactored> {
    let _ = (host, window);
    Err(IdeError::unavailable("Extract Interface is not supported"))
}

/// Computes the rename edit without applying it, so the UI can preview conflicts.
#[command(trust = trusted)]
pub async fn lsp_rename(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    new_name: String,
) -> IdeResult<Renamed> {
    let project = host.project(window)?;
    let documents = project.documents.clone();
    let version = blocking(move || documents.version(doc)).await?;
    let cancel = host.begin_request(request);
    let result = async {
        let mut renamed = project.lsp.rename(doc, pos, new_name, cancel.clone()).await?;
        if cancel.is_cancelled() {
            return Err(ide_core::IdeError::cancelled());
        }
        blocking(move || {
            if project.documents.version(doc)? != version {
                return Err(ide_core::IdeError::new(
                    ErrorKind::OutOfSync,
                    "document changed while computing rename; request it again",
                ));
            }
            project.documents.prepare_workspace_edit(&mut renamed.edit)?;
            if cancel.is_cancelled() {
                return Err(ide_core::IdeError::cancelled());
            }
            Ok(renamed)
        })
        .await
    }
    .await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_format(
    host: &Host,
    window: &str,
    doc: DocId,
    range: Option<Range>,
    options: FormatOptions,
) -> IdeResult<Vec<TextEdit>> {
    crate::formatter::format(host, window, doc, range, options).await
}

#[command(trust = trusted)]
pub async fn lsp_format_text(
    host: &Host,
    window: &str,
    path: std::path::PathBuf,
    text: String,
    options: FormatOptions,
) -> IdeResult<Vec<TextEdit>> {
    crate::formatter::format_text(host, window, path, text, options).await
}

/// Apply Ruff's safe lint fixes (`ruff check --fix-only`) to the current unsaved Python document.
#[command(trust = trusted)]
pub async fn ruff_fix(host: &Host, window: &str, doc: DocId) -> IdeResult<Vec<TextEdit>> {
    crate::formatter::ruff_fix(host, window, doc).await
}

/// Apply Ruff's safe lint fixes to a Python text snapshot without writing the file.
#[command(trust = trusted)]
pub async fn ruff_fix_text(
    host: &Host,
    window: &str,
    path: std::path::PathBuf,
    text: String,
) -> IdeResult<Vec<TextEdit>> {
    crate::formatter::ruff_fix_text(host, window, path, text).await
}

#[command(trust = trusted)]
pub async fn lsp_source_action_text(
    host: &Host,
    window: &str,
    path: std::path::PathBuf,
    text: String,
    kind: String,
    request: RequestId,
) -> IdeResult<Vec<TextEdit>> {
    let project = host.project(window)?;
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(IdeError::invalid("a text snapshot requires a file path"));
    }
    if text.len() as u64 > project.documents.max_code_insight_bytes() {
        return Ok(Vec::new());
    }
    let language = project.documents.language_of(&path, text.lines().next()).language;
    let cancel = host.begin_project_read_request(window, request);
    let result = project.lsp.source_action_text(&path, &language, &text, &kind, &cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_snapshot_diagnostics(
    host: &Host,
    window: &str,
    path: std::path::PathBuf,
    text: String,
    request: RequestId,
) -> IdeResult<Vec<ide_core::Diagnostic>> {
    let project = host.project(window)?;
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(IdeError::invalid("a text snapshot requires a file path"));
    }
    if text.len() as u64 > project.documents.max_code_insight_bytes() {
        return Ok(Vec::new());
    }
    let language = project.documents.language_of(&path, text.lines().next()).language;
    let cancel = host.begin_project_read_request(window, request);
    let result = project.lsp.snapshot_diagnostics(&path, &language, &text, &cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_snapshot_completion(
    host: &Host,
    window: &str,
    path: std::path::PathBuf,
    text: String,
    pos: Pos,
    request: RequestId,
) -> IdeResult<Vec<CompletionItem>> {
    let project = host.project(window)?;
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(IdeError::invalid("a text snapshot requires a file path"));
    }
    if text.len() as u64 > project.documents.max_code_insight_bytes() {
        return Ok(Vec::new());
    }
    let language = project.documents.language_of(&path, text.lines().next()).language;
    let cancel = host.begin_project_read_request(window, request);
    let result = project.lsp.snapshot_completion(&path, &language, &text, pos, &cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_inlay_hints(host: &Host, window: &str, doc: DocId, range: Range) -> IdeResult<Vec<InlayHint>> {
    host.project(window)?.lsp.inlay_hints(doc, range).await
}

/// Puts the working copy back on `path`'s servers when a revision pane goes away, so the pane's session never outlives it (a file nobody else has open closes with the pane and needs no restore).
#[command(trust = trusted)]
pub fn lsp_restore_revision(host: &Host, window: &str, path: String) -> IdeResult<bool> {
    let project = host.project(window)?;
    Ok(project.lsp.restore_revision_path(std::path::Path::new(&path), false, None))
}

#[command(trust = trusted)]
pub async fn lsp_semantic_tokens(host: &Host, window: &str, doc: DocId) -> IdeResult<Option<SemanticTokens>> {
    // A revision pane's colours would need the server's revision token request;
    // until it exists, no tokens is the honest answer (not an error).
    if is_revision_document(host, window, doc).is_some() {
        return Ok(None);
    }
    host.project(window)?.lsp.semantic_tokens(doc).await
}

#[command(trust = trusted)]
pub async fn lsp_code_lens(host: &Host, window: &str, doc: DocId) -> IdeResult<Vec<CodeLens>> {
    host.project(window)?.lsp.code_lens(doc).await
}

/// Links in a document (`href`s, Markdown links, `#include`s…) from its language servers.
#[command(trust = trusted)]
pub async fn lsp_document_links(host: &Host, window: &str, doc: DocId) -> IdeResult<Vec<DocumentLink>> {
    host.project(window)?.lsp.document_links(doc).await
}

/// Colors in a document from its language servers (Tailwind classes, CSS values…).
#[command(trust = trusted)]
pub async fn lsp_document_colors(host: &Host, window: &str, doc: DocId) -> IdeResult<Vec<DocumentColor>> {
    host.project(window)?.lsp.document_colors(doc).await
}

/// How the server that reported `color` writes it with new components.
#[command(trust = trusted)]
pub async fn lsp_color_presentations(
    host: &Host,
    window: &str,
    doc: DocId,
    color: DocumentColor,
) -> IdeResult<Vec<ColorPresentation>> {
    host.project(window)?.lsp.color_presentations(doc, color).await
}

#[command(trust = trusted)]
pub async fn lsp_call_hierarchy(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    direction: HierarchyDirection,
) -> IdeResult<CallHierarchy> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = lsp.call_hierarchy(doc, pos, direction, cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_type_hierarchy(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    direction: HierarchyDirection,
) -> IdeResult<Vec<HierarchyItem>> {
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = lsp.type_hierarchy(doc, pos, direction, cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_prepare_type_hierarchy(
    host: &Host,
    window: &str,
    doc: DocId,
    pos: Pos,
) -> IdeResult<Option<HierarchyItem>> {
    host.project(window)?.lsp.prepare_type_hierarchy(doc, pos).await
}

#[command(trust = always)]
pub fn lsp_servers(host: &Host, window: &str) -> IdeResult<Vec<ServerInfo>> {
    Ok(host.project(window)?.lsp.servers())
}

#[command(trust = always)]
pub fn lsp_document_servers(host: &Host, window: &str, doc: DocId) -> IdeResult<Vec<ServerId>> {
    Ok(host.project(window)?.lsp.document_servers(doc))
}

/// Answers a server's `window/showMessageRequest` question (`null`: dismissed). It runs where the
/// language server runs: the question waits in that process, a remote project's server included.
#[command(trust = trusted)]
pub fn lsp_message_request_answer(id: u32, choice: Option<String>) -> IdeResult<()> {
    ide_lsp::answer_message_request(id, choice);
    Ok(())
}

/// Re-emits the language servers' current diagnostics (the UI loaded after they arrived).
#[command(trust = always)]
pub fn lsp_resend_diagnostics(host: &Host, window: &str) -> IdeResult<()> {
    host.project(window)?.lsp.resend_diagnostics();
    Ok(())
}

#[command(trust = trusted)]
pub async fn lsp_restart(host: &Host, window: &str, server: ServerId) -> IdeResult<()> {
    let project = host.project(window)?;
    project.lsp.restart(server).await?;
    Ok(())
}

/// Stops a language server; it starts again when a file it serves is opened.
#[command(trust = trusted)]
pub async fn lsp_stop(host: &Host, window: &str, server: ServerId) -> IdeResult<()> {
    host.project(window)?.lsp.stop(server).await
}

/// Restarts the language servers named `name` in every open project, so a tool installed or
/// updated from one window is what all of them run (not only that window's project).
pub async fn lsp_restart_named(host: &Host, name: &str) -> IdeResult<()> {
    for project in host.projects() {
        let ids: Vec<ServerId> = project.lsp.servers().into_iter().filter(|s| s.name == name).map(|s| s.id).collect();
        if ids.is_empty() {
            continue;
        }
        for id in ids {
            if let Err(e) = project.lsp.restart(id).await {
                tracing::warn!(server = name, root = %project.root.display(), "restart after a tool update: {e}");
            }
        }
    }
    Ok(())
}

/// Applies a (previewed) workspace edit, e.g. after rename confirmation.
#[command(trust = always)]
pub async fn apply_workspace_edit(host: &Host, window: &str, edit: WorkspaceEdit) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || {
        record_before_multi_file_edit(&project, &edit);
        project.documents.apply_workspace_edit(&edit)
    })
    .await
}

/// [`apply_workspace_edit`] for the MCP server's tools: undoable the same way, but the UI does
/// not announce it as a refactoring.
pub async fn apply_agent_workspace_edit(host: &Host, window: &str, edit: WorkspaceEdit) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || {
        record_before_multi_file_edit(&project, &edit);
        project.documents.apply_agent_workspace_edit(&edit)
    })
    .await
}

/// Multi-file edits leave a Local History point to go back to.
fn record_before_multi_file_edit(project: &crate::Project, edit: &WorkspaceEdit) {
    let paths: Vec<&std::path::Path> = edit
        .files
        .iter()
        .filter_map(|f| match f {
            ide_core::FileEdit::Edit { path, .. } => Some(&**path),
            _ => None,
        })
        .collect();
    if edit.files.len() > 1 {
        project.record_before_refactoring(&paths, "Apply changes");
    }
}

#[command(trust = always)]
pub async fn prepare_workspace_edit(host: &Host, window: &str, mut edit: WorkspaceEdit) -> IdeResult<WorkspaceEdit> {
    let project = host.project(window)?;
    blocking(move || {
        project.documents.prepare_workspace_edit(&mut edit)?;
        Ok(edit)
    })
    .await
}

#[command(trust = always)]
pub async fn undo_workspace_edit(host: &Host, window: &str, id: u32) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || project.documents.undo_workspace_edit(id)).await
}

#[command(trust = always)]
pub async fn redo_workspace_edit(host: &Host, window: &str, id: u32) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || project.documents.redo_workspace_edit(id)).await
}

/// Runs a server command (`workspace/executeCommand`), e.g. a completion item's
/// follow-up command. Edits the server requests arrive via `workspace/applyEdit`.
#[command(trust = trusted)]
pub async fn lsp_execute_command(host: &Host, window: &str, doc: DocId, command: Command) -> IdeResult<()> {
    host.project(window)?.lsp.execute_command(doc, command).await
}

#[command(trust = trusted)]
pub async fn lsp_resolve_command(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    server: ServerId,
    command: Command,
    answers: Vec<FormAnswer>,
) -> IdeResult<Option<CommandForm>> {
    // Resolves an interactive command without applying edits or executing it.
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = lsp.resolve_command(doc, server, command, answers, cancel).await;
    host.end_request(request);
    result
}

#[command(trust = trusted)]
pub async fn lsp_resolve_enum(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    server: ServerId,
    query: EnumQuery,
) -> IdeResult<Vec<FormEnumEntry>> {
    // Lists a lazyEnum form field's entries for the user's query; never applies edits.
    let lsp = host.project(window)?.lsp.clone();
    let cancel = host.begin_request(request);
    let result = lsp.resolve_enum(doc, server, query, cancel).await;
    host.end_request(request);
    result
}
#[command(trust = trusted)]
pub async fn lsp_execute_code_action(
    host: &Host,
    window: &str,
    request: RequestId,
    doc: DocId,
    action: CodeAction,
    answers: Vec<FormAnswer>,
) -> IdeResult<Vec<ide_core::IpcPath>> {
    // Applies an explicitly invoked action after the interactive answers have been validated.
    let project = host.project(window)?;
    let cancel = host.begin_request(request);
    let result = async {
        if cancel.is_cancelled() {
            return Err(ide_core::IdeError::cancelled());
        }
        let edited = action.edit.is_some();
        if let Some(edit) = action.edit {
            let documents = project.documents.clone();
            tokio::task::spawn_blocking(move || documents.apply_workspace_edit(&edit))
                .await
                .map_err(|e| ide_core::IdeError::internal(e.to_string()))??;
        }
        match action.command {
            Some(command) if edited && is_client_follow_up(&project, doc, Some(action.server), &command).await => {
                Ok(Vec::new())
            }
            Some(command) => project
                .lsp
                .execute_action_command(doc, action.server, command, answers, cancel)
                .await
                .map(|paths| paths.into_iter().map(ide_core::IpcPath::from).collect()),
            None => Ok(Vec::new()),
        }
    }
    .await;
    host.end_request(request);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn python_optimize_imports_without_a_server_runs_ruff_on_the_unsaved_text() {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let root = base.join("project");
        std::fs::create_dir(&root).unwrap();
        let file = root.join("main.py");
        std::fs::write(&file, "import os\n").unwrap();
        std::fs::write(root.join("notes.txt"), "import sys\n").unwrap();
        // A stand-in Ruff that checks its arguments and removes the unused import.
        let ruff = base.join("ruff");
        std::fs::write(
            &ruff,
            "#!/bin/sh\n[ \"$1 $2 $3 $4 $5\" = \"check --extend-select I --fixable I,F401\" ] || exit 2\nsed '/^import sys$/d'\n",
        )
        .unwrap();
        std::fs::set_permissions(&ruff, std::fs::Permissions::from_mode(0o755)).unwrap();
        let host = crate::Host::new(crate::HostConfig {
            config_dir: base.join("config"),
            data_dir: base.join("data"),
            local_data_dir: base.join("local"),
            languages: std::sync::Arc::new(ide_language::LanguageRegistry::load(None).unwrap()),
            syntax: std::sync::Arc::default(),
            sink_for: Box::new(|_| std::sync::Arc::new(|_| {})),
            owner: |w| w,
            runtime: tokio::runtime::Handle::current(),
            project_environment: false,
        });
        host.trust.decide(&root, true, false).unwrap();
        let project = host.open_project("main", &root).unwrap();
        project
            .settings
            .set(
                ide_workspace::settings::SettingsScope::Project,
                "languages.ruff.path",
                ruff.to_string_lossy().into_owned().into(),
            )
            .unwrap();
        let doc = project.documents.open(&file).unwrap().id;
        project
            .documents
            .apply_edits(
                doc,
                &[TextEdit { range: Range::new(Pos::default(), Pos::default()), new_text: "import sys\n".into() }],
            )
            .unwrap();
        let cancel = CancellationToken::new();
        let only = [ORGANIZE_IMPORTS.to_owned()];
        // A server that offers organize imports keeps the request to itself.
        let server = CodeAction { kind: Some(ORGANIZE_IMPORTS.into()), ..action_stub() };
        let kept =
            with_ruff_organize_imports(&host, "main", doc, &only, Ok(vec![server]), cancel.clone()).await.unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].server, ServerId(7));
        // No server: the Ruff action, for the editor and the MCP tools alike.
        let no_server = Err(ide_core::IdeError::unavailable("no server"));
        let mut actions =
            with_ruff_organize_imports(&host, "main", doc, &only, no_server, cancel.clone()).await.unwrap();
        assert_eq!(actions.len(), 1);
        let action = actions.remove(0);
        assert_eq!(action.kind.as_deref(), Some("source.organizeImports.ruff"));
        assert!(organizes_imports(&action) && action.disabled_reason.is_none());
        let Some(ide_core::FileEdit::Edit { edits, .. }) = action.edit.unwrap().files.into_iter().next() else {
            panic!("no edit")
        };
        // "import sys\nimport os\n" loses "sys\nimport " and keeps "import os\n".
        assert_eq!(edits, [TextEdit { range: Range::new(Pos::new(0, 7), Pos::new(1, 7)), new_text: String::new() }]);
        assert_eq!(std::fs::read_to_string(file).unwrap(), "import os\n");
        let imports_only = root.join("imports_only.py");
        std::fs::write(&imports_only, "import sys\n").unwrap();
        let imports_only = project.documents.open(&imports_only).unwrap().id;
        let (_, edits) =
            crate::formatter::python_import_edits(&host, "main", imports_only, cancel.clone()).await.unwrap().unwrap();
        assert_eq!(edits, [TextEdit { range: Range::new(Pos::default(), Pos::new(1, 0)), new_text: String::new() }]);
        let text = project.documents.open(&root.join("notes.txt")).unwrap().id;
        assert!(ruff_organize_imports(&host, "main", text, cancel.clone()).await.unwrap().is_none());
        assert!(
            with_ruff_organize_imports(&host, "main", doc, &[], Ok(Vec::new()), cancel.clone())
                .await
                .unwrap()
                .is_empty()
        );
        for kind in [ErrorKind::Cancelled, ErrorKind::OutOfSync, ErrorKind::InvalidInput] {
            let error = IdeError::new(kind, "must propagate");
            let result = with_ruff_organize_imports(&host, "main", doc, &only, Err(error), cancel.clone()).await;
            assert_eq!(result.unwrap_err().kind, kind);
        }
        cancel.cancel();
        let result = with_ruff_organize_imports(&host, "main", doc, &only, Ok(Vec::new()), cancel).await;
        assert_eq!(result.unwrap_err().kind, ErrorKind::Cancelled);
    }

    #[cfg(unix)]
    fn action_stub() -> CodeAction {
        CodeAction {
            title: String::new(),
            diagnostics: Vec::new(),
            original_diagnostics: None,
            kind: None,
            is_preferred: false,
            disabled_reason: None,
            edit: None,
            command: None,
            data: None,
            server: ServerId(7),
        }
    }

    #[test]
    fn generated_ide_helpers_give_way_to_real_declarations() {
        let at = |path: &str| Location { path: path.into(), range: Range::default(), uri: None };
        let paths =
            |found: Vec<Location>| found.into_iter().map(|l| l.path.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let real = at("/app/app/Models/User.php");
        let helper = at("/app/_ide_helper_models.php");
        let meta = at("/app/.phpstorm.meta.php");
        let vendor = at("/app/vendor/_laravel_idea/_ide_helper.php");
        assert_eq!(
            paths(without_generated_helpers(vec![helper.clone(), real.clone(), meta.clone(), vendor])),
            ["/app/app/Models/User.php"]
        );
        assert_eq!(
            paths(without_generated_helpers(vec![helper.clone(), meta.clone()])),
            ["/app/_ide_helper_models.php", "/app/.phpstorm.meta.php"]
        );
        assert!(without_generated_helpers(Vec::new()).is_empty());
    }
}

#[cfg(test)]
mod revision_tests {
    #[test]
    fn revision_lines_map_to_the_working_copy() {
        let head = "a\nb\nc\nd\ne\n";
        let working = "a\nb\nX\nY\nc\nD1\nD2\ne\n";
        let map = super::LineMap::new(head, working);
        assert_eq!(map.map(0), 0);
        assert_eq!(map.map(1), 1);
        assert_eq!(map.map(2), 4);
        assert_eq!(map.map(3), 5);
        assert_eq!(map.map(4), 7);
    }

    #[test]
    fn unchanged_files_keep_their_lines() {
        let text = "a\nb\nc\n";
        assert_eq!(super::LineMap::new(text, text).map(2), 2);
    }

    #[test]
    fn word_at_reads_the_identifier_around_the_caret() {
        let text = "let alpha = beta;\n";
        assert_eq!(super::word_at(text, super::Pos::new(0, 4)), Some("alpha".into()));
        assert_eq!(super::word_at(text, super::Pos::new(0, 6)), Some("alpha".into()));
        // The caret right after the word still belongs to it.
        assert_eq!(super::word_at(text, super::Pos::new(0, 9)), Some("alpha".into()));
        // On the separator: no word.
        assert_eq!(super::word_at(text, super::Pos::new(0, 10)), None);
        assert_eq!(super::word_at(text, super::Pos::new(3, 0)), None);
    }

    #[test]
    fn identifier_col_picks_the_whole_identifier_nearest_the_caret() {
        assert_eq!(super::identifier_col("foo.bar foo", "foo", 8), Some(8));
        assert_eq!(super::identifier_col("foo.bar foo", "foo", 0), Some(0));
        assert_eq!(super::identifier_col("foo.bar foo", "baz", 0), None);
        // A substring inside a longer identifier is not a whole identifier.
        assert_eq!(super::identifier_col("xfoox", "foo", 1), None);
    }

    #[test]
    fn line_map_lands_deleted_lines_on_their_replacement() {
        let map = super::LineMap::new("a\nb\nc\n", "a\nc\n");
        assert_eq!(map.map(0), 0);
        assert_eq!(map.map(1), 1);
        assert_eq!(map.map(2), 1);
    }

    #[test]
    fn shared_lines_need_no_switch() {
        use super::*;
        let pos = Pos::new(1, 1);
        let head = "a\r\nb\r\nc\r\n";
        assert_eq!(shared_position(head, "a\nb\nc", pos), Some(pos));
        assert_eq!(shared_position(head, "new\na\nb\nc", pos), Some(Pos::new(2, 1)));
        assert_eq!(shared_position(head, "a\nb\nc", Pos::new(2, 0)), Some(Pos::new(2, 0)));
        for other in ["a\nb \nc", "a\n b\nc", "a\nb\t\nc", "a\nb\r\r\nc", "a\nB\nc", "a\nc", ""] {
            assert_eq!(shared_position(head, other, pos), None, "{other:?}");
        }
        assert_eq!(shared_position(head, head, Pos::new(9, 0)), None);
        // A deleted duplicate must not borrow the identical surviving row.
        let duplicate = "b\nb\n";
        let matches = (0..2).filter(|&line| shared_position(duplicate, "b\n", Pos::new(line, 0)).is_some()).count();
        assert_eq!(matches, 1);
    }

    #[test]
    fn a_shared_line_is_asked_in_the_working_copy() {
        let revision = "head\nb.do(work)\ntail\n";
        let working = "head\nnow := clock()\nb.do(work)\ntail\n";
        // `b.do(work)` sits on line 1 of the revision and line 2 of the working
        // copy; the same bytes, so the same column answers for it there.
        assert_eq!(super::shared_position(revision, working, super::Pos::new(1, 2)), Some(super::Pos::new(2, 2)));
        assert_eq!(super::shared_position(revision, working, super::Pos::new(2, 0)), Some(super::Pos::new(3, 0)));
        // Lines only one side has stay on the revision's text: the working copy
        // has no identifier there to ask about.
        assert_eq!(
            super::shared_position("head\nb.do(work)\ntail\n", "head\nb.speak(work)\ntail\n", super::Pos::new(1, 2)),
            None
        );
    }

    #[test]
    fn revision_hits_map_onto_the_working_copy() {
        use super::*;
        let revision = "a\nb\nc\n";
        let working = "a\nX\nb\nc\n";
        let path = std::path::PathBuf::from("C:/repo/src/Main.java");
        let mut refs = References::default();
        refs.locations.push(Location {
            path: path.clone().into(),
            range: Range { start: Pos::new(1, 0), end: Pos::new(1, 3) },
            uri: None,
        });
        refs.locations.push(Location {
            path: std::path::PathBuf::from("C:/repo/src/Other.java").into(),
            range: Range { start: Pos::new(1, 0), end: Pos::new(1, 3) },
            uri: None,
        });
        map_revision_references(&mut refs, revision, working, &path);
        // Line 1 ("b") moved down by the inserted line; the other file's hit stands.
        assert_eq!(refs.locations[0].range.start.line, 2);
        assert_eq!(refs.locations[0].range.end.line, 2);
        assert_eq!(refs.locations[1].range.start.line, 1);
    }

    #[test]
    fn a_changed_line_lands_on_the_line_that_still_holds_the_word() {
        use super::*;
        let revision = "head\n_ = b.Handle(request)\ntail\n";
        let working = "head\nstarted := clock()\nif err := b.Handle(request); err != nil {\n}\ntail\n";
        let path = std::path::PathBuf::from("C:/repo/src/service.go");
        let mut refs = References::default();
        refs.locations.push(Location {
            path: path.clone().into(),
            range: Range { start: Pos::new(1, 6), end: Pos::new(1, 12) },
            uri: None,
        });
        refs.classified.push(ClassifiedReference {
            location: refs.locations[0].clone(),
            kind: ReferenceKind::Unknown,
            access: None,
            text: None,
        });
        map_revision_references(&mut refs, revision, working, &path);
        assert_eq!(refs.classified[0].location.range, refs.locations[0].range);
        // The segment's first line is a pure insertion without the word; the
        // rewrite below it still calls `b.Handle`.
        assert_eq!(refs.locations.len(), 1);
        assert_eq!(refs.locations[0].range.start.line, 2);
        assert_eq!(refs.locations[0].range, Range::new(Pos::new(2, 12), Pos::new(2, 18)));
    }

    #[test]
    fn a_hit_beyond_the_revision_cannot_be_mapped_to_its_last_row() {
        use super::*;
        let revision = "b.Handle()\n";
        let working = "intro\nstart()\nreturn b.Handle()\nend\n";
        let path = Path::new("service.go");
        let mut refs = References::default();
        for line in [0, 1, 4] {
            let location = Location {
                path: path.to_path_buf().into(),
                range: Range::new(Pos::new(line, 2), Pos::new(line, 8)),
                uri: None,
            };
            refs.locations.push(location.clone());
            refs.classified.push(ClassifiedReference {
                location,
                kind: ReferenceKind::Unknown,
                access: None,
                text: None,
            });
        }
        map_revision_references(&mut refs, revision, working, path);
        assert_eq!(refs.locations.len(), 1);
        assert_eq!(refs.classified.len(), 1);
        assert_eq!(refs.locations[0].range, Range::new(Pos::new(2, 9), Pos::new(2, 15)));
        assert_eq!(refs.classified[0].location.range, refs.locations[0].range);
    }

    #[test]
    fn ambiguous_or_missing_words_keep_the_previous_landing() {
        use super::*;
        let revision = "head\n_ = b.Handle(request)\ntail\n";
        for segment in [
            "new()\nother()\n",
            "new()\nHandleMore()\n$Handle()\n",
            "new()\nb.Handle(request)\nc.Handle(other)\n",
            "new()\nb.Handle(Handle())\n",
            "new()\na()\nb()\nc()\nd.Handle()\n",
            "",
        ] {
            let working = format!("head\n{segment}tail\nHandle()\n");
            let original = Range::new(Pos::new(1, 6), Pos::new(1, 12));
            let mut range = original;
            LineMap::new(revision, &working).map_range(revision, &mut range);
            assert_eq!(range, original, "{segment:?}");
        }
    }

    #[test]
    fn a_unique_match_preserves_utf16_width_and_a_repeated_source_stays_put() {
        use super::*;
        let working = "intro\nlog()\n/*𐐀*/ Handle()\nend\n";
        for (revision, expected) in
            [("intro\nb.Handle()\nend\n", Pos::new(2, 7)), ("intro\nb.Handle()\nc.Handle()\nend\n", Pos::new(1, 2))]
        {
            let mut range = Range::new(Pos::new(1, 2), Pos::new(1, 8));
            LineMap::new(revision, working).map_range(revision, &mut range);
            assert_eq!(range, Range::new(expected, Pos::new(expected.line, expected.col + 6)));
        }
    }
}

ide_command::domain!(
    lsp:
    apply_workspace_edit,
    lsp_apply_code_action,
    lsp_call_hierarchy,
    lsp_can_download_sources,
    lsp_change_signature,
    lsp_code_action_query,
    lsp_code_actions,
    lsp_code_lens,
    lsp_color_presentations,
    lsp_completion,
    lsp_document_colors,
    lsp_document_highlights,
    lsp_edit_argument,
    lsp_doc_comment_stub,
    lsp_editable_arguments,
    lsp_document_links,
    lsp_exception_class_at,
    lsp_execute_code_action,
    lsp_execute_command,
    lsp_extract_interface,
    lsp_extract_interface_info,
    lsp_format,
    lsp_format_text,
    ruff_fix,
    ruff_fix_text,
    lsp_snapshot_completion,
    lsp_snapshot_diagnostics,
    lsp_source_action_text,
    lsp_goto,
    lsp_goto_implementation,
    lsp_gotos,
    lsp_hierarchy_members,
    lsp_hierarchy_refactor,
    lsp_move_info,
    lsp_move_edit,
    lsp_hover,
    lsp_hover_append,
    lsp_mouse_hover,
    lsp_implementation_locations,
    lsp_file_references,
    lsp_spring_bean_markers,
    lsp_spring_aop_markers,
    lsp_spring_aop_advised,
    lsp_spring_event_markers,
    lsp_switch_source_header,
    lsp_source_definition,
    lsp_open_typescript_file,
    lsp_move_to_file_targets,
    lsp_implementations,
    lsp_inlay_hints,
    lsp_inline_completion,
    lsp_java_move,
    lsp_java_move_destinations,
    lsp_java_source_types,
    lsp_library_source_origin,
    lsp_library_sources,
    lsp_message_request_answer,
    lsp_prepare_rename,
    lsp_prepare_type_hierarchy,
    lsp_references,
    lsp_rename,
    lsp_resend_diagnostics,
    lsp_resolve_class_file,
    lsp_resolve_code_action,
    lsp_resolve_command,
    lsp_resolve_enum,
    lsp_resolve_completion,
    lsp_restart,
    lsp_restore_revision,
    lsp_stop,
    lsp_semantic_tokens,
    lsp_servers,
    lsp_document_servers,
    lsp_signature_help,
    lsp_signature_info,
    lsp_type_hierarchy,
    lsp_virtual_document,
    lsp_workspace_symbols,
    prepare_workspace_edit,
    redo_workspace_edit,
    undo_workspace_edit,
);
