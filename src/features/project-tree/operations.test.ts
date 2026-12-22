import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MEMBER_PREFIX, type ProjectNode } from "./model";
import {
  canPaste,
  checkEditingName,
  copySelection,
  importExternal,
  openCopyDialog,
  paste,
  refreshOsClipboard,
  revealablePath,
  selectionAfterDelete,
  transfer,
  topLevelPaths,
} from "./operations";
import { IpcError } from "@/platform/ipc";
import { closeFileRefactorDialog, pendingFileRefactorDialog } from "./FileRefactorDialogs";
import { usePlatform } from "@/platform/platformInfo";
import { provideEditorService, provideNotificationService, type EditorService } from "@/workbench/contributions";
import { getAction } from "@/platform/actions";
import { getContext } from "@/platform/context";
import { useEditorRegistry } from "@/editor/api";
import { registerProjectActions } from "./actions";
import { MemoryFs, setProjectFsForTests } from "./fs";
import { initProjectTree, loadDir, setClipboard, setSelection, useProjectTree } from "./store";
import { setOsClipboardForTests } from "./clipboard";

const askMock = vi.hoisted(() => vi.fn());
const confirmMock = vi.hoisted(() => vi.fn());
vi.mock("@/workbench/messages", async (original) => ({
  ...(await original<typeof import("@/workbench/messages")>()),
  ask: askMock,
  confirm: confirmMock,
}));
const clipboardText = vi.hoisted(() => vi.fn(async () => ""));
vi.mock("@/platform/clipboard", async (original) => ({
  ...(await original<typeof import("@/platform/clipboard")>()),
  readClipboardPlainText: clipboardText,
}));
const roots = vi.hoisted(() => vi.fn((): unknown[] => []));
vi.mock("@/platform/projectRoots", async (original) => ({
  ...(await original<typeof import("@/platform/projectRoots")>()),
  currentRoots: roots,
}));

let fs: MemoryFs;
const notify = vi.fn();

describe("file names follow the desktop", () => {
  const platform = usePlatform.getState();
  afterEach(() => {
    usePlatform.setState(platform);
    setProjectFsForTests(null);
    initProjectTree(null);
  });

  it.each(["linux", "windows", "macos"])("validates names on a %s desktop", async (os) => {
    usePlatform.setState({ os });
    fs = new MemoryFs({ "/p/readme.txt": "" }, "/p");
    setProjectFsForTests(fs, "/p");
    initProjectTree("/p", "p");
    await loadDir("/p");
    useProjectTree.setState({ editing: { kind: "new", parent: "/p", nodeKind: "file" } });
    expect(checkEditingName("con").error !== null).toBe(os === "windows");
    expect(checkEditingName("README.txt").error !== null).toBe(os !== "linux");
  });
});

const node = (path: string, dir = false): ProjectNode => ({
  key: path,
  path,
  chain: [path],
  label: path.slice(path.lastIndexOf("/") + 1),
  dir,
  root: path === "/p",
  entry: null,
  ignored: false,
  excluded: false,
  symlink: false,
});

describe("selectionAfterDelete", () => {
  const rows = [node("/p", true), node("/p/a", true), node("/p/a/x.ts"), node("/p/b", true), node("/p/c.md")];

  it("selects the next surviving row, skipping the deleted folder's children", () => {
    expect(selectionAfterDelete(rows, ["/p/a"])).toBe("/p/b");
  });

  it("falls back to the previous row at the end of the list", () => {
    expect(selectionAfterDelete(rows, ["/p/c.md"])).toBe("/p/b");
    expect(selectionAfterDelete(rows, ["/p/b", "/p/c.md"])).toBe("/p/a/x.ts");
  });

  it("returns null when nothing visible was deleted", () => {
    expect(selectionAfterDelete(rows, ["/elsewhere"])).toBeNull();
  });
});

describe("Unity asset selections", () => {
  beforeEach(async () => {
    fs = new MemoryFs(
      {
        "/p/Assets/Player.cs": "code",
        "/p/Assets/Player.cs.meta": "metadata",
        "/p/Assets/Player copy.cs.meta": "orphan",
      },
      "/p",
    );
    setProjectFsForTests(fs, "/p");
    initProjectTree("/p", "Game", null, {
      editorVersion: "6000.0.1f1",
      projects: [],
      solutions: [],
      package: "installed",
    });
    provideNotificationService({ notify });
    notify.mockClear();
    await loadDir("/p/Assets");
  });

  afterEach(() => {
    setProjectFsForTests(null);
    initProjectTree(null);
  });

  it("treats an asset and its selected metadata as one operation", () => {
    expect(topLevelPaths([node("/p/Assets/Player.cs"), node("/p/Assets/Player.cs.meta")])).toEqual([
      "/p/Assets/Player.cs",
    ]);
    expect(
      topLevelPaths([
        node("/p/Assets/Group", true),
        node("/p/Assets/Group.meta"),
        node("/p/Assets/Group/Inner.cs.meta"),
      ]),
    ).toEqual(["/p/Assets/Group"]);
    expect(topLevelPaths([node("/p/Assets/Player.cs.meta")])).toEqual(["/p/Assets/Player.cs.meta"]);
  });

  it("skips orphan metadata names when choosing a duplicate asset name", async () => {
    const copy = vi.spyOn(fs, "copy");
    await transfer(["/p/Assets/Player.cs", "/p/Assets/Player.cs.meta"], "/p/Assets", "copy");
    expect(copy).toHaveBeenCalledTimes(1);
    expect(copy).toHaveBeenCalledWith("/p/Assets/Player.cs", "/p/Assets/Player copy 2.cs");
  });
});

describe("OS file imports", () => {
  beforeEach(async () => {
    fs = new MemoryFs({ "/p/target": null, "/p/local.txt": "client", "/outside/local.txt": "client" }, "/p");
    setProjectFsForTests(fs, "/p");
    initProjectTree("/p", "p");
    await loadDir("/p");
    provideNotificationService({ notify });
    notify.mockClear();
    askMock.mockReset();
    askMock.mockResolvedValue({ button: "copy", checked: false });
  });

  afterEach(() => {
    setProjectFsForTests(null);
    setOsClipboardForTests(null);
  });

  it("does not paste into the project root when a member row is selected", async () => {
    const files = vi.fn(async () => ["/outside/local.txt"]);
    setOsClipboardForTests({ files, hasFiles: async () => true, setFiles: async () => false });
    const imported = vi.spyOn(fs, "importLocal");
    const key = `${MEMBER_PREFIX}/p/local.txt\0function:main`;
    setSelection(new Set([key]), key);
    await paste();
    expect(files).not.toHaveBeenCalled();
    expect(imported).not.toHaveBeenCalled();
    expect(pendingFileRefactorDialog()).toBeNull();
  });

  it.each(["paste", "drop"])("%s imports a file from outside the project and keeps conflict names", async (entry) => {
    setOsClipboardForTests({
      files: async () => ["/outside/local.txt"],
      hasFiles: async () => true,
      setFiles: async () => false,
    });
    const imported = vi.spyOn(fs, "importLocal");
    for (let i = 0; i < 2; i++) {
      // oxlint-disable-next-line no-await-in-loop -- the second attempt must see the conflict state left by the first
      await (entry === "paste" ? paste("/p/target") : importExternal(["/outside/local.txt"], "/p/target"));
    }
    expect(imported.mock.calls).toEqual([
      ["/outside/local.txt", "/p/target/local.txt"],
      ["/outside/local.txt", "/p/target/local copy.txt"],
    ]);
    expect(notify).not.toHaveBeenCalled();
  });

  it.each([
    ["overwrite", "/p/target/local.txt", 1],
    ["skip", "/p/target/local.txt", 0],
    ["copy", "/p/target/local copy.txt", 1],
  ])("asks before importing over an existing file: %s", async (button, to, imports) => {
    await fs.createFileBytes("/p/target/local.txt", new Uint8Array(3));
    await loadDir("/p/target");
    const imported = vi.spyOn(fs, "importLocal");
    const deleted = vi.spyOn(fs, "delete");
    askMock.mockResolvedValueOnce({ button, checked: false });
    await importExternal(["/outside/local.txt"], "/p/target");
    expect(askMock).toHaveBeenCalledWith(
      expect.objectContaining({ title: "File Already Exists", checkbox: undefined }),
    );
    expect(imported.mock.calls).toEqual(imports ? [["/outside/local.txt", to]] : []);
    expect(deleted).toHaveBeenCalledTimes(button === "overwrite" ? 1 : 0);
    expect(fs.nodes.get("/p/target/local.txt")).toEqual({ kind: "file", size: button === "overwrite" ? 6 : 3 });
  });

  it("applies one answer to the remaining conflicts and never overwrites a folder", async () => {
    await fs.createFileBytes("/p/target/local.txt", new Uint8Array(3));
    await fs.createDir("/p/target/dir");
    await fs.createDir("/outside/dir");
    await loadDir("/p/target");
    const imported = vi.spyOn(fs, "importLocal");
    askMock.mockResolvedValueOnce({ button: "overwrite", checked: true });
    await importExternal(["/outside/local.txt", "/outside/dir"], "/p/target");
    expect(askMock).toHaveBeenCalledTimes(1);
    expect(askMock).toHaveBeenCalledWith(expect.objectContaining({ checkbox: "Do this for the other conflicts" }));
    expect(imported.mock.calls.map((c) => c[1])).toEqual(["/p/target/local.txt", "/p/target/dir copy"]);
  });

  it("stops the import when the conflict question is cancelled", async () => {
    await fs.createFileBytes("/p/target/local.txt", new Uint8Array(3));
    await loadDir("/p/target");
    const imported = vi.spyOn(fs, "importLocal");
    askMock.mockResolvedValueOnce({ button: "cancel", checked: false });
    await importExternal(["/outside/local.txt"], "/p/target");
    expect(imported).not.toHaveBeenCalled();
    expect(fs.nodes.get("/p/target/local.txt")).toEqual({ kind: "file", size: 3 });
  });

  it("reports a copy failure and continues with the next file", async () => {
    const imported = vi.spyOn(fs, "importLocal").mockRejectedValueOnce(new Error("disk full"));
    await importExternal(["/missing.txt", "/outside/local.txt"], "/p/target");
    expect(imported).toHaveBeenCalledTimes(2);
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Some items could not be copied", body: "missing.txt: disk full" }),
    );
    expect(fs.nodes.has("/p/target/local.txt")).toBe(true);
  });

  it("saves a pasted image as img.png, then img_1.png, and selects it", async () => {
    const png = new Uint8Array([137, 80, 78, 71]);
    setOsClipboardForTests({ hasImage: async () => true, image: async () => png });
    await refreshOsClipboard();
    expect(canPaste()).toBe(true);
    await paste("/p/target");
    await paste("/p/target");
    expect(fs.nodes.get("/p/target/img.png")).toEqual({ kind: "file", size: 4 });
    expect(fs.nodes.has("/p/target/img_1.png")).toBe(true);
    expect(useProjectTree.getState().revealRequest?.path).toBe("/p/target/img_1.png");
    expect(notify).not.toHaveBeenCalled();
  });

  it("turns pasted Java code into <Class>.java declaring the folder's package, asking before replacing", async () => {
    roots.mockReturnValue([{ path: "target", kind: "source", detectedFrom: "pom.xml" }]);
    fs = new MemoryFs({ "/p/target/com/acme": null }, "/p");
    setProjectFsForTests(fs, "/p");
    initProjectTree("/p", "p");
    await loadDir("/p");
    setOsClipboardForTests({});
    const written: string[] = [];
    const create = fs.createFileBytes.bind(fs);
    vi.spyOn(fs, "createFileBytes").mockImplementation(async (path, data) => {
      written.push(`${path}: ${new TextDecoder().decode(data)}`);
      await create(path, data);
    });
    clipboardText.mockResolvedValue("package old;\r\n\r\npublic class Greeter {}\r\n");
    await paste("/p/target/com/acme");
    expect(written).toEqual(["/p/target/com/acme/Greeter.java: package com.acme;\n\npublic class Greeter {}\n"]);
    expect(useProjectTree.getState().revealRequest?.path).toBe("/p/target/com/acme/Greeter.java");

    // The file exists: kept when the user declines, replaced when they agree.
    confirmMock.mockResolvedValueOnce(false);
    await paste("/p/target/com/acme");
    expect(written).toHaveLength(1);
    confirmMock.mockResolvedValueOnce(true);
    await paste("/p/target/com/acme");
    expect(confirmMock).toHaveBeenCalledWith(
      expect.objectContaining({ message: "File 'Greeter.java' already exists. Do you want to overwrite it?" }),
    );
    expect(written).toHaveLength(2);

    // Outside a source root the code keeps its own package; text without a type is not pasted.
    clipboardText.mockResolvedValue("package demo;\nclass Note {}");
    await paste("/p");
    expect(written.at(-1)).toBe("/p/Note.java: package demo;\nclass Note {}");
    clipboardText.mockResolvedValue("System.out.println(1);");
    await paste("/p");
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ title: "No files on the clipboard" }));
    expect(written).toHaveLength(3);
    clipboardText.mockResolvedValue("");
    roots.mockReturnValue([]);
  });

  it("skips Java parsing for a clipboard larger than one million characters", async () => {
    setOsClipboardForTests({});
    clipboardText.mockResolvedValueOnce("class Huge {}" + " ".repeat(1_000_000));
    await paste("/p/target");
    expect(fs.nodes.has("/p/target/Huge.java")).toBe(false);
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ title: "No files on the clipboard" }));
  });

  it("says the clipboard is empty when it holds neither files nor an image", async () => {
    setOsClipboardForTests({});
    await paste("/p/target");
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ title: "No files on the clipboard" }));
    expect([...fs.nodes.keys()].filter((p) => p.startsWith("/p/target/"))).toEqual([]);
  });

  it("reports a clipboard read failure", async () => {
    setOsClipboardForTests({
      files: async () => {
        throw new Error("clipboard unavailable");
      },
      hasFiles: async () => true,
      setFiles: async () => false,
    });
    await paste("/p/target");
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Cannot access the clipboard", body: "clipboard unavailable" }),
    );
  });

  it.each([false, true])("falls back to internal clipboard (cut=%s) when another app holds it", async (cut) => {
    setOsClipboardForTests({
      files: async () => {
        throw new Error("busy");
      },
      hasFiles: async () => false,
      setFiles: async () => false,
    });
    setClipboard({ paths: ["/p/local.txt"], cut });
    await paste("/p/target");
    expect(pendingFileRefactorDialog()).toEqual(
      expect.objectContaining({ kind: cut ? "move" : "copy", paths: ["/p/local.txt"] }),
    );
    expect(notify).not.toHaveBeenCalled();
  });

  it("stops a multi-path import quietly on cancellation", async () => {
    const imported = vi
      .spyOn(fs, "importLocal")
      .mockRejectedValueOnce(new IpcError({ kind: "cancelled", message: "Cancelled" }));
    await importExternal(["/outside/local.txt", "/outside/another.txt"], "/p/target");
    expect(imported).toHaveBeenCalledTimes(1);
    expect(notify).not.toHaveBeenCalled();
  });

  it("names a file dropped from Windows by its file name, not its whole path", async () => {
    const imported = vi.spyOn(fs, "importLocal").mockResolvedValueOnce([]);
    await importExternal(["E:\\Users\\me\\Downloads\\gdb-18.1.tar.gz"], "/p/target");
    expect(imported).toHaveBeenCalledWith("E:/Users/me/Downloads/gdb-18.1.tar.gz", "/p/target/gdb-18.1.tar.gz");
  });

  it("reports skipped entries while keeping the imported folder", async () => {
    vi.spyOn(fs, "importLocal").mockResolvedValueOnce(["bundle/pipe: skipped special file"]);
    expect(await transfer(["/bundle"], "/p/target", "copy", undefined, "local")).toBe("/p/target/bundle");
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ body: "bundle/pipe: skipped special file" }));
  });

  it("keeps internal copies on the project filesystem", async () => {
    const imported = vi.spyOn(fs, "importLocal");
    const copied = vi.spyOn(fs, "copy");
    await transfer(["/p/local.txt"], "/p/target", "copy");
    expect(copied).toHaveBeenCalledWith("/p/local.txt", "/p/target/local.txt");
    expect(imported).not.toHaveBeenCalled();
  });
});

describe("project clipboard ownership", () => {
  beforeEach(async () => {
    fs = new MemoryFs({ "/p/target": null, "/p/source.txt": "source", "/other.txt": "other" }, "/p");
    setProjectFsForTests(fs, "/p");
    initProjectTree("/p", "p");
    await loadDir("/p");
    setSelection(new Set(["/p/source.txt"]), "/p/source.txt");
    closeFileRefactorDialog();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    setProjectFsForTests(null);
    setOsClipboardForTests(null);
    closeFileRefactorDialog();
  });

  it.each(["text", "files", "image", "empty"])("probes only clipboard types on focus (%s)", async (type) => {
    const invoke = vi.fn(async (command: string) =>
      command === "clipboard_file_list" ? [] : command === `clipboard_has_${type}`,
    );
    vi.stubGlobal("__TAURI_INTERNALS__", { invoke });
    clipboardText.mockClear();
    await refreshOsClipboard();
    expect(clipboardText).not.toHaveBeenCalled();
    expect(invoke.mock.calls.map(([command]) => command).sort()).toEqual([
      "clipboard_has_files",
      "clipboard_has_image",
      "clipboard_has_text",
    ]);
    expect(canPaste()).toBe(type !== "empty");
  });

  const cases = [false, true].flatMap((handedOff) =>
    ["same", "other", "empty", "error"].flatMap((osList) =>
      [false, true].flatMap((cut) => ["focus", "paste"].map((entry) => ({ handedOff, osList, cut, entry }))),
    ),
  );

  it.each(cases)("hand-off=$handedOff OS=$osList cut=$cut on $entry", async ({ handedOff, osList, cut, entry }) => {
    const files = vi.fn(async () => {
      if (osList === "error") throw new Error("busy");
      return osList === "same" ? ["/p/source.txt"] : osList === "other" ? ["/other.txt"] : [];
    });
    const setFiles = vi.fn(async () => handedOff);
    setOsClipboardForTests({ files, hasFiles: async () => osList === "same" || osList === "other", setFiles });
    copySelection(cut);
    const clipboard = useProjectTree.getState().clipboard;
    expect(clipboard).toEqual(expect.objectContaining({ paths: ["/p/source.txt"], cut }));
    expect(setFiles).toHaveBeenCalledWith(["/p/source.txt"]);
    const stale = handedOff && (osList === "other" || osList === "empty");
    if (entry === "focus") await refreshOsClipboard();
    else await paste("/p/target");
    expect(useProjectTree.getState().clipboard).toBe(stale ? null : clipboard);
    expect(canPaste()).toBe(!(handedOff && osList === "empty"));
    // canPaste only consults cached state, even when called repeatedly by menus.
    canPaste();
    expect(files).toHaveBeenCalledTimes(entry === "paste" || handedOff ? 1 : 0);
    if (entry === "paste") {
      if (osList === "other") {
        expect(fs.nodes.has("/p/target/other.txt")).toBe(true);
        expect(fs.nodes.has("/p/target/source.txt")).toBe(false);
        expect(pendingFileRefactorDialog()).toBeNull();
      } else if (stale) {
        expect(pendingFileRefactorDialog()).toBeNull();
        expect(fs.nodes.has("/p/target/source.txt")).toBe(false);
      } else {
        expect(pendingFileRefactorDialog()).toEqual(
          expect.objectContaining({ kind: cut ? "move" : "copy", paths: ["/p/source.txt"] }),
        );
      }
    }
  });

  it.each([false, true])("keeps the internal clipboard after a rejected hand-off (cut=%s)", async (cut) => {
    setOsClipboardForTests({
      files: async () => [],
      hasFiles: async () => false,
      setFiles: async () => {
        throw new Error("unavailable");
      },
    });
    copySelection(cut);
    await refreshOsClipboard();
    await paste("/p/target");
    expect(pendingFileRefactorDialog()?.kind).toBe(cut ? "move" : "copy");
  });

  it("joins a refresh that is still reading instead of reading again", async () => {
    let finish!: (available: boolean) => void;
    const hasFiles = vi.fn(
      () =>
        new Promise<boolean>((r) => {
          finish = r;
        }),
    );
    setOsClipboardForTests({ hasFiles });
    const first = refreshOsClipboard();
    const second = refreshOsClipboard();
    expect(second).toBe(first);
    await vi.waitFor(() => expect(hasFiles).toHaveBeenCalledTimes(1));
    finish(false);
    await first;
    // Settled: the next focus reads again.
    void refreshOsClipboard();
    await vi.waitFor(() => expect(hasFiles).toHaveBeenCalledTimes(2));
    finish(false);
  });

  it("waits for the hand-off before reading the OS clipboard", async () => {
    let finish!: (written: boolean) => void;
    const files = vi.fn(async () => ["/p/source.txt"]);
    setOsClipboardForTests({
      files,
      hasFiles: async () => false,
      setFiles: () =>
        new Promise((r) => {
          finish = r;
        }),
    });
    copySelection(true);
    const refreshing = refreshOsClipboard();
    await Promise.resolve();
    expect(files).not.toHaveBeenCalled();
    finish(true);
    await refreshing;
    expect(useProjectTree.getState().clipboard?.cut).toBe(true);
  });

  it("ignores a stale read that completes after a newer Copy", async () => {
    let finish!: (paths: string[]) => void;
    setOsClipboardForTests({
      files: () =>
        new Promise((r) => {
          finish = r;
        }),
      hasFiles: async () => true,
      setFiles: async () => true,
    });
    copySelection(true);
    const refreshing = refreshOsClipboard();
    await vi.waitFor(() => expect(finish).toBeTypeOf("function"));
    copySelection(false);
    const newer = useProjectTree.getState().clipboard;
    finish([]);
    await refreshing;
    expect(useProjectTree.getState().clipboard).toBe(newer);
    expect(canPaste()).toBe(true);
  });
});

describe("Copy dialog buffer copies and Save As", () => {
  let disposeActions: () => void;
  let copyAs: ReturnType<typeof vi.fn>;
  let openFile: ReturnType<typeof vi.fn>;

  beforeEach(async () => {
    fs = new MemoryFs({ "/p/source.txt": "saved\n", "/p/other.txt": "other\n", "/p/target": null }, "/p");
    setProjectFsForTests(fs, "/p");
    initProjectTree("/p", "p");
    await loadDir("/p");
    provideNotificationService({ notify });
    notify.mockClear();
    copyAs = vi.fn(async () => true);
    openFile = vi.fn(async () => {});
    provideEditorService({ copyAs, openFile, activePath: () => "/p/source.txt" } as unknown as EditorService);
    disposeActions = registerProjectActions();
  });

  afterEach(() => {
    disposeActions();
    closeFileRefactorDialog();
    provideEditorService(undefined as unknown as EditorService);
    useEditorRegistry.setState({ active: null });
    setProjectFsForTests(null);
    initProjectTree(null);
    vi.restoreAllMocks();
  });

  it("copies one open file through its document buffer and opens the copy on request", async () => {
    const filesystemCopy = vi.spyOn(fs, "copy");
    openCopyDialog([node("/p/source.txt")]);
    const request = pendingFileRefactorDialog();
    expect(request).toMatchObject({ kind: "copy", paths: ["/p/source.txt"], target: "/p" });
    if (request?.kind !== "copy") throw new Error("no copy dialog");

    expect(await request.copy("/p/target", "source copy.txt", true)).toBe(true);
    expect(copyAs).toHaveBeenCalledExactlyOnceWith("/p/source.txt", "/p/target/source copy.txt");
    expect(filesystemCopy).not.toHaveBeenCalled();
    expect(openFile).toHaveBeenCalledExactlyOnceWith("/p/target/source copy.txt", { focus: true });
  });

  it("keeps the filesystem copy path when the source is not open", async () => {
    copyAs.mockResolvedValue(null);
    const filesystemCopy = vi.spyOn(fs, "copy");
    openCopyDialog([node("/p/source.txt")]);
    const request = pendingFileRefactorDialog();
    if (request?.kind !== "copy") throw new Error("no copy dialog");

    expect(await request.copy("/p/target", "source copy.txt", false)).toBe(true);
    expect(copyAs).toHaveBeenCalledExactlyOnceWith("/p/source.txt", "/p/target/source copy.txt");
    expect(filesystemCopy).toHaveBeenCalledExactlyOnceWith("/p/source.txt", "/p/target/source copy.txt");
    expect(openFile).not.toHaveBeenCalled();
  });

  it("reports a buffer copy failure without falling back to stale disk contents", async () => {
    copyAs.mockRejectedValue(new Error("disk full"));
    const filesystemCopy = vi.spyOn(fs, "copy");
    openCopyDialog([node("/p/source.txt")]);
    const request = pendingFileRefactorDialog();
    if (request?.kind !== "copy") throw new Error("no copy dialog");

    expect(await request.copy("/p/target", "source copy.txt", false)).toBe(false);
    expect(filesystemCopy).not.toHaveBeenCalled();
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ level: "error", title: "Some items could not be copied", body: "disk full" }),
    );
  });

  it("opens the same Copy dialog for Save As and F5 using the active editor's file", async () => {
    setSelection(new Set(["/p/other.txt"]), "/p/other.txt");
    useEditorRegistry.setState({ active: { ctx: { path: "/p/source.txt" } } as never });

    await getAction("file.saveAs")!.run({ ctx: getContext() });
    expect(pendingFileRefactorDialog()).toMatchObject({
      kind: "copy",
      paths: ["/p/source.txt"],
      target: "/p",
      forceOpenInEditor: true,
    });
    closeFileRefactorDialog();

    await getAction("project.copyElement")!.run({ ctx: { ...getContext(), projectViewFocus: false } });
    expect(pendingFileRefactorDialog()).toMatchObject({
      kind: "copy",
      paths: ["/p/source.txt"],
      target: "/p",
      forceOpenInEditor: false,
    });
  });
});

describe("revealablePath", () => {
  const platform = usePlatform.getState();
  afterEach(() => {
    usePlatform.setState(platform);
  });

  it("leaves local paths alone", () => {
    usePlatform.setState({ os: "windows" });
    expect(revealablePath("/home/me/app")).toBe("/home/me/app");
    expect(revealablePath("C:\\work\\app")).toBe("C:\\work\\app");
    usePlatform.setState({ os: "macos" });
    expect(revealablePath("/home/me/app")).toBe("/home/me/app");
  });
});
