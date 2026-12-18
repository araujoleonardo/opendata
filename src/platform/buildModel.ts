/**
 * The open project's build model as the Maven / Gradle tool windows last loaded it, for the
 * features that follow the build (run, Project view) without loading it again.
 */
import { create } from "zustand";
import type { BuildModel, RunConfig } from "./ipc";

export interface SharedBuildModel {
  /** Project the model belongs to. */
  root: string | null;
  model: BuildModel | null;
  /** Gradle tool window's "Offline" toggle. */
  gradleOffline: boolean;
  /** Maven tool window's "Offline" and "Skip Tests" toggles: they apply to every Maven run. */
  mavenOffline: boolean;
  mavenSkipTests: boolean;
}

export const useBuildModel = create<SharedBuildModel>(() => ({
  root: null,
  model: null,
  gradleOffline: false,
  mavenOffline: false,
  mavenSkipTests: false,
}));

/**
 * `config` as a Maven run launches it: the Maven tool window's Offline and Skip Tests toggles
 * apply to every Maven run configuration, as IDEA's Maven runner settings do, unless its own
 * arguments already decide (a test run passes `-DskipTests=false`).
 */
export function withMavenRunnerToggles(config: RunConfig): RunConfig {
  if (config.kind !== "maven") return config;
  const { mavenOffline, mavenSkipTests } = useBuildModel.getState();
  const args = [...config.args];
  if (mavenOffline && !args.some((a) => a === "-o" || a === "--offline")) args.push("-o");
  if (mavenSkipTests && !args.some((a) => /^-D(skipTests|maven\.test\.skip)(=|$)/.test(a))) args.push("-DskipTests");
  return args.length === config.args.length
    ? config
    : { ...config, args, isTest: mavenSkipTests ? false : config.isTest };
}
