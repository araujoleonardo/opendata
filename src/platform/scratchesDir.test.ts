import { afterEach, expect, it, vi } from "vitest";
import { scratchesDir } from "./scratchesDir";

const fsScratchesDir = vi.hoisted(() => vi.fn());
vi.mock("@/platform/ipc", async (importOriginal) => {
  const m = await importOriginal<typeof import("@/platform/ipc")>();
  return { ...m, call: async (p: Promise<unknown>) => await p, commands: { ...m.commands, fsScratchesDir } };
});

afterEach(() => fsScratchesDir.mockReset());

it("shares one request while it is pending and drops a trailing slash", async () => {
  fsScratchesDir.mockResolvedValue("C:/Users/me/AppData/Roaming/ai.l0ng.openidea/scratches/");
  const pending = scratchesDir();
  expect(scratchesDir()).toBe(pending);
  expect(await pending).toBe("C:/Users/me/AppData/Roaming/ai.l0ng.openidea/scratches");
  expect(await scratchesDir()).toBe("C:/Users/me/AppData/Roaming/ai.l0ng.openidea/scratches");
  expect(fsScratchesDir).toHaveBeenCalledTimes(2);
});

it("asks again after a failure", async () => {
  fsScratchesDir.mockRejectedValueOnce(new Error("disconnected"));
  await expect(scratchesDir()).rejects.toThrow("disconnected");
  fsScratchesDir.mockResolvedValue("/home/me/.openidea/data/scratches");
  expect(await scratchesDir()).toBe("/home/me/.openidea/data/scratches");
});
