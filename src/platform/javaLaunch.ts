import { call, commands, type BuildEvent, type RunConfig } from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { useBuildPresentation } from "@/platform/projectPresentation";
import { isRemoteWindow } from "@/platform/remote";

/** Run configuration kinds whose JVM gets the plugins' Java agents (`[[contributes.javaAgents]]`). */
const JAVA_AGENT_KINDS = ["application", "spring-boot", "jar-application"];

/**
 * The console line of a Java launch in a remote project, when plugins with a granted
 * `java.agent` would have added their agent: the JVM runs on the server, and agents load
 * only into JVMs on this machine. `null` otherwise. Plugins are the desktop's own.
 */
export async function remoteJavaAgentNote(config: Pick<RunConfig, "kind">): Promise<string | null> {
  if (!JAVA_AGENT_KINDS.includes(config.kind) || !isRemoteWindow()) return null;
  const snapshot = await call(commands.pluginList()).catch(() => null);
  const names = (snapshot?.plugins ?? [])
    .filter((p) => p.enabled && p.capabilities.some((c) => c.id === "java.agent" && c.granted))
    .map((p) => p.name);
  if (!names.length) return null;
  const list = names.join(", ");
  return tx`Java agents of ${list} were not added: they load only in local projects.` + "\n";
}

/**
 * Module directory (relative to the project root, `""` for the root; absolute for a
 * module outside it) of a JVM source file. Like IDEA's `ProjectFileIndex.getModuleForFile`:
 * the innermost Maven / Gradle module folder holding the file, as the build model knows
 * them (`modules`). Before a model knows a deeper one: the part before
 * `src/{main,test}/…`, else the working directory of the closest Maven / Gradle configuration.
 */
export function jvmModuleDir(
  relPath: string,
  configs: readonly RunConfig[] = [],
  modules: Iterable<string> = useBuildPresentation.getState().modules.keys(),
): string {
  const owner = [...modules].filter((d) => d && relPath.startsWith(d + "/")).sort((a, b) => b.length - a.length)[0];
  if (owner) return owner;
  const m = /^(?:(.*)\/)?src\/(?:main|test|[\w-]+)\/(?:java|kotlin|scala|groovy)\//.exec(relPath);
  if (m) return m[1] ?? "";
  const cwds = configs
    .filter((c) => c.kind === "maven" || c.kind === "gradle")
    .map((c) => (c.cwd ?? "").replace(/^\.\/?/, "").replace(/\/+$/, ""))
    .filter((cwd) => !cwd || relPath.startsWith(cwd + "/"))
    .sort((a, b) => b.length - a.length);
  return cwds[0] ?? "";
}

/** Receives the events of a launch's build as it runs, then its outcome. */
export interface JavaBuildFollower {
  onEvent(e: BuildEvent): void;
  finish(status: "success" | "failed" | "cancelled"): void;
}
