/** Registers the built-in pages as ordinary settings-page contributions and indexes their labels. */
import { commands } from "@/platform/ipc";
import { onLanguageListChanged } from "@/platform/languageList";
import { registerSettingsPage, registerSettingsPages, type SettingsPageContribution } from "@/workbench/contributions";
import { BEHAVIOR_PAGES } from "./behavior";
import { BUILTIN_PAGES as CORE_PAGES } from "./builtins";
import { DEPLOYMENT_PAGES } from "./deployment";
import { EXECUTION_PAGES } from "./execution";
import { LANGUAGE_PAGES } from "./languages";
import { RUN_TARGET_PAGES } from "./runTargets";
import { EDITOR_PAGES, codeStyleLanguagePages } from "./editor";
import { MCP_SERVER_PAGE } from "./mcpServer";
import { preloadBuiltinPage } from "./lazyPage";
import { OptionsPage } from "./OptionsPage";
import { REMOTE_DEVELOPMENT_PAGE } from "./remoteDevelopment";
import { WEB_SERVER_PAGE } from "./webServer";
import { SCOPE_PAGES } from "./scopes";
import { SETTINGS_SYNC_PAGE } from "./settingsSync";
import { flattenOptions, specLabels, type PageSpec } from "./spec";
import { SSH_PAGES } from "./ssh";
import { TOOLS_PAGES } from "./tools";
import { UPDATES_PAGE, updatesPage } from "./updates";
import { VCS_PAGES } from "./vcs";

export { preloadBuiltinPage };

const BUILTIN_PAGES = [
  ...BEHAVIOR_PAGES,
  ...SCOPE_PAGES,
  UPDATES_PAGE,
  SETTINGS_SYNC_PAGE,
  ...CORE_PAGES,
  ...EDITOR_PAGES,
  ...VCS_PAGES,
  ...TOOLS_PAGES,
  ...SSH_PAGES,
  WEB_SERVER_PAGE,
];
// Pages whose component another feature registers; listed here so their option labels stay searchable.
const INDEXED_PAGES = [MCP_SERVER_PAGE];
const DEVELOPMENT_PAGES = [
  ...EXECUTION_PAGES,
  ...DEPLOYMENT_PAGES,
  ...RUN_TARGET_PAGES,
  ...LANGUAGE_PAGES,
  REMOTE_DEVELOPMENT_PAGE,
];
const specs = new Map<string, PageSpec>(
  [...BUILTIN_PAGES, ...INDEXED_PAGES, ...DEVELOPMENT_PAGES].map((p) => [p.id, p]),
);

export function builtinSpec(id: string): PageSpec | undefined {
  return specs.get(id);
}

/** Option labels of a page for the search (built-ins only; contributions use `keywords`). */
export function pageLabels(id: string): string[] {
  const spec = specs.get(id);
  if (!spec) return [];
  try {
    return [...specLabels(spec), ...(spec.dynamicLabels?.() ?? [])];
  } catch {
    return specLabels(spec);
  }
}

/** Labels of a built-in page's options (each is a Search Everywhere entry). */
export function optionLabels(id: string): string[] {
  const spec = specs.get(id);
  return (spec?.sections ?? []).flatMap((s) => flattenOptions(s.options).map((o) => o.label)).filter((l) => !!l.trim());
}

function toContribution(spec: PageSpec): SettingsPageContribution {
  const component = spec.component ?? (spec.sections ? () => <OptionsPage spec={spec} /> : undefined);
  return { id: spec.id, title: spec.title, group: spec.group, order: spec.order, keywords: spec.keywords, component };
}

export function registerBuiltinPages(opts: { updates?: boolean; development?: boolean } = {}): () => void {
  const pages = opts.development
    ? [...BUILTIN_PAGES, ...DEVELOPMENT_PAGES]
    : BUILTIN_PAGES.filter((page) => page.id !== "tools.mobilePairing" && page.id !== "tools.downloadSources");
  const disposeBuiltins = registerSettingsPages(pages.filter((spec) => spec !== UPDATES_PAGE).map(toContribution));
  // Code Style › <Language> pages come from the backend's language list, which plugins change.
  let live = true;
  let disposeUpdates = () => {};
  // Builds without an update endpoint keep the page for the language servers' updates.
  const registerUpdates = (ide: boolean) => {
    if (!live) return;
    const spec = updatesPage(ide);
    specs.set(spec.id, spec);
    disposeUpdates = registerSettingsPage(toContribution(spec));
  };
  if (opts.updates !== undefined) registerUpdates(opts.updates);
  else
    void commands
      .appBuildInfo()
      .then((info) => registerUpdates(info.updates))
      .catch(() => registerUpdates(false));
  let disposeLanguagePages = () => {};
  let generation = 0;
  const loadLanguagePages = () => {
    const mine = ++generation;
    void codeStyleLanguagePages()
      .then((pages) => {
        if (!live || mine !== generation) return;
        disposeLanguagePages();
        for (const spec of pages) specs.set(spec.id, spec);
        disposeLanguagePages = registerSettingsPages(pages.map(toContribution));
      })
      .catch(() => {});
  };
  loadLanguagePages();
  const unsubscribe = onLanguageListChanged(loadLanguagePages);
  return () => {
    live = false;
    unsubscribe();
    disposeLanguagePages();
    disposeUpdates();
    disposeBuiltins();
  };
}
