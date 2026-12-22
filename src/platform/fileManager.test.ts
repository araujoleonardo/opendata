import { afterEach, describe, expect, it, vi } from "vitest";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  canOpenWithSystemApp,
  canRevealInFileManager,
  fileManagerName,
  fileManagerPath,
  openWithSystemApp,
  revealInFileManager,
  revealInFileManagerLabel,
  showInFileManagerLabel,
} from "./fileManager";
import { _resetI18nForTests, setLocale, tx } from "./i18n";
import { commands } from "./ipc";
import { usePlatform } from "./platformInfo";

vi.mock("@tauri-apps/plugin-opener", () => ({ openPath: vi.fn(), revealItemInDir: vi.fn() }));
vi.mock("./ipc", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./ipc")>()),
  isTauri: () => true,
}));

const raw = String.raw;

afterEach(() => _resetI18nForTests());

describe("file manager labels", () => {
  it.each([
    ["macos", "Finder", "Reveal in Finder"],
    ["windows", "Explorer", "Show in Explorer"],
    ["linux", "Files", "Show in Files"],
    ["web", "Files", "Show in Files"],
  ])("names the %s file manager in submenus and project actions", (os, name, label) => {
    expect(fileManagerName(os)).toBe(name);
    expect(revealInFileManagerLabel(os)).toBe(label);
  });

  it("translates the project action on every desktop platform", async () => {
    await setLocale("pt");
    expect(tx(revealInFileManagerLabel("macos"))).toBe("Mostrar no Finder");
    expect(tx(revealInFileManagerLabel("windows"))).toBe("Mostrar no Explorer");
    expect(tx(revealInFileManagerLabel("linux"))).toBe("Mostrar nos Arquivos");
  });
});

describe("showInFileManagerLabel", () => {
  it("names the file manager of the platform instead of always Finder", () => {
    expect(showInFileManagerLabel("macos")).toBe("Show in Finder");
    expect(showInFileManagerLabel("windows")).toBe("Show in Explorer");
    expect(showInFileManagerLabel("linux")).toBe("Show in Files");
    expect(showInFileManagerLabel("web")).toBe("Show in Files");
  });

  it("is translated into the platform's file manager, not Finder", async () => {
    await setLocale("pt");
    expect(tx(showInFileManagerLabel("macos"))).toBe("Mostrar no Finder");
    expect(tx(showInFileManagerLabel("windows"))).toBe("Mostrar no Explorer");
    expect(tx(showInFileManagerLabel("linux"))).toBe("Mostrar nos Arquivos");
  });
});

describe("revealInFileManager", () => {
  const platform = usePlatform.getState();
  afterEach(() => {
    usePlatform.setState(platform);
    vi.mocked(revealItemInDir).mockClear();
  });

  it("reveals a local file in the desktop's file manager", async () => {
    usePlatform.setState({ os: "macos" });
    expect(canRevealInFileManager()).toBe(true);
    expect(await revealInFileManager("/Users/me/app/a.ts")).toBe(true);
    expect(revealItemInDir).toHaveBeenCalledExactlyOnceWith("/Users/me/app/a.ts");
  });
});

describe("openWithSystemApp", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("asks the backend to launch a local file", async () => {
    const open = vi.spyOn(commands, "fsOpenWithSystem").mockResolvedValue({ status: "ok", data: null });
    expect(canOpenWithSystemApp()).toBe(true);
    expect(await openWithSystemApp("/Users/me/a.xlsx")).toBe(true);
    expect(open).toHaveBeenCalledExactlyOnceWith("/Users/me/a.xlsx");
  });

  it("reports a refused launch so the caller can fall back", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.spyOn(commands, "fsOpenWithSystem").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "outside the project" } as never,
    });
    expect(await openWithSystemApp("/Users/me/a.xyz")).toBe(false);
  });
});

describe("fileManagerPath", () => {
  it("converts verbatim UNC paths to the form Windows Shell accepts", () => {
    expect(
      fileManagerPath(raw`\\?\UNC\192.168.10.9\nas\apps\ignis\vaults\我的知识库\111health工作\生产日志分析`, "windows"),
    ).toBe(raw`\\192.168.10.9\nas\apps\ignis\vaults\我的知识库\111health工作\生产日志分析`);
    expect(
      fileManagerPath("//?/UNC/192.168.10.9/nas/apps/ignis/vaults/我的知识库/111health工作/生产日志分析", "windows"),
    ).toBe(raw`\\192.168.10.9\nas\apps\ignis\vaults\我的知识库\111health工作\生产日志分析`);
    expect(fileManagerPath(raw`\\?\unc\server\share`, "windows")).toBe(raw`\\server\share`);
  });

  it("converts the UI's slash-separated Windows paths to native paths", () => {
    expect(fileManagerPath("//server/share/my notes", "windows")).toBe(raw`\\server\share\my notes`);
    expect(fileManagerPath("C:/work/my project", "windows")).toBe(raw`C:\work\my project`);
    expect(fileManagerPath(raw`\\?\C:\work\my project`, "windows")).toBe(raw`C:\work\my project`);
    expect(fileManagerPath("//?/C:/work/my project", "windows")).toBe(raw`C:\work\my project`);
  });

  it("leaves native Windows paths and non-Windows paths alone", () => {
    expect(fileManagerPath(raw`\\server\share\my notes`, "windows")).toBe(raw`\\server\share\my notes`);
    expect(fileManagerPath("/home/me/my notes", "linux")).toBe("/home/me/my notes");
    expect(fileManagerPath("/Users/me/my notes", "macos")).toBe("/Users/me/my notes");
  });
});
