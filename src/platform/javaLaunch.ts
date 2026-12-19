import type { BuildEvent } from "@/platform/ipc";
import { useBuildPresentation } from "@/platform/projectPresentation";

/**
 * Module directory (relative to the project root, `""` for the root; absolute for a
 * module outside it) of a JVM source file. Like IDEA's `ProjectFileIndex.getModuleForFile`:
 * the innermost module folder holding the file, as the build model knows them (`modules`).
 * Before a model knows a deeper one: the part before `src/{main,test}/…`, else the root.
 */
export function jvmModuleDir(
  relPath: string,
  modules: Iterable<string> = useBuildPresentation.getState().modules.keys(),
): string {
  const owner = [...modules].filter((d) => d && relPath.startsWith(d + "/")).sort((a, b) => b.length - a.length)[0];
  if (owner) return owner;
  const m = /^(?:(.*)\/)?src\/(?:main|test|[\w-]+)\/(?:java|kotlin|scala|groovy)\//.exec(relPath);
  return m ? (m[1] ?? "") : "";
}

/** Receives the events of a launch's build as it runs, then its outcome. */
export interface JavaBuildFollower {
  onEvent(e: BuildEvent): void;
  finish(status: "success" | "failed" | "cancelled"): void;
}
