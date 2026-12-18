import { emitTo } from "@tauri-apps/api/event";
import { call, commands } from "@/platform/ipc";
import { type OpenOptions } from "@/workbench/contributions";
import { windowBackgroundHex } from "@/workbench/theme";

const OPEN_SOURCE = "openidea://deployment/open-source";

export function showDeploymentComparison(server: string, paths: string[]) {
  return call(commands.windowOpenDeployment(server, paths, windowBackgroundHex()));
}

export function openDeploymentSource(parent: string, path: string, options?: OpenOptions) {
  return emitTo(parent, OPEN_SOURCE, { path, options });
}
