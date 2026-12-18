import type { EditorView } from "@codemirror/view";
import { expect, ipcCalls, stubDesktop, test } from "./fixtures";

test("asks the agent about the current SQL selection, catalog and dialect in an editable draft", async ({
  workbench: page,
}) => {
  await stubDesktop(page);
  await page.evaluate(async () => {
    const db = "/src/features/database/store.ts";
    const agent = "/src/features/agents/store.ts";
    const contributions = "/src/workbench/contributions.ts";
    const { bindConsole, setConsoleSchema, useDatabase } = await import(db);
    const { openHome, useAgents } = await import(agent);
    const { editorService } = await import(contributions);

    useAgents.setState({ sessionLocation: "editor" });
    openHome("Compare the execution plans.");
    const file = "/dev/acme-api/orders.sql";
    useDatabase.setState({
      loaded: true,
      sources: [
        { id: "other", name: "Other SQLite", driver: "sqlite" },
        {
          id: "inventory",
          name: "Inventory",
          driver: "postgres",
          url: "postgresql://private-user:private-password@private-host/db",
          host: "private-host",
          user: "private-user",
        },
      ],
    });
    bindConsole(file, "inventory:warehouse");
    setConsoleSchema(file, "sales");
    await editorService().openFile(file, { focus: true });
  });

  const editor = page.locator(".cm-editor:visible .cm-content[contenteditable=true]");
  await editor.evaluate((element) => {
    const view = (element as HTMLElement & { cmTile: { view: EditorView } }).cmTile.view;
    const sql = "SELECT total FROM orders;";
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: sql },
      selection: { anchor: 0, head: sql.length },
    });
  });
  await page.getByRole("button", { name: "Ask Agent about SQL", exact: true }).click();

  const message = page.getByRole("textbox", { name: "Message", exact: true });
  for (const text of [
    "Compare the execution plans.",
    '"connectionId": "inventory"',
    '"dialect": "postgres"',
    '"database": "warehouse"',
    '"schema": "sales"',
    '"file": "orders.sql"',
    '"selectedSql": "SELECT total FROM orders;"',
  ]) {
    await expect(message).toContainText(text);
  }
  await expect(message).not.toContainText(/private-|Other SQLite/);
  expect(await ipcCalls(page, "agent_create")).toHaveLength(0);
  expect(await ipcCalls(page, "db_execute")).toHaveLength(0);
});
