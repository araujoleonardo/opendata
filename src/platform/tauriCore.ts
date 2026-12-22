/**
 * `@tauri-apps/api/core` as the app imports it (a Vite alias points here):
 * the package itself, except that `invoke` asks the installed route first (the
 * performance probe installs fake backends this way). `window.__TAURI_INTERNALS__.invoke`
 * is read-only, so this is the one place to hook.
 */
import {
  invoke as invokeRuntime,
  type InvokeArgs,
  type InvokeOptions,
} from "../../node_modules/@tauri-apps/api/core.js";

export * from "../../node_modules/@tauri-apps/api/core.js";
/** This process's own Tauri runtime, wherever commands are routed. */
export { invokeRuntime };

/** Handles `cmd` elsewhere, or returns null to run it in this process. */
export type InvokeRoute = (cmd: string, args?: InvokeArgs, options?: InvokeOptions) => Promise<unknown> | null;

let route: InvokeRoute | null = null;

export function setInvokeRoute(next: InvokeRoute | null) {
  route = next;
}

/** Runs `cmd` in this process's Tauri runtime, whatever route `invoke` has installed. */
export function invokeLocal<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  return invokeRuntime<T>(cmd, args, options);
}

/** Whether commands have somewhere to go besides this process's Tauri runtime (a fake backend). */
export function hasInvokeRoute(): boolean {
  return route !== null;
}

export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  return (route?.(cmd, args, options) ?? invokeLocal<T>(cmd, args, options)) as Promise<T>;
}
