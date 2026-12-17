import { expect, stubDesktop, test } from "./fixtures";

test("the database workbench is opt-in, opens the explorer and filters recent SQL files", async ({ page }, info) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  await page.goto("/");
  const projectTree = page.getByRole("tree", { name: "Project" });
  const editorArea = page.locator("[data-editor-area]");
  await expect(projectTree).toBeVisible();
  await expect(editorArea.getByRole("button", { name: "Recent Files" })).toBeVisible();
  await expect(editorArea.getByRole("button", { name: "Recent SQL Files" })).toHaveCount(0);
  await expect(page.locator("#splash")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("before-light.png"), animations: "disabled" });
  await page.evaluate(async () => {
    const themeModule = "/src/workbench/theme.ts";
    const { applyThemeAttributes } = await import(/* @vite-ignore */ themeModule);
    applyThemeAttributes("dark");
  });
  await page.screenshot({ path: info.outputPath("before-dark.png"), animations: "disabled" });

  await page.evaluate(async () => {
    const actionModule = "/src/platform/actions.ts";
    const { executeAction } = await import(/* @vite-ignore */ actionModule);
    await executeAction("workbench.toggleDatabaseMode");
  });
  await page.reload();
  await expect(projectTree).toBeHidden();
  const explorer = page.locator('section[aria-label="Database"]');
  await expect(explorer).toBeVisible();
  await expect(page.locator("header").getByRole("button", { name: "Query Console", exact: true })).toBeVisible();
  await expect(page.locator("#splash")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("after-light.png"), animations: "disabled" });

  await stubDesktop(page);
  await page.evaluate(() => {
    window.__ipc.handlers.recent_files = () => [
      "/dev/acme-api/README.md",
      "/dev/acme-api/queries/report.PGSQL",
      "/sample/consoles/db/inventory/console.sql",
    ];
  });
  const recent = editorArea.getByRole("button", { name: "Recent SQL Files" });
  await recent.focus();
  await page.keyboard.press("Enter");
  const popup = page.getByRole("dialog", { name: "Recent SQL Files" });
  await expect(popup.getByText("report.PGSQL", { exact: true })).toBeVisible();
  await expect(popup.getByText("console.sql", { exact: false }).first()).toBeVisible();
  await expect(popup.getByText("README.md", { exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(popup).toBeHidden();
  await expect(recent).toBeFocused();

  await page.evaluate(() => {
    window.__ipc.handlers["plugin:dialog|open"] = () => "/dev/acme-api/orders.db";
  });
  const fromFile = editorArea.getByRole("button", { name: "Data Source from File…" });
  await fromFile.focus();
  await page.keyboard.press("Enter");
  const source = page.getByRole("dialog");
  await expect(source.getByLabel("File:")).toHaveValue("/dev/acme-api/orders.db");
  await page.keyboard.press("Escape");
  await expect(source).toBeHidden();

  await page.evaluate(async () => {
    const themeModule = "/src/workbench/theme.ts";
    const { applyThemeAttributes } = await import(/* @vite-ignore */ themeModule);
    applyThemeAttributes("dark");
  });
  await page.screenshot({ path: info.outputPath("after-dark.png"), animations: "disabled" });

  await page.evaluate(async () => {
    const actionModule = "/src/platform/actions.ts";
    const { executeAction } = await import(/* @vite-ignore */ actionModule);
    await executeAction("workbench.toggleDatabaseMode");
  });
  await page.reload();
  await expect(projectTree).toBeVisible();
  await expect(editorArea.getByRole("button", { name: "Recent Files" })).toBeVisible();
});
