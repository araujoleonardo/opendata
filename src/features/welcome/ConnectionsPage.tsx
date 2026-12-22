/**
 * Welcome › Connections: list saved global and default-workspace database connections,
 * open any of them directly into the Default Workspace, or create a new connection
 * without having to open a project folder first.
 */
import { useEffect, useMemo, useState } from "react";
import { executeAction } from "@/platform/actions";
import { tx } from "@/platform/i18n";
import { call, commands, isTauri, type DataSource, type DbDriver } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { Button, Icon, SearchField, Spinner, T } from "@/ui";
import { notifications } from "@/workbench/contributions";
import { openRecent } from "./recent";
import styles from "./Welcome.module.css";

const DRIVER_LABELS: Record<DbDriver, string> = {
  sqlite: "SQLite",
  postgres: "PostgreSQL",
  mysql: "MySQL",
  sqlServer: "SQL Server",
  oracle: "Oracle",
  clickhouse: "ClickHouse",
  snowflake: "Snowflake",
  jdbc: "JDBC",
};

const DRIVER_ICONS: Record<DbDriver, string> = {
  sqlite: "db-sqlite",
  postgres: "db-postgres",
  mysql: "db-mysql",
  sqlServer: "db-sqlserver",
  oracle: "db-oracle",
  clickhouse: "db-clickhouse",
  snowflake: "db-snowflake",
  jdbc: "toolwindow-database",
};

function connectionSubtitle(s: DataSource): string {
  const driver = (s.driver && DRIVER_LABELS[s.driver]) || s.driver || "";
  if (s.file) return driver ? `${driver} · ${s.file}` : s.file;
  const host = s.host ? (s.port ? `${s.host}:${s.port}` : s.host) : "";
  const target = [host, s.database].filter(Boolean).join("/");
  return target ? `${driver} · ${target}` : driver;
}

async function openDefaultWorkspaceThen(after?: () => unknown): Promise<void> {
  try {
    const path = await call(commands.dbDefaultWorkspace());
    const opened = await openRecent({ path, name: "OpenData" });
    if (opened && after) await after();
  } catch (e) {
    notifications().notify({
      level: "error",
      title: tx("Cannot open workspace"),
      body: e instanceof Error ? e.message : String(e),
      key: "welcome-connections",
    });
  }
}

export function ConnectionsPage() {
  const opening = useProject((s) => s.opening);
  const [sources, setSources] = useState<DataSource[]>([]);
  const [loaded, setLoaded] = useState(!isTauri());
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!isTauri()) return;
    let alive = true;
    void call(commands.dbGlobalSources())
      .then((list) => {
        if (alive) {
          setSources(list);
          setLoaded(true);
        }
      })
      .catch(() => {
        if (alive) setLoaded(true);
      });
    return () => {
      alive = false;
    };
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return sources;
    return sources.filter((s) => {
      const hay = `${s.name ?? ""} ${s.driver} ${s.host ?? ""} ${s.database ?? ""} ${s.file ?? ""}`.toLowerCase();
      return hay.includes(q);
    });
  }, [sources, query]);

  const disabled = opening || busy;

  const runInWorkspace = async (after?: () => unknown) => {
    if (disabled) return;
    setBusy(true);
    try {
      await openDefaultWorkspaceThen(after);
    } finally {
      setBusy(false);
    }
  };

  const openNewConnection = () => runInWorkspace(() => executeAction("db.newDataSource", { global: true }));
  const openDatabaseFile = () => runInWorkspace(() => executeAction("db.newDataSourceFromFile"));
  const openWorkbench = () => runInWorkspace();
  const openConnection = (id: string) => runInWorkspace(() => executeAction("db.openConsole", id));

  return (
    <div className={styles.projects}>
      <div className={styles.header}>
        <SearchField
          value={query}
          onChange={setQuery}
          placeholder={tx("Search connections")}
          aria-label={tx("Search connections")}
          className={styles.search}
        />
        <div className={styles.headerButtons} role="group" aria-label={tx("Connection actions")}>
          <Button
            size="small"
            variant="primary"
            icon="plus"
            disabled={disabled}
            onClick={() => void openNewConnection()}
          >
            <span className={styles.headerActionLabel}>
              <T>New Data Source…</T>
            </span>
          </Button>
          <Button size="small" icon="folder" disabled={disabled} onClick={() => void openDatabaseFile()}>
            <span className={styles.headerActionLabel}>
              <T>Database File…</T>
            </span>
          </Button>
          <Button size="small" icon="toolwindow-database" disabled={disabled} onClick={() => void openWorkbench()}>
            <span className={styles.headerActionLabel}>
              <T>Open Workspace</T>
            </span>
          </Button>
        </div>
      </div>

      {!loaded ? (
        <div className={styles.reopening} role="status">
          <Spinner size={16} />
          <T>Loading connections…</T>
        </div>
      ) : !sources.length ? (
        <div className={styles.landing}>
          <Icon name="toolwindow-database" size={28} />
          <h2 className={styles.landingTitle}>
            <T>No database connections yet</T>
          </h2>
          <p className={styles.landingText}>
            <T>Connect to a database server or open a local SQLite / DuckDB file without opening a project folder.</T>
          </p>
          <div className={styles.landingActions}>
            <Button variant="primary" icon="plus" disabled={disabled} onClick={() => void openNewConnection()}>
              <T>New Data Source…</T>
            </Button>
            <Button icon="folder" disabled={disabled} onClick={() => void openDatabaseFile()}>
              <T>Database File…</T>
            </Button>
          </div>
        </div>
      ) : !filtered.length ? (
        <div className={styles.noMatches}>
          <T>No matching connections</T>
        </div>
      ) : (
        <div className={styles.projectList} role="listbox" aria-label={tx("Saved connections")}>
          {filtered.map((source) => {
            const id = source.id ?? "";
            return (
              <button
                key={id}
                type="button"
                role="option"
                aria-selected={false}
                className={styles.project}
                disabled={disabled}
                onClick={() => void openConnection(id)}
              >
                <span className={styles.tile}>
                  <Icon name={(source.driver && DRIVER_ICONS[source.driver]) || "toolwindow-database"} size={18} />
                </span>
                <span className={styles.projectText}>
                  <span className={styles.projectName}>{source.name || id}</span>
                  <span className={styles.projectPath}>{connectionSubtitle(source)}</span>
                </span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
