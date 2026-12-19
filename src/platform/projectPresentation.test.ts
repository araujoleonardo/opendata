import { describe, it, expect } from "vitest";
import { isModuleFolder, moduleFolderIcon } from "./projectPresentation";

describe("build presentation folders", () => {
  it.each(["maven", "gradle"] as const)("uses the %s folder glyphs for roots and nested modules", (tool) => {
    const modules = new Map([
      ["", tool],
      ["app", tool],
    ]);
    expect(moduleFolderIcon("", true, modules)).toBe(tool === "maven" ? "module" : "gradle-project");
    expect(moduleFolderIcon("app", false, modules)).toBe(tool === "maven" ? "module" : "gradle-module");
    expect(moduleFolderIcon("plain", false, modules)).toBeNull();
  });
  it("uses the same Maven folder glyph for attached project roots", () => {
    const modules = new Map([["/other", "maven"]] as const);
    expect(moduleFolderIcon("/other", true, modules)).toBe("module");
  });
  it("marks nested module folders, not the project root or plain folders", () => {
    const modules = new Map<string, "maven" | "gradle">([
      ["", "maven"],
      ["core", "maven"],
      ["services/api", "gradle"],
    ]);
    expect(isModuleFolder("core", false, modules)).toBe(true);
    expect(isModuleFolder("services/api", false, modules)).toBe(true);
    expect(isModuleFolder("", true, modules)).toBe(false);
    expect(isModuleFolder("services", false, modules)).toBe(false);
    expect(isModuleFolder("core/src", false, modules)).toBe(false);
  });
});
