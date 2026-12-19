/**
 * The home folder `~` stands for in terminal links: the home of the machine the
 * terminal's shell runs on, which is this desktop.
 */
import { isTauri } from "@/platform/ipc";

let cached: Promise<string | null> | null = null;

/** `~`, `~/…` or `~\…`. */
export function isHomePath(path: string): boolean {
  return path === "~" || path.startsWith("~/") || path.startsWith("~\\");
}

async function localHome(): Promise<string> {
  const { homeDir } = await import("@tauri-apps/api/path");
  return homeDir();
}

/** The home folder for `~` in this window's terminals; `null` while it can't be read. */
export function terminalHome(): Promise<string | null> {
  if (!isTauri()) return Promise.resolve(null);
  if (cached) return cached;
  const home: Promise<string | null> = localHome()
    .then((h) => h?.replace(/[\\/]+$/, "") || null)
    .catch(() => null)
    .then((h) => {
      // Not readable now: ask again next time.
      if (!h && cached === home) cached = null;
      return h;
    });
  cached = home;
  return home;
}

export function _resetTerminalHomeForTests() {
  cached = null;
}
