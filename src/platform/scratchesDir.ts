import { call, commands } from "@/platform/ipc";

let dir: Promise<string> | null = null;

/** The scratch files' folder (`<user data>/scratches`). Ensures the folder exists. */
export function scratchesDir(): Promise<string> {
  if (!dir) {
    const pending = call(commands.fsScratchesDir())
      .then((path) => path.replace(/\/+$/, ""))
      .finally(() => {
        if (dir === pending) dir = null;
      });
    dir = pending;
  }
  return dir;
}
