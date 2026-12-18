import { activeEditor } from "@/editor/api";
import { executeAction } from "@/platform/actions";
import { tx } from "@/platform/i18n";
import { isSameOrInside } from "@/platform/paths";
import { projectFolder, relativePath, useProject } from "@/platform/project";
import { splitTarget } from "./model";
import { projectRequest } from "./requests";
import { sqlDriverOf } from "./sql/dialect";
import { SQL_LANGUAGE } from "./sqlLanguage";
import { consoleSchema, consoleSource, loadSources, sourceById, useDatabase } from "./store";

export async function askAgentAboutSql() {
  const editor = activeEditor();
  const project = useProject.getState().project;
  if (!project?.trusted || editor?.ctx.language !== SQL_LANGUAGE || editor.ctx.virtual) return;

  const { path } = editor.ctx;
  const { doc, selection } = editor.view.state;
  const selectedSql = selection.ranges
    .filter((range) => !range.empty)
    .map(({ from, to }) => doc.sliceString(from, to))
    .join("\n");
  const current = projectRequest();
  if (!useDatabase.getState().loaded) await loadSources();
  if (!current() || activeEditor() !== editor || !useProject.getState().project?.trusted) return;

  const target = consoleSource(path);
  const source = sourceById(target);
  if (!target || !source || source.pluginOwner) return;
  const { id, database } = splitTarget(target);
  const schema = consoleSchema(path);
  const folder = projectFolder(project, path);
  const file = folder && isSameOrInside(path, folder.root) ? relativePath(project.root, path) : null;
  const context = JSON.stringify(
    {
      connectionId: id,
      sourceName: source.name,
      dialect: sqlDriverOf(source),
      ...(source.vendor ? { vendor: source.vendor } : {}),
      ...(database ? { database } : {}),
      ...(schema ? { schema } : {}),
      ...(file ? { file } : {}),
      ...(selectedSql ? { selectedSql } : {}),
    },
    null,
    2,
  );
  const prompt = tx`Help me write or refactor SQL for this context.
${context}

Use the built-in database MCP to inspect the selected connection and its catalog before drafting SQL. Use the exact connectionId and database from this context. When database is absent, use the connection's configured database. Qualify names when the selected schema matters.
Show the proposed SQL before executing it. Use execute_sql_query for a single read-only statement after I ask to run it. Leave writes and DDL for me to run in the console.
For a project SQL file, use apply_patch so I can review the diff before it is applied. For a console outside the project, return the proposed SQL in the reply.`;

  await executeAction("agents.newTask", { append: prompt });
}
