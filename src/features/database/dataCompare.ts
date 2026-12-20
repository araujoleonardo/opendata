/**
 * Data comparison by primary key between two tables (source vs target), producing
 * deterministic row-level diffs and a SQL synchronization script (INSERT / UPDATE / DELETE).
 */
import type { DbDriver } from "@/platform/ipc";
import type { Cell } from "./model";
import { sqlLiteral } from "./sqlLiteral";

function quoteIdent(ident: string, driver: DbDriver): string {
  if (driver === "mysql" || driver === "clickhouse") return `\`${ident.replace(/`/g, "``")}\``;
  if (driver === "sqlServer") return `[${ident.replace(/\]/g, "]]")}]`;
  return `"${ident.replace(/"/g, '""')}"`;
}

export type RowDiffState = "added" | "removed" | "changed" | "same";

export interface TableDataSnapshot {
  columns: readonly string[];
  rows: ReadonlyArray<readonly Cell[]>;
  truncated?: boolean;
}

export interface CellChange {
  column: string;
  source: Cell;
  target: Cell;
}

export interface RowDiff {
  key: string;
  keyValues: ReadonlyArray<{ column: string; value: Cell }>;
  state: RowDiffState;
  sourceRow: readonly Cell[] | null;
  targetRow: readonly Cell[] | null;
  changes: CellChange[];
}

export interface DataDiffResult {
  primaryKey: string[];
  columns: string[];
  rows: RowDiff[];
  counts: Record<RowDiffState, number>;
}

function keyString(values: readonly Cell[]): string {
  return JSON.stringify(values);
}

/**
 * Compares `source` and `target` rows aligned by `primaryKey` (single or composite).
 * Common columns are matched case-insensitively; extra columns are ignored for equality.
 */
export function diffTableData(
  source: TableDataSnapshot,
  target: TableDataSnapshot,
  primaryKey: readonly string[],
): DataDiffResult {
  const pk = [...primaryKey];
  const findCol = (cols: readonly string[], name: string) =>
    cols.findIndex((c) => c.toLowerCase() === name.toLowerCase());

  const srcPkIdx = pk.map((k) => findCol(source.columns, k));
  const tgtPkIdx = pk.map((k) => findCol(target.columns, k));
  if (!pk.length || srcPkIdx.some((i) => i < 0) || tgtPkIdx.some((i) => i < 0)) {
    return {
      primaryKey: pk,
      columns: [],
      rows: [],
      counts: { added: 0, removed: 0, changed: 0, same: 0 },
    };
  }

  // Columns present on both sides (preserving source order).
  const shared: Array<{ name: string; src: number; tgt: number }> = [];
  for (let i = 0; i < source.columns.length; i++) {
    const name = source.columns[i]!;
    const tgt = findCol(target.columns, name);
    if (tgt >= 0) shared.push({ name, src: i, tgt });
  }
  const columns = shared.map((c) => c.name);
  const pkLower = new Set(pk.map((k) => k.toLowerCase()));

  const srcMap = new Map<string, { keyValues: Array<{ column: string; value: Cell }>; row: readonly Cell[] }>();
  for (const row of source.rows) {
    const vals = srcPkIdx.map((idx) => row[idx] ?? null);
    const key = keyString(vals);
    if (!srcMap.has(key)) {
      srcMap.set(key, {
        keyValues: pk.map((column, i) => ({ column, value: vals[i] ?? null })),
        row: shared.map((c) => row[c.src] ?? null),
      });
    }
  }

  const tgtMap = new Map<string, { keyValues: Array<{ column: string; value: Cell }>; row: readonly Cell[] }>();
  for (const row of target.rows) {
    const vals = tgtPkIdx.map((idx) => row[idx] ?? null);
    const key = keyString(vals);
    if (!tgtMap.has(key)) {
      tgtMap.set(key, {
        keyValues: pk.map((column, i) => ({ column, value: vals[i] ?? null })),
        row: shared.map((c) => row[c.tgt] ?? null),
      });
    }
  }

  const allKeys = [...new Set([...srcMap.keys(), ...tgtMap.keys()])].sort();
  const rows: RowDiff[] = [];
  const counts: Record<RowDiffState, number> = { added: 0, removed: 0, changed: 0, same: 0 };

  for (const key of allKeys) {
    const s = srcMap.get(key);
    const t = tgtMap.get(key);
    if (s && !t) {
      counts.added++;
      rows.push({ key, keyValues: s.keyValues, state: "added", sourceRow: s.row, targetRow: null, changes: [] });
    } else if (!s && t) {
      counts.removed++;
      rows.push({ key, keyValues: t.keyValues, state: "removed", sourceRow: null, targetRow: t.row, changes: [] });
    } else if (s && t) {
      const changes: CellChange[] = [];
      for (let i = 0; i < columns.length; i++) {
        const col = columns[i]!;
        if (pkLower.has(col.toLowerCase())) continue;
        if (s.row[i] !== t.row[i]) {
          changes.push({ column: col, source: s.row[i] ?? null, target: t.row[i] ?? null });
        }
      }
      const state: RowDiffState = changes.length ? "changed" : "same";
      counts[state]++;
      rows.push({ key, keyValues: s.keyValues, state, sourceRow: s.row, targetRow: t.row, changes });
    }
  }

  return { primaryKey: pk, columns, rows, counts };
}

function qualifiedTable(driver: DbDriver, schema: string, table: string): string {
  const t = quoteIdent(table, driver);
  return schema ? `${quoteIdent(schema, driver)}.${t}` : t;
}

function whereClause(driver: DbDriver, keyValues: ReadonlyArray<{ column: string; value: Cell }>): string {
  return keyValues
    .map(({ column, value }) =>
      value === null
        ? `${quoteIdent(column, driver)} IS NULL`
        : `${quoteIdent(column, driver)} = ${sqlLiteral(value, driver)}`,
    )
    .join(" AND ");
}

/**
 * Generates SQL statements (INSERT, UPDATE, DELETE) that make `targetSchema.targetTable`
 * match the source for every selected difference key.
 */
export function dataSyncSql(
  driver: DbDriver,
  targetSchema: string,
  targetTable: string,
  diff: DataDiffResult,
  selectedKeys: ReadonlySet<string>,
): string {
  const target = qualifiedTable(driver, targetSchema, targetTable);
  const colList = diff.columns.map((c) => quoteIdent(c, driver)).join(", ");
  const stmts: string[] = [];

  for (const row of diff.rows) {
    if (row.state === "same" || !selectedKeys.has(row.key)) continue;
    if (row.state === "added" && row.sourceRow) {
      const vals = row.sourceRow.map((v) => sqlLiteral(v, driver)).join(", ");
      stmts.push(`INSERT INTO ${target} (${colList}) VALUES (${vals});`);
    } else if (row.state === "changed" && row.changes.length) {
      const set = row.changes
        .map((ch) => `${quoteIdent(ch.column, driver)} = ${sqlLiteral(ch.source, driver)}`)
        .join(", ");
      stmts.push(`UPDATE ${target} SET ${set} WHERE ${whereClause(driver, row.keyValues)};`);
    } else if (row.state === "removed") {
      stmts.push(`DELETE FROM ${target} WHERE ${whereClause(driver, row.keyValues)};`);
    }
  }

  return stmts.join("\n");
}
