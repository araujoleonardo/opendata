/**
 * The Android modules of the last Gradle sync and their build variants (`ide_build::android`),
 * shared by the Build Variant chooser, the project tree's project type and later Android run
 * and test configurations. Reloaded when the project or its roots change (a sync, a variant switch).
 */
import { create } from "zustand";
import { setContext } from "./context";
import { call, commands, isTauri, onIdeEvent, type AndroidModule } from "./ipc";
import { useProject } from "./project";

interface AndroidState {
  modules: AndroidModule[];
}

const NONE: AndroidModule[] = [];
export const useAndroidModules = create<AndroidState>(() => ({ modules: NONE }));

let generation = 0;

/** Keeps the old array when nothing changed, so subscribers only hear of real changes. */
function update(modules: AndroidModule[]) {
  // `androidProject`: the project has a module with build variants (the Build Variant actions' `when`).
  setContext(
    "androidProject",
    modules.some((m) => m.variants.length > 0),
  );
  const old = useAndroidModules.getState().modules;
  if (modules === old || JSON.stringify(modules) === JSON.stringify(old)) return;
  useAndroidModules.setState({ modules: modules.length ? modules : NONE });
}

export async function loadAndroidModules(): Promise<void> {
  const gen = ++generation;
  if (!useProject.getState().project || !isTauri()) {
    update(NONE);
    return;
  }
  try {
    const modules = await call(commands.androidModules());
    if (gen === generation) update(modules);
  } catch {
    if (gen === generation) update(NONE);
  }
}

let users = 0;
let dispose: (() => void) | null = null;

/** Keeps the modules in sync with the open project (reference-counted; returns a disposer). */
export function initAndroidModules(): () => void {
  if (users++ === 0) {
    void loadAndroidModules();
    const project = useProject.subscribe((s, prev) => {
      if (s.project?.root === prev.project?.root) return;
      // Another project's modules (and `androidProject`) must not show while this one's load.
      update(NONE);
      void loadAndroidModules();
    });
    const roots = onIdeEvent("projectRootsChanged", () => void loadAndroidModules());
    dispose = () => {
      project();
      roots();
      generation++;
    };
  }
  let done = false;
  return () => {
    if (done) return;
    done = true;
    if (--users === 0) {
      dispose?.();
      dispose = null;
    }
  };
}
