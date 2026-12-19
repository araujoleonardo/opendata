// ---------------------------------------------------------------------------
// Run Anything (⌃⌃) providers: features offer entries for the typed text
// and may take over running a whole command line; anything else runs as a shell command.

export interface RunAnythingItem {
  /** Optional section within the provider; the shared `recent` id merges command histories. */
  group?: { id: string; label: string };
  /** Stable within the provider. */
  key: string;
  label: string;
  detail?: string;
  icon?: string;
  /** Text put in the field when the item is completed with Tab (default: label). */
  completion?: string;
  /** Whether Enter adds the label to command history (default: true; false for actions such as opening a project). */
  addToHistory?: boolean;
  run(): void | Promise<void>;
}

/**
 * Where a terminal command line was typed: its shell's folder, `PATH` and Python environment
 * (`VIRTUAL_ENV` / `CONDA_PREFIX`), as shell integration reports them at each prompt.
 */
export interface TerminalCommandContext {
  /** Absolute. */
  cwd: string;
  env: Readonly<Record<string, string>>;
}

export interface RunAnythingProvider {
  id: string;
  /** Group heading, e.g. "Run Configurations". */
  group: string;
  /** Lower first. */
  order?: number;
  /** Matching entries for the field's text (cheap, synchronous). */
  items(query: string): RunAnythingItem[];
  /**
   * Runs `line` when it belongs to this provider; false leaves it to the next one.
   * `terminal` is given for a line typed in the terminal: it runs as the shell would run it there.
   */
  execute?(line: string, terminal?: TerminalCommandContext): boolean | Promise<boolean>;
  /**
   * Whether `execute` runs `line` as a command this provider recognizes (cheap,
   * synchronous): Markdown offers run icons for such lines in code blocks, and the
   * terminal highlights them to run with the IDE. A provider that cannot run a
   * terminal's line from its folder declines it.
   */
  accepts?(line: string, terminal?: TerminalCommandContext): boolean;
  /**
   * For providers whose entries arrive later (a plugin's answer): `listener` is called when
   * `items` would return something new, so the open popup asks again. Returns the unsubscribe.
   */
  subscribe?(listener: () => void): () => void;
}

const runAnythingProviders = new Map<string, RunAnythingProvider>();

export function registerRunAnythingProvider(p: RunAnythingProvider): () => void {
  runAnythingProviders.set(p.id, p);
  return () => {
    if (runAnythingProviders.get(p.id) === p) runAnythingProviders.delete(p.id);
  };
}

/** Registered providers in order. */
export function runAnythingProviderList(): RunAnythingProvider[] {
  return [...runAnythingProviders.values()].sort(
    (a, b) => (a.order ?? 100) - (b.order ?? 100) || a.id.localeCompare(b.id),
  );
}

/** Optional plugin test parser; the Run feature keeps the existing test tree. */
type PluginTestParser = (config: string, chunk: string) => Promise<import("@/bindings").PluginTestEvent[] | null>;
let pluginTestParser: PluginTestParser | null = null;
export function providePluginTestParser(parser: PluginTestParser): () => void {
  pluginTestParser = parser;
  return () => {
    if (pluginTestParser === parser) pluginTestParser = null;
  };
}
export function parsePluginTests(config: string, chunk: string) {
  return pluginTestParser?.(config, chunk) ?? Promise.resolve(null);
}

/** Optional selection support owned by the same host as the plugin test parser. */
type PluginTestSelector = (config: string, tests: string[][]) => Promise<string[] | null>;
let pluginTestSelector: PluginTestSelector | null = null;
export function providePluginTestSelector(selector: PluginTestSelector): () => void {
  pluginTestSelector = selector;
  return () => {
    if (pluginTestSelector === selector) pluginTestSelector = null;
  };
}
export function selectPluginTests(config: string, tests: string[][]) {
  return pluginTestSelector?.(config, tests) ?? Promise.resolve(null);
}
