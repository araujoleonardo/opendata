/**
 * Feature activation. Each feature exports `activate(): void | (() => void)`
 * that registers actions, tool windows, status items and services, returning
 * a disposer. The editor provides the editor service; app must install its launch
 * barrier before welcome can restore a remembered project.
 */
import { activate as mcp } from "./mcp";
import { activate as projectTrust } from "./project-trust";
import { activate as editor } from "@/editor/core";
import { activate as editorLsp } from "@/editor/lsp";
import { activate as welcome } from "./welcome";
import { activate as projectTree } from "./project-tree";
import { activate as search } from "./search";
import { activate as codeInsight } from "./code-insight";
import { activate as vcs } from "./vcs";
import { activate as terminal } from "./terminal";
import { activate as macros } from "./macros";
import { activate as colorPreview } from "./color-preview";
import { activate as todo } from "./todo";
import { activate as settings } from "./settings";
import { deferredSettingsPages } from "./deferredSettingsPages";
import { activate as app } from "./app";
import { activate as perf } from "./perf";
import { activate as plugins } from "./plugins";
import { activate as tools } from "./tools";
import { activate as scratch } from "./scratch";
import { activate as viewers } from "./viewers";
import { activate as web } from "./web";
import { activate as github } from "./github";
import { activate as database } from "./database";
import { activate as graphql } from "./graphql";
import { activate as agents } from "./agents";
import { activate as vim } from "./vim";
import { activate as ssh } from "./ssh";
import { activate as lspMessages } from "./lsp-messages";
import { activate as whatsNew } from "./whats-new";

export type Activate = () => void | (() => void);

// Entries without a desktop activation keep their original position for the phone workbench.
const features: Array<[string, Activate?]> = [
  ["project-trust", projectTrust],
  ["editor", editor],
  ["editor-lsp", editorLsp],
  ["mcp", mcp],
  ["app", app],
  ["whats-new", whatsNew],
  ["welcome", welcome],
  ["project-tree", projectTree],
  ["search", search],
  ["code-insight", codeInsight],
  ["vcs", vcs],
  ["terminal", terminal],
  ["dotnet"],
  ["macros", macros],
  ["color-preview", colorPreview],
  ["templates"],
  ["todo", todo],
  ["settings", settings],
  ...deferredSettingsPages,
  ["perf", perf],
  ["plugins", plugins],
  ["tools", tools],
  ["scratch", scratch],
  ["viewers", viewers],
  ["web", web],
  ["github", github],
  ["database", database],
  ["graphql", graphql],
  ["deployment"],
  ["agents", agents],
  ["vim", vim],
  ["ssh", ssh],
  ["lsp-messages", lspMessages],
  ["remote-dev"],
];

export function activateAll(what: string, list: Array<[string, Activate]>): () => void {
  const disposers: Array<() => void> = [];
  for (const [name, activate] of list) {
    try {
      const d = activate();
      if (d) disposers.push(d);
    } catch (e) {
      console.error(`${what} of ${name} failed to activate`, e);
    }
  }
  return () => disposers.reverse().forEach((d) => d());
}

export function featureActivations(overrides: Readonly<Record<string, Activate>> = {}): Array<[string, Activate]> {
  return features.flatMap(([name, activate]) => {
    const callback = overrides[name] ?? activate;
    return callback ? [[name, callback]] : [];
  });
}

export function activateFeatures(): () => void {
  return activateAll("feature", featureActivations());
}
