import { expect, test } from "./fixtures";

test("selected result tabs are inset from the Services pane edge", async ({ workbench: page }) => {
  await page.evaluate(async () => {
    const storePath = "/src/features/database/store.ts";
    const contributionsPath = "/src/workbench/contributions.ts";
    const { useDatabase, RESULTS_VIEW } = await import(storePath);
    const { showServiceView } = await import(contributionsPath);
    useDatabase.setState({
      loaded: true,
      results: [],
      activeResult: 0,
      output: [{ id: 1, time: 0, kind: "info", text: "Query completed" }],
    });
    showServiceView(RESULTS_VIEW);
  });
  const output = page
    .getByRole("tablist", { name: "Results", exact: true })
    .getByRole("tab", { name: "Output", exact: true });
  await expect(output).toHaveAttribute("aria-selected", "true");
  const inset = await output.evaluate((element) => {
    const strip = element.closest('[role="tablist"]')?.parentElement;
    if (!strip) throw new Error("Result tab strip is missing");
    return element.getBoundingClientRect().left - strip.getBoundingClientRect().left;
  });
  expect(inset).toBeGreaterThan(0);
});

test("Database Output keeps results and the SQL client in one header", async ({ workbench: page }, info) => {
  const panel = page.locator('section[aria-label="Database Output"]');
  await page.evaluate(async () => {
    const database = "/src/features/database/store.ts";
    const workbench = "/src/workbench/contributions.ts";
    const { useDatabase } = await import(database);
    const { toolWindowService } = await import(workbench);
    const path = "/dev/acme-api/queries/report-with-a-long-filename.sql";
    const text = "select account from public.activity";
    useDatabase.setState({
      loaded: true,
      sources: [{ id: "reports", name: "Reporting database on localhost", driver: "postgres", readOnly: true }],
      consoles: { [path]: "reports" },
      activeClientResults: { [path]: 1 },
      results: ["activity", "accounts", "permissions", "events", "regions"].map((table, index) => ({
        id: index + 1,
        title: `reports.public.${table}`,
        path,
        sourceId: "reports",
        schema: "public",
        outcome: {
          statement: { from: 0, to: text.length, text },
          error: null,
          result: {
            statement: text,
            columns: [{ name: "account", typeName: "text" }],
            rows: [["Example account"]],
            hasMore: false,
          },
        },
      })),
    });
    toolWindowService().show("databaseOutput", false);
  });
  await expect(panel.getByRole("gridcell", { name: "Example account" })).toBeVisible();
  for (const theme of ["light", "dark"]) {
    await page.evaluate(async (theme) => {
      const module = "/src/workbench/theme.ts";
      const { applyThemeAttributes } = await import(module);
      applyThemeAttributes(theme);
    }, theme);
    await panel.screenshot({ path: info.outputPath(`output-${theme}.png`), animations: "disabled" });
  }

  await page.setViewportSize({ width: 540, height: 760 });
  const client = panel.getByRole("button", { name: "SQL client" });
  const edit = panel.getByRole("button", { name: "Open Client in Editor" });
  const tabs = panel.getByRole("tablist", { name: "Results" });
  const toolbar = panel.getByRole("toolbar", { name: "Result actions" });
  const header = panel.locator("header").filter({ has: page.getByRole("tablist", { name: "Results" }) });
  await expect(header.getByText("Database Output", { exact: true })).toBeVisible();
  await expect(header.getByRole("button", { name: "SQL client" })).toBeVisible();
  const [clientBox, editBox, tabsBox, headerBox, actionBox] = await Promise.all(
    [client, edit, tabs, header, toolbar].map((locator) => locator.boundingBox()),
  );
  expect(clientBox!.x + clientBox!.width).toBeLessThanOrEqual(editBox!.x);
  expect(clientBox!.x - (tabsBox!.x + tabsBox!.width)).toBeGreaterThanOrEqual(8);
  expect(actionBox!.y).toBeCloseTo(headerBox!.y + headerBox!.height, 0);
  await client.focus();
  await expect(client).toBeFocused();
  await toolbar.getByRole("button", { name: "Table", exact: true }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(toolbar.getByRole("button", { name: "Chart", exact: true })).toBeFocused();
});
