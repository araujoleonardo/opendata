/** Read-only build context shared by file and folder presentation consumers. */
import { create } from "zustand";

export interface BuildPresentation {
  modules: ReadonlyMap<string, "maven" | "gradle">;
  /** Module dir key (same key space as `modules`, plus sbt) → display name. */
  moduleNames?: ReadonlyMap<string, string>;
  spring: boolean;
}
const EMPTY: BuildPresentation = { modules: new Map(), moduleNames: new Map(), spring: false };
export const useBuildPresentation = create<BuildPresentation>(() => EMPTY);

/** A Maven / Gradle module folder below the project root: IDEA shows its name in bold. */
export function isModuleFolder(rel: string, root: boolean, modules: BuildPresentation["modules"]): boolean {
  return !root && rel !== "" && modules.has(rel);
}

export function moduleFolderIcon(rel: string, root: boolean, modules: BuildPresentation["modules"]): string | null {
  const tool = modules.get(rel);
  if (tool === "maven") return "module";
  return tool ? `${tool}-${root ? "project" : "module"}` : null;
}

/** The build presentation of the open project. Build tools are retired (T6), so it stays empty. */
export function useProjectPresentation(): BuildPresentation {
  return useBuildPresentation();
}
