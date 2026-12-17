import { create } from "zustand";

const STORAGE_KEY = "openidea.workbenchMode";

function readMode(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === "database";
  } catch {
    return false;
  }
}

export const useProductMode = create(() => ({ database: readMode() }));

export function setDatabaseWorkbench(database: boolean) {
  useProductMode.setState({ database });
  try {
    if (database) localStorage.setItem(STORAGE_KEY, "database");
    else localStorage.removeItem(STORAGE_KEY);
  } catch {
    /* storage unavailable */
  }
}

export function installProductModeSync() {
  const onStorage = (event: StorageEvent) => {
    if (event.key === STORAGE_KEY || event.key === null) useProductMode.setState({ database: readMode() });
  };
  window.addEventListener("storage", onStorage);
  return () => window.removeEventListener("storage", onStorage);
}
