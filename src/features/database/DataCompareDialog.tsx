/**
 * Compare Data: pick a source and a target table, diff their rows by primary key,
 * select which differences to sync, and copy or open the SQL sync script in a console.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import { writeClipboardText } from "@/platform/clipboard";
import { call, commands, nextRequestId } from "@/platform/ipc";
import { tx, txPart } from "@/platform/i18n";
import { Button, Checkbox, Dialog, EmptyState, Select, Spinner, T, type SelectOption } from "@/ui";
import { notifications } from "@/workbench/contributions";
import { CodePreview } from "./CodePreview";
import {
  dataSyncSql,
  diffTableData,
  type DataDiffResult,
  type RowDiffState,
  type TableDataSnapshot,
} from "./dataCompare";
import {
  closeDialog,
  loadSchemas,
  loadSources,
  loadTables,
  openConsoleWith,
  sourceById,
  tablesKey,
  targetLabel,
  useDatabase,
} from "./store";
import styles from "./SchemaCompare.module.css";

interface TableSide {
  id: string;
  schema: string;
  table: string;
}

const COMPARE_LIMIT = 5000;

const STATE_LABEL: Record<RowDiffState, string> = {
  added: "Only in source",
  removed: "Only in target",
  changed: "Different",
  same: "Identical",
};

function TableSidePicker({
  label,
  side,
  onChange,
}: {
  label: string;
  side: TableSide;
  onChange: (side: TableSide) => void;
}) {
  const sources = useDatabase((s) => s.sources);
  const schemas = useDatabase((s) => (side.id ? s.schemas[side.id] : undefined));
  const tables = useDatabase((s) => (side.id && side.schema ? s.tables[tablesKey(side.id, side.schema)] : undefined));

  useEffect(() => {
    if (side.id && !useDatabase.getState().schemas[side.id]) void loadSchemas(side.id);
  }, [side.id]);
  useEffect(() => {
    if (side.id && side.schema && !useDatabase.getState().tables[tablesKey(side.id, side.schema)]) {
      void loadTables(side.id, side.schema);
    }
  }, [side.id, side.schema]);

  const sourceOptions: SelectOption[] = sources.map((s) => ({
    value: s.id ?? "",
    label: s.name ?? "",
    verbatim: true,
    icon: "toolwindow-database",
  }));
  if (side.id && !sourceOptions.some((o) => o.value === side.id)) {
    sourceOptions.push({ value: side.id, label: targetLabel(side.id), icon: "toolwindow-database" });
  }
  const schemaNames = schemas?.status === "ok" ? schemas.value : [];
  const schemaOptions: SelectOption[] = schemaNames.map((n) => ({
    value: n,
    label: n,
    verbatim: true,
    icon: "db-schema",
  }));
  const tableNames = tables?.status === "ok" ? tables.value.filter((t) => t.kind === "table").map((t) => t.name) : [];
  const tableOptions: SelectOption[] = tableNames.map((n) => ({
    value: n,
    label: n,
    verbatim: true,
    icon: "db-table",
  }));
  if (side.table && !tableNames.includes(side.table)) {
    tableOptions.unshift({ value: side.table, label: side.table, verbatim: true });
  }

  return (
    <div className={styles.side}>
      <span className={styles.sideLabel}>
        <T>{label}</T>
      </span>
      <Select
        aria-label={tx`${txPart(label)} data source`}
        value={side.id || null}
        placeholder="<data source>"
        options={sourceOptions}
        onChange={(id) => onChange({ id, schema: sourceById(id)?.driver === "sqlite" ? "main" : "", table: "" })}
      />
      <Select
        aria-label={tx`${txPart(label)} schema`}
        value={side.schema || null}
        placeholder="<schema>"
        options={schemaOptions}
        searchable={schemaOptions.length > 10}
        disabled={!side.id}
        onChange={(schema) => onChange({ ...side, schema, table: "" })}
      />
      <Select
        aria-label={tx`${txPart(label)} table`}
        value={side.table || null}
        placeholder="<table>"
        options={tableOptions}
        searchable={tableOptions.length > 10}
        disabled={!side.id || !side.schema}
        onChange={(table) => onChange({ ...side, table })}
      />
    </div>
  );
}

export function DataCompareDialog({ initial }: { initial: TableSide | null }) {
  useEffect(() => {
    if (!useDatabase.getState().loaded) void loadSources();
  }, []);

  const [source, setSource] = useState<TableSide>(() => initial ?? { id: "", schema: "", table: "" });
  const [target, setTarget] = useState<TableSide>({ id: "", schema: "", table: "" });
  const [showIdentical, setShowIdentical] = useState(false);
  const [state, setState] = useState<
    | { kind: "idle" }
    | { kind: "loading" }
    | { kind: "error"; message: string }
    | { kind: "ready"; diff: DataDiffResult; truncated: boolean }
  >({ kind: "idle" });
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const runRef = useRef(0);

  const canCompare = !!(source.id && source.schema && source.table && target.id && target.schema && target.table);

  const runCompare = async () => {
    if (!canCompare) return;
    const seq = ++runRef.current;
    setState({ kind: "loading" });
    try {
      const [srcDetails, srcPage, tgtPage] = await Promise.all([
        call(commands.dbTableDetails(source.id, source.schema, source.table)),
        call(commands.dbTablePage(nextRequestId(), source.id, source.schema, source.table, null, [], 0, COMPARE_LIMIT)),
        call(commands.dbTablePage(nextRequestId(), target.id, target.schema, target.table, null, [], 0, COMPARE_LIMIT)),
      ]);
      if (runRef.current !== seq) return;
      const pk = srcDetails.columns.filter((c) => c.primaryKey).map((c) => c.name);
      if (!pk.length) {
        setState({ kind: "error", message: tx("Source table has no primary key to match rows") });
        return;
      }
      const srcSnap: TableDataSnapshot = {
        columns: srcPage.result.columns.map((c) => c.name),
        rows: srcPage.result.rows,
        truncated: srcPage.result.hasMore,
      };
      const tgtSnap: TableDataSnapshot = {
        columns: tgtPage.result.columns.map((c) => c.name),
        rows: tgtPage.result.rows,
        truncated: tgtPage.result.hasMore,
      };
      const diff = diffTableData(srcSnap, tgtSnap, pk);
      const diffKeys = new Set(diff.rows.filter((r) => r.state !== "same").map((r) => r.key));
      setSelected(diffKeys);
      setState({ kind: "ready", diff, truncated: !!(srcSnap.truncated || tgtSnap.truncated) });
    } catch (e) {
      if (runRef.current !== seq) return;
      setState({ kind: "error", message: e instanceof Error ? e.message : String(e) });
    }
  };

  const driver = sourceById(target.id)?.driver ?? "postgres";
  const sql = useMemo(() => {
    if (state.kind !== "ready" || !selected.size) return "";
    return dataSyncSql(driver, target.schema, target.table, state.diff, selected);
  }, [driver, target.schema, target.table, state, selected]);

  const visibleRows = useMemo(() => {
    if (state.kind !== "ready") return [];
    return showIdentical ? state.diff.rows : state.diff.rows.filter((r) => r.state !== "same");
  }, [state, showIdentical]);

  const toggleRow = (key: string) =>
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  return (
    <Dialog
      open
      onClose={closeDialog}
      title="Compare Data"
      width={980}
      buttons={[
        { label: "Close", role: "cancel" },
        {
          label: "Copy Script",
          disabled: !sql,
          onClick: () => {
            void writeClipboardText(sql);
            notifications().notify({ level: "info", title: "Sync script copied", key: "db-data-compare" });
          },
        },
        {
          label: "Open in Query Console",
          role: "default",
          disabled: !sql || !target.id,
          onClick: () => {
            void openConsoleWith(target.id, sql);
            closeDialog();
          },
        },
      ]}
    >
      <div className={styles.dialog}>
        <div className={styles.pickers}>
          <TableSidePicker label="Source" side={source} onChange={setSource} />
          <TableSidePicker label="Target" side={target} onChange={setTarget} />
          <Button
            variant="primary"
            disabled={!canCompare || state.kind === "loading"}
            onClick={() => void runCompare()}
          >
            <T>Compare</T>
          </Button>
        </div>

        {state.kind === "ready" && (
          <div className={styles.summary}>
            <span>
              {tx`+${state.diff.counts.added} added · ${state.diff.counts.changed} changed · −${state.diff.counts.removed} removed · ${state.diff.counts.same} identical`}
            </span>
            {state.truncated && (
              <span className={styles.state}>{tx`Limited to first ${COMPARE_LIMIT} rows per table`}</span>
            )}
            <Checkbox checked={showIdentical} onChange={setShowIdentical} label="Show identical rows" />
          </div>
        )}

        <div className={styles.body}>
          <div className={styles.treePane}>
            {state.kind === "idle" && (
              <EmptyState title="Choose source and target tables to compare data by primary key" />
            )}
            {state.kind === "loading" && (
              <div className={styles.loading}>
                <Spinner />
                <T>Comparing table data…</T>
              </div>
            )}
            {state.kind === "error" && <EmptyState title={state.message} />}
            {state.kind === "ready" && !visibleRows.length && <EmptyState title="No data differences found" />}
            {state.kind === "ready" && visibleRows.length > 0 && (
              <div style={{ overflow: "auto", height: "100%", padding: "var(--space-2)" }}>
                {visibleRows.map((row) => (
                  <div
                    key={row.key}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: "var(--space-2)",
                      padding: "var(--space-1) 0",
                      borderBottom: "1px solid var(--border-subtle)",
                    }}
                  >
                    {row.state !== "same" && (
                      <Checkbox
                        checked={selected.has(row.key)}
                        onChange={() => toggleRow(row.key)}
                        aria-label={tx`Select row ${row.key}`}
                      />
                    )}
                    <span className={clsx(styles.state, styles[row.state])} title={tx(STATE_LABEL[row.state])}>
                      {row.state === "added"
                        ? "+"
                        : row.state === "removed"
                          ? "−"
                          : row.state === "changed"
                            ? "≠"
                            : "="}
                    </span>
                    <span style={{ fontFamily: "var(--font-mono)", fontSize: "var(--font-size-sm)" }}>
                      {row.keyValues.map((k) => `${k.column}=${k.value ?? "NULL"}`).join(", ")}
                    </span>
                    {row.changes.length > 0 && (
                      <span style={{ color: "var(--text-secondary)", fontSize: "var(--font-size-sm)" }}>
                        {row.changes
                          .map((c) => `${c.column}: ${c.target ?? "NULL"} → ${c.source ?? "NULL"}`)
                          .join(" · ")}
                      </span>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
          <div className={styles.previewPane}>
            <CodePreview sql text={sql || tx("-- No statements selected")} className={styles.preview} />
          </div>
        </div>
      </div>
    </Dialog>
  );
}
