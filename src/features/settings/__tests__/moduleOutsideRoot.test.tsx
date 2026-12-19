import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Settings } from "@/platform/ipc";

const readDir = vi.fn();
vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    commands: {
      ...real.commands,
      settingsSet: vi.fn(async () => ({ status: "ok", data: {} })),
      settingsGet: vi.fn(async () => ({})),
      settingsGetGlobal: vi.fn(async () => ({})),
      fsReadDir: (path: string) => readDir(path),
    },
  };
});

import { setContext } from "@/platform/context";
import { useProject } from "@/platform/project";
import { DEFAULT_SETTINGS } from "../model/schema";
import { openProjectStructure, useSettingsDialog } from "../model/staging";
import { ProjectStructureDialog } from "../languages/ProjectStructurePage";

beforeEach(() => {
  readDir.mockReset();
  readDir.mockImplementation(async (path: string) =>
    path === "C:/work/api"
      ? { status: "ok", data: [{ name: "src", path: "C:/work/api/src", kind: "dir" }] }
      : { status: "ok", data: [] },
  );
  const settings = structuredClone(DEFAULT_SETTINGS) as Settings;
  // A module declared outside the project root by its absolute path; a drive keeps it absolute once normalised.
  settings.projectStructure = {
    ...settings.projectStructure,
    modules: {
      "C:/work/api": { jdk: "", languageLevel: "21", compilerOutput: "", testCompilerOutput: "", dependencies: [] },
    },
  } as never;
  useProject.setState({
    settings,
    project: { name: "app", root: "/project" } as never,
  });
  setContext("projectOpen", true);
  render(<ProjectStructureDialog />);
  act(() => openProjectStructure("modules"));
});

afterEach(() => {
  act(() => useSettingsDialog.setState({ projectStructureOpen: false }));
  useProject.setState({ project: null, settings: null });
  setContext("projectOpen", false);
});

it("lists the folders of a declared module outside the project root", async () => {
  fireEvent.click(await screen.findByText("api"));
  expect(await screen.findByText("src")).toBeInTheDocument();
  expect(readDir).toHaveBeenCalledWith("C:/work/api");
  expect(screen.queryByText("Loading…")).not.toBeInTheDocument();
});

it("shows an unreadable declared module folder as empty instead of loading forever", async () => {
  readDir.mockImplementation(async () => ({ status: "error", error: { kind: "notFound", message: "gone" } }));
  fireEvent.click(await screen.findByText("api"));
  await waitFor(() => expect(readDir).toHaveBeenCalledWith("C:/work/api"));
  await waitFor(() => expect(screen.queryByText("Loading…")).not.toBeInTheDocument());
});
