# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

OpenData is a Tauri desktop SQL IDE for macOS, Windows and Linux. Its React frontend runs in the system webview using the Islands design system.

## Users

- Developers and database administrators who connect to databases, inspect schemas, run queries and edit table data.
- SQL users who use agents to explore a catalog, write queries or review changes to SQL files.

## Product Purpose

OpenData brings database connections, SQL editing, query results and data administration into one workbench. The editor and project tools support SQL scripts and migrations. Agents can use the built-in database MCP tools and user-configured external servers.

## Positioning

A desktop SQL workbench based on OpenIDEA, with familiar keyboard shortcuts and an open-source Rust backend. The [SQL baseline](docs/linha-base-reducao-opendata.md) records the workload and measurement conditions.

## Operating Context

- Local database files, network database connections, SSH tunnels and saved credentials.
- SQL consoles, project SQL files, schema exploration and editable table grids.
- Agent tasks with permission prompts, diff review and IDE tools through MCP.
- Islands Light is the default theme. Other built-in themes and imported IntelliJ themes are available.

## Capabilities and Constraints

Hard constraints future work must preserve:

1. The default keymap and interaction habits stay the same as IDEA's.
2. All user-visible text is written in English and must also have a Chinese translation, through the text catalog (`T`, translated `aria-label`).
3. WebKit floor is Safari 15.4 (macOS 12). No regex lookbehind or `v` flag, no import attributes, and no newer runtime APIs in startup code. `scripts/check-webkit.ts` enforces this.
4. Design tokens in `src/styles/tokens.css` are the public theme API for plugins. Components use tokens only and never colour literals. A new token needs a value for every theme variant, and the docs must be regenerated with `pnpm gen:theme-docs`.
5. Every user operation is an action with a stable id, reachable from the keyboard and Find Action, not only by mouse.
6. No emoji as icons or decoration, in the UI or in user-visible text. Icons come from the `src/ui/icons.tsx` registry.
7. Performance (startup, memory, idle CPU) is the core selling point. UI work must not slow it down.

Other facts:

- Plugins are sandboxed WebAssembly components that add actions, completion, quick fixes, tool windows, custom editors, themes, file icons and languages. The plugin API is still a preview.
- UI is built from the primitives in `src/ui/` (Button, Dialog, Popup, Menu, List, Tree, Tabs and others). Workbench pieces come from contributions, not custom layout.

## Brand Commitments

- Name: OpenData. Edit the masters in `opendata-kit-visual/` and run `pnpm gen:icons` to rebuild the application icons and wordmarks.
- Not affiliated with JetBrains. IntelliJ IDEA is a trademark of JetBrains s.r.o.
- Voice is plain, short and factual. It states measurements with their conditions rather than superlatives.

## Evidence on Hand

- [SQL baseline and upgrade profile](docs/linha-base-reducao-opendata.md).
- [Workbench reduction and verification](docs/plano-reducao-opendata.md).

## Product Principles

1. **Familiar first.** Existing IDEA habits must keep working. New behaviour must not break that muscle memory.
2. **Speed is a feature.** Every surface is judged by how much it costs in startup time, memory and responsiveness.
3. **Keyboard reachable.** If something can be done, it is an action that can be found and bound.
4. **Agents work inside the IDE.** Agent work is reviewed and controlled with the IDE's own tools: diffs, worktrees and permissions.
5. **Themeable by contract.** Visual decisions go through tokens that themes and plugins can rely on.

## Accessibility & Inclusion

- Use real `<button>` and `<input>` elements or the primitives that render them. Every icon-only button has a translated `aria-label`.
- Keep focus visible and predictable. Dialogs and popups return focus to where it came from.
- A dark high-contrast theme (`dark-hc`) ships and must be kept working.
