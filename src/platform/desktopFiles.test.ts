import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { readDesktopText, writeDesktopText } from "./desktopFiles";

const invoke = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

it("reads a desktop file through the desktop backend", async () => {
  const path = "C:\\Users\\me\\settings.xml";
  invoke.mockResolvedValueOnce("<settings />");
  await expect(readDesktopText(path)).resolves.toBe("<settings />");
  expect(invoke.mock.calls[0]?.slice(0, 2)).toEqual(["fs_read_text", { path }]);
});

it("replaces an existing desktop file", async () => {
  const path = "C:\\Users\\me\\scheme.icls";
  invoke.mockResolvedValue(null);
  await writeDesktopText(path, "é");
  expect(invoke.mock.calls.map((args) => args.slice(0, 2))).toEqual([
    ["fs_delete", { path, permanently: true }],
    ["fs_create_file_bytes", { path, data: "w6k=" }],
  ]);
});
