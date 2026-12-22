import { beforeEach, describe, expect, it, vi } from "vitest";

const openProject = vi.fn();
const openPaired = vi.fn();
const openWindow = vi.fn();
const notify = vi.fn();
const UNC = String.raw`\\wsl.localhost\Ubuntu\home\me\app`;

vi.mock("@/platform/ipc", async (orig) => {
  const real = await orig<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    commands: {
      ...real.commands,
      closeProject: vi.fn(async () => {}),
      openProject: (path: string) => openPaired(path),
      windowOpenProject: (...args: unknown[]) => openWindow(...args),
    },
  };
});
vi.mock("@/platform/project", async (orig) => {
  const real = await orig<typeof import("@/platform/project")>();
  return { ...real, openProject: (p: string) => openProject(p) };
});
const executeAction = vi.fn(async (_id: string, _arg?: unknown) => true);
vi.mock("@/platform/actions", async (orig) => {
  const real = await orig<typeof import("@/platform/actions")>();
  return {
    ...real,
    // The app feature is not loaded here: stand in for its action.
    getAction: (id: string) =>
      id === "file.openRecentProject" ? (real.getAction("file.openRecentProject") ?? {}) : real.getAction(id),
    executeAction: (id: string, arg?: unknown) =>
      id === "file.openRecentProject" ? executeAction(id, arg) : real.executeAction(id, arg),
  };
});

const { openRecent } = await import("./recent");
const { useProject } = await import("@/platform/project");
const { provideNotificationService } = await import("@/workbench/contributions");

beforeEach(() => {
  notify.mockReset();
  provideNotificationService({ notify: (n) => notify(n) });
  openProject.mockReset();
  openWindow.mockReset().mockResolvedValue({ status: "ok", data: { kind: "current" } });
  executeAction.mockClear();
  useProject.setState({ project: null, lightEdit: false });
});

describe("openRecent", () => {
  it.each(["ssh://box/srv/app", UNC])(
    "keeps the remote recent %s listed with a notice instead of opening it",
    async (path) => {
      expect(await openRecent({ path, name: "app" })).toBe(false);
      expect(notify).toHaveBeenCalledWith(
        expect.objectContaining({
          level: "warning",
          body: "Remote Development is not available in this app. The project stays in Recent Projects.",
          actions: [expect.objectContaining({ label: "Remove from Recent Projects" })],
        }),
      );
      expect(openWindow).not.toHaveBeenCalled();
      expect(openProject).not.toHaveBeenCalled();
    },
  );

  it("still opens a plain local recent locally", async () => {
    await openRecent({ path: "/p/local", name: "local" });
    expect(openProject).toHaveBeenCalledWith("/p/local");
  });

  it("focuses an already-open local recent from LightEdit", async () => {
    useProject.setState({ lightEdit: true });
    openWindow.mockResolvedValue({ status: "ok", data: { kind: "focused", label: "project-1" } });
    expect(await openRecent({ path: "/p/local", name: "local" })).toBe(true);
    expect(openWindow).toHaveBeenCalledWith("/p/local", false, [], false);
    expect(openProject).not.toHaveBeenCalled();
    expect(useProject.getState().lightEdit).toBe(true);
  });

  it("hands the window chosen with a modifier key to the Open Recent action, project open or not", async () => {
    const local = { path: "/p/local", name: "local" };
    useProject.setState({
      project: { root: "/p/other", name: "other", trusted: true, isGit: false, settings: {} },
    });
    expect(await openRecent(local, "new")).toBe(true);
    expect(executeAction).toHaveBeenLastCalledWith("file.openRecentProject", { path: "/p/local", window: "new" });
    useProject.setState({ project: null, lightEdit: false });
    expect(await openRecent(local, "same")).toBe(true);
    expect(executeAction).toHaveBeenLastCalledWith("file.openRecentProject", { path: "/p/local", window: "same" });
    expect(openProject).not.toHaveBeenCalled();
    // A plain click from a window without a project still opens the project here.
    await openRecent(local);
    expect(openProject).toHaveBeenCalledWith("/p/local");
    expect(executeAction).toHaveBeenCalledTimes(2);
  });
});
