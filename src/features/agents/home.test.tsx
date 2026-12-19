import { renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/platform/ipc", async (original) => ({
  ...(await original<typeof import("@/platform/ipc")>()),
  isTauri: () => true,
}));

vi.mock("@tauri-apps/api/path", () => ({ homeDir: () => Promise.resolve("/Users/dev/") }));

// `home.ts` caches the directory for the whole module: each test starts from a fresh one.
async function load() {
  vi.resetModules();
  return import("./home");
}

describe("useAgentsHomeDir", () => {
  it("starts with the directory once it has been resolved", async () => {
    const { useAgentsHomeDir } = await load();
    const first = renderHook(() => useAgentsHomeDir());
    expect(first.result.current).toBeNull();
    await waitFor(() => expect(first.result.current).toBe("/Users/dev"));

    const later = renderHook(() => useAgentsHomeDir());
    expect(later.result.current).toBe("/Users/dev");
  });
});
