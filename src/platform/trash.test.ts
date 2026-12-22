import { afterEach, beforeEach, expect, it, vi } from "vitest";

const fsHasTrash = vi.hoisted(() => vi.fn());
vi.mock("@/platform/ipc", async (importOriginal) => {
  const m = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...m,
    isTauri: () => true,
    commands: { ...m.commands, fsHasTrash },
  };
});

// `hostTrash` keeps its answer in module state, so each case loads a fresh module.
async function loadHostTrash() {
  const { hostTrash } = await import("./trash");
  return hostTrash;
}

beforeEach(() => {
  vi.resetModules();
});

afterEach(() => {
  fsHasTrash.mockReset();
});

it("asks the desktop once and remembers the answer", async () => {
  const hostTrash = await loadHostTrash();
  fsHasTrash.mockResolvedValue(true);
  expect(await hostTrash()).toBe("trash");
  expect(await hostTrash()).toBe("trash");
  expect(fsHasTrash).toHaveBeenCalledOnce();
});

it("reports no Trash when the desktop has none", async () => {
  const hostTrash = await loadHostTrash();
  fsHasTrash.mockResolvedValue(false);
  expect(await hostTrash()).toBe("none");
});

it("is unknown when the command is missing, and asks again later", async () => {
  const hostTrash = await loadHostTrash();
  fsHasTrash.mockRejectedValueOnce(new Error("unknown command"));
  expect(await hostTrash()).toBe("unknown");
  fsHasTrash.mockResolvedValue(true);
  expect(await hostTrash()).toBe("trash");
});
