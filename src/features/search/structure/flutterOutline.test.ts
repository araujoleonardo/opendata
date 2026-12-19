import { describe, expect, it } from "vitest";
import type { OutlineItem, SymbolKind } from "@/platform/ipc";
import { isWidgetBuild, keyOutline, onlyWidgets, sortOutline, widgetLetter } from "./outline";

const item = (name: string, kind: SymbolKind, line: number, children: OutlineItem[] = []): OutlineItem => {
  const range = { start: { line, col: 2 }, end: { line: line + 1, col: 4 } };
  return { name, kind, detail: null, range, selection_range: range, children };
};

const build = item("build(BuildContext context)", "method", 2, [
  item("Column", "widget", 3, [item("Text", "widget", 4), item("Icon", "widget", 6)]),
]);
const tree = keyOutline([item("App", "class", 0, [item("title", "field", 1), build]), item("helper()", "function", 9)]);

describe("Flutter outline nodes", () => {
  it("keeps widgets and the declarations leading to them", () => {
    const names = (nodes: ReturnType<typeof onlyWidgets>): unknown[] =>
      nodes.map((n) => (n.children.length ? [n.item.name, names(n.children)] : n.item.name));
    expect(names(onlyWidgets(tree))).toEqual([
      ["App", [["build(BuildContext context)", [["Column", ["Text", "Icon"]]]]]],
    ]);
  });

  it("keeps widgets in source order when symbols are sorted", () => {
    const sorted = sortOutline(tree, true);
    expect(sorted.map((n) => n.item.name)).toEqual(["App", "helper()"]);
    expect(sorted[0]!.children.map((n) => n.item.name)).toEqual(["build(BuildContext context)", "title"]);
    expect(sorted[0]!.children[0]!.children[0]!.children.map((n) => n.item.name)).toEqual(["Text", "Icon"]);
  });

  it("labels widgets like the Flutter plugin", () => {
    expect(widgetLetter("Scaffold")).toBe("S");
    expect(widgetLetter("_badge")).toBe("B");
    expect(widgetLetter("_")).toBe("");
    expect(isWidgetBuild(build)).toBe(true);
    expect(isWidgetBuild(item("build()", "method", 0))).toBe(false);
    expect(isWidgetBuild(item("builder()", "method", 0, [item("Text", "widget", 1)]))).toBe(false);
  });
});
