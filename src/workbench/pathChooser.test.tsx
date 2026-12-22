import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { FileEntry } from "@/platform/ipc";

const mocks = vi.hoisted(() => ({
  readDir: vi.fn(),
  entryKind: vi.fn(),
  nativeOpen: vi.fn(),
  nativeSave: vi.fn(),
}));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    commands: { ...real.commands, fsReadDir: mocks.readDir, fsEntryKind: mocks.entryKind },
  };
});
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.nativeOpen, save: mocks.nativeSave }));

import { choosePath } from "@/platform/choosePath";
import { InputDialogsHost, parentPath } from "./inputDialogs";

const tree: Record<string, [string, "dir" | "file"][]> = {
  "/srv/app": [
    ["runner", "dir"],
    ["pom.xml", "file"],
    ["build.xml", "file"],
    ["README.txt", "file"],
  ],
  "/srv/app/runner": [
    ["plugins", "dir"],
    ["server.jar", "file"],
  ],
  "/srv/app/runner/plugins": [],
  "/srv": [["app", "dir"]],
};

function entry(dir: string, name: string, kind: "dir" | "file"): FileEntry {
  return {
    name,
    path: `${dir}/${name}`,
    kind,
    size: 0,
    mtimeMs: null,
    ignored: false,
    excluded: false,
    hidden: false,
  };
}

beforeEach(() => {
  mocks.readDir.mockImplementation(async (path: string) =>
    tree[path]
      ? { status: "ok", data: tree[path].map(([n, k]) => entry(path, n, k)) }
      : { status: "error", error: { kind: "notFound", message: `${path} not found`, detail: null } },
  );
  mocks.entryKind.mockImplementation(async (path: string) => {
    if (tree[path]) return { status: "ok", data: "dir" };
    if (Object.entries(tree).some(([d, es]) => es.some(([n, k]) => k === "file" && `${d}/${n}` === path)))
      return { status: "ok", data: "file" };
    return { status: "error", error: { kind: "notFound", message: "not found", detail: null } };
  });
  render(<InputDialogsHost />);
});

afterEach(() => {
  for (const d of screen.queryAllByRole("dialog")) fireEvent.click(within(d).getByRole("button", { name: "Cancel" }));
  cleanup();
  vi.clearAllMocks();
});

const dialog = () => within(screen.getByRole("dialog"));

it.each(["plugins", "server.jar"])("accepts a library directory or archive locally: %s", async (name) => {
  let result!: Promise<string | null>;
  act(() => {
    result = choosePath({ directory: false, allowDirectory: true, defaultPath: "/srv/app/runner" });
  });
  const entry = await screen.findByText(name);
  fireEvent.mouseDown(entry);
  fireEvent.click(entry);
  fireEvent.click(dialog().getByRole("button", { name: "OK" }));
  await expect(result).resolves.toBe(`/srv/app/runner/${name}`);
  expect(mocks.nativeOpen).not.toHaveBeenCalled();
});

describe("parentPath", () => {
  it("handles Unix and Windows paths and roots", () => {
    expect(parentPath("/srv/app")).toBe("/srv");
    expect(parentPath("/srv")).toBe("/");
    expect(parentPath("/")).toBeNull();
    expect(parentPath("C:\\Users\\me")).toBe("C:\\Users");
    expect(parentPath("C:/Users\\me")).toBe("C:/Users");
    expect(parentPath("C:\\Users")).toBe("C:\\");
    expect(parentPath("C:\\")).toBeNull();
    expect(parentPath("/srv/app/")).toBe("/srv");
    expect(parentPath("/srv/app/file\\name")).toBe("/srv/app");
  });
});
