import { describe, expect, it } from "vitest";
import { dataSyncSql, diffTableData } from "./dataCompare";

describe("dataCompare", () => {
  it("classifies added, changed, removed and identical rows by primary key", () => {
    const source = {
      columns: ["id", "name", "role"],
      rows: [
        ["1", "Alice", "admin"],
        ["2", "Bob", "editor"],
        ["3", "Carol", "viewer"],
      ],
    };
    const target = {
      columns: ["id", "name", "role"],
      rows: [
        ["1", "Alice", "admin"],
        ["2", "Bob", "viewer"],
        ["4", "Dave", "viewer"],
      ],
    };

    const diff = diffTableData(source, target, ["id"]);
    expect(diff.counts).toEqual({ added: 1, changed: 1, removed: 1, same: 1 });
    expect(diff.rows.map((r) => [r.key, r.state])).toEqual([
      ['["1"]', "same"],
      ['["2"]', "changed"],
      ['["3"]', "added"],
      ['["4"]', "removed"],
    ]);
    expect(diff.rows[1]!.changes).toEqual([{ column: "role", source: "editor", target: "viewer" }]);
  });

  it("supports composite keys and generates dialect-quoted sync SQL", () => {
    const source = {
      columns: ["tenant_id", "user_id", "note"],
      rows: [
        ["t1", "10", "updated"],
        ["t1", "11", null],
      ],
    };
    const target = {
      columns: ["tenant_id", "user_id", "note"],
      rows: [
        ["t1", "10", "old"],
        ["t1", "12", "gone"],
      ],
    };

    const diff = diffTableData(source, target, ["tenant_id", "user_id"]);
    const selected = new Set(diff.rows.filter((r) => r.state !== "same").map((r) => r.key));
    const sql = dataSyncSql("postgres", "public", "members", diff, selected);

    expect(sql).toBe(
      [
        `UPDATE "public"."members" SET "note" = 'updated' WHERE "tenant_id" = 't1' AND "user_id" = '10';`,
        `INSERT INTO "public"."members" ("tenant_id", "user_id", "note") VALUES ('t1', '11', NULL);`,
        `DELETE FROM "public"."members" WHERE "tenant_id" = 't1' AND "user_id" = '12';`,
      ].join("\n"),
    );
  });

  it("returns empty diff when primary key is missing on either side", () => {
    const diff = diffTableData({ columns: ["id", "name"], rows: [["1", "A"]] }, { columns: ["name"], rows: [["A"]] }, [
      "id",
    ]);
    expect(diff.rows).toEqual([]);
    expect(diff.counts).toEqual({ added: 0, removed: 0, changed: 0, same: 0 });
  });
});
