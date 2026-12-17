import { toolWindowService } from "@/workbench/contributions";

export const DB_OUTPUT_WINDOW = "databaseOutput";
export const SHARED_OUTPUT = "";

let pendingSharedOutput = false;

export function sharedOutputRevealPending(): boolean {
  return pendingSharedOutput;
}

export function clearSharedOutputReveal() {
  pendingSharedOutput = false;
}

const outputRevealListeners = new Set<(path: string) => void>();

export function onOutputReveal(listener: (path: string) => void) {
  outputRevealListeners.add(listener);
  return () => {
    outputRevealListeners.delete(listener);
  };
}

export function revealDatabaseResults(path?: string) {
  if (path === SHARED_OUTPUT && !outputRevealListeners.size) pendingSharedOutput = true;
  if (path !== undefined) for (const listener of outputRevealListeners) listener(path);
  toolWindowService().show(DB_OUTPUT_WINDOW, false);
}
