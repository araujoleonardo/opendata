import { afterEach, describe, expect, it, vi } from "vitest";
import { useContributions } from "@/workbench/contributions";
import { useProject } from "@/platform/project";
import type { DataSource } from "@/platform/ipc";

const mocks = vi.hoisted(() => ({ sources: vi.fn(async (): Promise<unknown> => []) }));

vi.mock("@/platform/ipc", async (original) => {
  const actual = await original<typeof import("@/platform/ipc")>();
  return {
    ...actual,
    commands: { ...actual.commands, dbSources: () => "dbSources", dbConsolesDir: () => "dbConsolesDir" },
    call: (request: unknown) =>
      request === "dbSources"
        ? mocks.sources()
        : request === "dbConsolesDir"
          ? Promise.resolve("/data/consoles/db")
          : Promise.reject(new Error("unmocked")),
  };
});

import { activate } from "./index";
import { DB_TOOL_WINDOW, useDatabase } from "./store";

const stripe = () => useContributions.getState().toolWindows.get(DB_TOOL_WINDOW)?.stripe;

describe("Database tool window", () => {
  let dispose = () => {};
  afterEach(() => {
    dispose();
    dispose = () => {};
    useProject.setState({ project: null });
    useDatabase.setState({ sources: [], loaded: false });
  });

  it("stays on the stripe before sources are loaded and when there are none", () => {
    dispose = activate();
    expect(stripe()).toBeUndefined();
    useDatabase.setState({ sources: [{ id: "pg" } as DataSource], loaded: true });
    expect(stripe()).toBeUndefined();
    useDatabase.setState({ sources: [] });
    expect(stripe()).toBeUndefined();
    dispose();
    dispose = () => {};
    expect(useContributions.getState().toolWindows.has(DB_TOOL_WINDOW)).toBe(false);
  });

  it("does not probe sources for stripe visibility when switching projects", () => {
    dispose = activate();
    mocks.sources.mockClear();
    useProject.setState({ project: { root: "/app" } as never });
    useProject.setState({ project: { root: "/other" } as never });
    expect(mocks.sources).not.toHaveBeenCalled();
    expect(useDatabase.getState().loaded).toBe(false);
  });
});
