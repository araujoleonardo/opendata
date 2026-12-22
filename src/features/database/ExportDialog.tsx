/**
 * IDEA's Export Data dialog: extractor (format) and its options on the left,
 * a live preview on the right; copies to the clipboard or writes a file
 * (optionally streaming all table rows in batches with progress and cancellation).
 */
import { writeClipboardText } from "@/platform/clipboard";
import { useEffect, useMemo, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import {
  call,
  commands,
  isCancelled,
  nextRequestId,
  type DbExportFormat,
  type DbExportProgress,
  type RequestId,
} from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { Checkbox, Dialog, IconButton, Input, Select, T } from "@/ui";
import { notifications } from "@/workbench/contributions";
import {
  DEFAULT_EXPORT_OPTIONS,
  EXPORT_FORMATS,
  SQL_FORMATS,
  exportData,
  type ExportData,
  type ExportFormat,
  type ExportOptions,
} from "./export";
import { CodePreview } from "./CodePreview";
import { closeDialog, type ExportStreamTarget } from "./store";
import styles from "./Database.module.css";
import { cellPreview } from "./cellPreview";

const PREVIEW_ROWS = 100;
/** Formats with a tabular layout (the options apply). */
const TABULAR: ReadonlySet<ExportFormat> = new Set(["csv", "tsv", "markdown"]);

const STREAM_FORMAT: Partial<Record<ExportFormat, DbExportFormat>> = {
  csv: "csv",
  tsv: "tsv",
  json: "json",
  sql: "sqlInsert",
};

function joinPath(dir: string, name: string): string {
  return `${dir.replace(/[\\/]+$/, "")}/${name}`;
}

export function ExportDialog({
  data,
  source,
  initialFormat = "csv",
  streamTarget,
}: {
  data: ExportData;
  source: string;
  initialFormat?: ExportFormat;
  streamTarget?: ExportStreamTarget;
}) {
  const [format, setFormat] = useState<ExportFormat>(initialFormat);
  const [options, setOptions] = useState<ExportOptions>(DEFAULT_EXPORT_OPTIONS);
  const [streamAll, setStreamAll] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [streamedRows, setStreamedRows] = useState<number | null>(null);
  const activeRequest = useRef<RequestId | null>(null);
  const ext = EXPORT_FORMATS.find((f) => f.id === format)!.extension;
  const [dir, setDir] = useState<string | null>(null);
  const [file, setFile] = useState(() => (dir ? joinPath(dir, `${data.table}.${ext}`) : `${data.table}.${ext}`));
  useEffect(() => {
    void import("@tauri-apps/api/path")
      .then((p) => p.homeDir())
      .then((home) => {
        setDir(home);
        setFile((f) => (f.includes("/") || f.includes("\\") ? f : joinPath(home, f)));
      })
      .catch(() => {});
  }, []);
  const changeFormat = (f: ExportFormat) => {
    setFormat(f);
    // The file follows the format's extension.
    const next = EXPORT_FORMATS.find((x) => x.id === f)!.extension;
    setFile((path) => path.replace(/\.[^./\\]*$/, `.${next}`));
  };

  const tabular = TABULAR.has(format);
  const effective = tabular ? options : DEFAULT_EXPORT_OPTIONS;
  const streamFormat = STREAM_FORMAT[format];
  const canStream = !!streamTarget && !!streamFormat && !effective.transpose && !effective.rowHeader;
  const useStream = canStream && streamAll;

  const preview = useMemo(
    () =>
      exportData(
        format,
        {
          ...data,
          rows: data.rows.slice(0, PREVIEW_ROWS).map((row) => row.map((v) => (v === null ? null : cellPreview(v)))),
        },
        effective,
      ),
    [format, data, effective],
  );
  const text = () => exportData(format, data, effective);
  const set = (k: keyof ExportOptions) => (v: boolean) => setOptions((o) => ({ ...o, [k]: v }));

  const browse = async () => {
    try {
      const { save } = await import("@/platform/dialog");
      const f = EXPORT_FORMATS.find((x) => x.id === format)!;
      const path = await save({ defaultPath: file, filters: [{ name: f.label, extensions: [f.extension] }] });
      if (path) setFile(path);
    } catch {
      // No dialog (tests): keep typing the path.
    }
  };

  const cancelOrClose = () => {
    if (exporting && activeRequest.current !== null) {
      void commands.cancelRequest(activeRequest.current);
      return;
    }
    closeDialog();
  };

  const toFile = async () => {
    const path = file.trim();
    if (!path || exporting) return;
    const target = /^([a-zA-Z]:)?[\\/]/.test(path) || !dir ? path : joinPath(dir, path);
    if (useStream && streamTarget && streamFormat) {
      const req = nextRequestId();
      activeRequest.current = req;
      setExporting(true);
      setStreamedRows(0);
      try {
        const channel = new Channel<DbExportProgress>((p) => {
          if (activeRequest.current === req) setStreamedRows(p.rowsWritten);
        });
        const res = await call(
          commands.dbExportTableStream(
            req,
            streamTarget.id,
            streamTarget.schema,
            streamTarget.table,
            streamTarget.filter ?? null,
            streamTarget.sort ?? [],
            target,
            { format: streamFormat, header: effective.columnHeader, batchSize: 1000 },
            channel,
          ),
        );
        notifications().notify({
          level: "info",
          title: `${res.rowsWritten} rows exported`,
          body: res.path,
          key: "db-export",
        });
        closeDialog();
      } catch (e) {
        if (!isCancelled(e)) {
          notifications().notify({
            level: "error",
            title: "Cannot export data",
            body: e instanceof Error ? e.message : String(e),
          });
        }
      } finally {
        if (activeRequest.current === req) {
          activeRequest.current = null;
          setExporting(false);
          setStreamedRows(null);
        }
      }
      return;
    }
    try {
      await call(commands.dbExportFile(target, text()));
      notifications().notify({
        level: "info",
        title: `${data.rows.length} rows exported`,
        body: target,
        key: "db-export",
      });
      closeDialog();
    } catch (e) {
      notifications().notify({
        level: "error",
        title: "Cannot export data",
        body: e instanceof Error ? e.message : String(e),
      });
    }
  };

  return (
    <Dialog
      open
      onClose={cancelOrClose}
      title="Export Data"
      width={860}
      buttons={[
        { label: exporting ? "Stop Export" : "Cancel", role: "cancel", onClick: cancelOrClose },
        {
          label: "Copy to Clipboard",
          disabled: exporting,
          onClick: () => {
            void writeClipboardText(text());
            closeDialog();
          },
        },
        {
          label: exporting
            ? streamedRows !== null
              ? tx`Exporting… ${streamedRows} rows`
              : tx("Exporting…")
            : "Export to File",
          role: "default",
          disabled: !file.trim() || exporting,
          onClick: () => void toFile(),
        },
      ]}
    >
      <div className={styles.exportDialog}>
        <div className={styles.exportOptions}>
          <span className={styles.formLabel}>
            <T>Source:</T>
          </span>
          <Input readOnly value={source} aria-label="Source" />
          <span className={styles.formLabel}>
            <T>Extractor:</T>
          </span>
          <Select
            aria-label="Extractor"
            value={format}
            options={EXPORT_FORMATS.map((f) => ({ value: f.id, label: f.label }))}
            onChange={(v) => changeFormat(v as ExportFormat)}
          />
          {streamTarget && (
            <Checkbox
              checked={useStream}
              disabled={!canStream || exporting}
              onChange={setStreamAll}
              label="Export all rows (stream to file)"
            />
          )}
          <Checkbox
            checked={effective.transpose}
            disabled={!tabular || exporting}
            onChange={set("transpose")}
            label="Transpose"
          />
          <Checkbox
            checked={effective.columnHeader}
            disabled={!tabular || exporting}
            onChange={set("columnHeader")}
            label="Add column header"
          />
          <Checkbox
            checked={effective.rowHeader}
            disabled={!tabular || exporting}
            onChange={set("rowHeader")}
            label="Add row header"
          />
          <span className={styles.formLabel}>
            <T>Output file:</T>
          </span>
          <div className={styles.formRow}>
            <Input
              mono
              aria-label="Output file"
              value={file}
              disabled={exporting}
              onChange={(e) => setFile(e.target.value)}
            />
            <IconButton icon="folder" title="Browse…" disabled={exporting} onClick={() => void browse()} />
          </div>
        </div>
        <div className={styles.exportPreview}>
          <span className={styles.formLabel}>
            <T>Export preview:</T>
          </span>
          <CodePreview
            className={styles.exportPreviewText}
            aria-label="Export preview"
            sql={SQL_FORMATS.has(format)}
            text={preview + (data.rows.length > PREVIEW_ROWS ? `\n… ${data.rows.length - PREVIEW_ROWS} more rows` : "")}
          />
        </div>
      </div>
    </Dialog>
  );
}
