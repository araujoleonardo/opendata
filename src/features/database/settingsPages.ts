import { lazyComponent } from "@/ui";
import { registerSettingsPages } from "@/workbench/contributions";

export function activateSettingsPages(): () => void {
  return registerSettingsPages([
    {
      id: "languages.sqlDialects",
      title: "SQL Dialects",
      group: "Database",
      order: 304,
      projectScope: true,
      defaultScope: "project",
      keywords: ["sql", "dialect", "oracle", "postgresql", "paths", "glob"],
      component: lazyComponent(() => import("./SqlDialectsPage").then((m) => m.SqlDialectsPage)),
    },
    {
      id: "languages.sqlResolutionScopes",
      title: "SQL Resolution Scopes",
      group: "Database",
      order: 305,
      projectScope: true,
      defaultScope: "project",
      keywords: ["sql", "data source", "database", "schema", "resolve"],
      component: lazyComponent(() => import("./SqlScopesPage").then((m) => m.SqlScopesPage)),
    },
  ]);
}
