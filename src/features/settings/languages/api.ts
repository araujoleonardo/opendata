/**
 * Interpreter / toolchain SDK cache for Project Structure.
 */
import { create } from "zustand";
import type { Sdk } from "@/platform/ipc";

export type SdkKind =
  | "jdk"
  | "python"
  | "node"
  | "go"
  | "ruby"
  | "php"
  | "rust"
  | "dotnet"
  | "flutter"
  | "zig"
  | "swift"
  | "maven"
  | "gradle"
  | "sbt";

export type { Sdk };

interface SdkCache {
  byKind: Partial<Record<SdkKind, Sdk[]>>;
  loading: Partial<Record<SdkKind, boolean>>;
  errors: Partial<Record<SdkKind, string>>;
}

export const useSdks = create<SdkCache>(() => ({ byKind: {}, loading: {}, errors: {} }));

/** Detected SDKs of `kind`; cached unless `force`. */
export function detectSdks(kind: SdkKind, force = false): Promise<Sdk[]> {
  const cached = useSdks.getState().byKind[kind];
  if (cached && !force) return Promise.resolve(cached);
  useSdks.setState((s) => ({
    byKind: { ...s.byKind, [kind]: s.byKind[kind] ?? [] },
    loading: { ...s.loading, [kind]: false },
    errors: { ...s.errors, [kind]: undefined },
  }));
  return Promise.resolve(useSdks.getState().byKind[kind] ?? []);
}

/** Drops an SDK (e.g. a JDK added by hand, then removed) from the cached list. */
export function forgetSdk(kind: SdkKind, path: string) {
  useSdks.setState((s) => ({ byKind: { ...s.byKind, [kind]: (s.byKind[kind] ?? []).filter((x) => x.path !== path) } }));
}

/** Adds an SDK (e.g. a downloaded JDK) to the cached list. */
export function rememberSdk(kind: SdkKind, sdk: Sdk) {
  useSdks.setState((s) => {
    const list = s.byKind[kind] ?? [];
    return { byKind: { ...s.byKind, [kind]: [sdk, ...list.filter((x) => x.path !== sdk.path)] } };
  });
}

/**
 * A line of tool output as a terminal shows it: backspaces erase (conda's `-\|/` spinner),
 * a carriage return starts the line over (pip's progress bar), colour and other control
 * sequences go. Null when nothing visible is left.
 */
export function terminalLine(raw: string): string | null {
  // eslint-disable-next-line no-control-regex
  const plain = raw.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]/g, "");
  let line = "";
  for (const segment of plain.split("\r")) {
    if (!segment) continue;
    let text = "";
    for (const ch of segment) {
      if (ch === "\b") text = text.slice(0, -1);
      // eslint-disable-next-line no-control-regex
      else if (ch === "\t" || !/[\x00-\x1f\x7f]/.test(ch)) text += ch;
    }
    // A carriage return overwrites from the line start; the last non-empty rewrite wins.
    if (text.trim()) line = text.length >= line.length ? text : text + line.slice(text.length);
  }
  return line.trim() ? line.trimEnd() : null;
}
