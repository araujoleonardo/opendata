/**
 * Active Sessions monitor: inspects running server sessions/queries and lets the user
 * cancel a running query or terminate a backend session.
 */
import { useCallback, useEffect, useState } from "react";
import { call, commands, nextRequestId, type DbActiveSession } from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { Button, Dialog, EmptyState, Spinner, T } from "@/ui";
import { notifications } from "@/workbench/contributions";
import { closeDialog, sourceById } from "./store";

function formatDuration(ms: number | null): string {
  if (ms === null || !Number.isFinite(ms)) return "—";
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  return `${Math.floor(ms / 60_000)}m ${Math.floor((ms % 60_000) / 1000)}s`;
}

export function SessionsDialog({ id }: { id: string }) {
  const source = sourceById(id);
  const [sessions, setSessions] = useState<DbActiveSession[]>([]);
  const [reloadTick, setReloadTick] = useState(0);
  const [loadedTick, setLoadedTick] = useState(-1);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const loading = loadedTick !== reloadTick;

  useEffect(() => {
    let alive = true;
    void call(commands.dbActiveSessions(nextRequestId(), id))
      .then((list) => {
        if (!alive) return;
        setSessions(list);
        setError(null);
        setLoadedTick(reloadTick);
      })
      .catch((e: unknown) => {
        if (!alive) return;
        setError(e instanceof Error ? e.message : String(e));
        setLoadedTick(reloadTick);
      });
    return () => {
      alive = false;
    };
  }, [id, reloadTick]);

  const refresh = useCallback(() => setReloadTick((n) => n + 1), []);

  const stopSession = async (sessionId: string, terminate: boolean) => {
    setBusyId(sessionId);
    try {
      await call(commands.dbCancelServerSession(nextRequestId(), id, sessionId, terminate));
      notifications().notify({
        level: "info",
        title: terminate ? tx`Session ${sessionId} terminated` : tx`Query cancelled on session ${sessionId}`,
        key: "db-sessions",
      });
      refresh();
    } catch (e) {
      notifications().notify({
        level: "error",
        title: tx("Cannot stop session"),
        body: e instanceof Error ? e.message : String(e),
        key: "db-sessions",
      });
    } finally {
      setBusyId(null);
    }
  };

  return (
    <Dialog
      open
      onClose={closeDialog}
      title={source?.name ? tx`Active Sessions — ${source.name}` : tx("Active Sessions")}
      width={920}
      buttons={[
        { label: "Refresh", disabled: loading, onClick: () => void refresh() },
        { label: "Close", role: "cancel" },
      ]}
    >
      <div style={{ minHeight: 320, maxHeight: 520, overflow: "auto", padding: "var(--space-2)" }}>
        {loading && !sessions.length && (
          <div style={{ display: "flex", alignItems: "center", gap: "var(--space-2)", padding: "var(--space-4)" }}>
            <Spinner />
            <T>Loading active sessions…</T>
          </div>
        )}
        {error && <EmptyState title={error} />}
        {!loading && !error && !sessions.length && <EmptyState title="No active sessions found" />}
        {!error && sessions.length > 0 && (
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: "var(--font-size-sm)" }}>
            <thead>
              <tr style={{ textAlign: "left", borderBottom: "1px solid var(--border-subtle)" }}>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>ID</T>
                </th>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>User</T>
                </th>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>Database</T>
                </th>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>State</T>
                </th>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>Duration</T>
                </th>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>Query</T>
                </th>
                <th style={{ padding: "var(--space-2)" }}>
                  <T>Actions</T>
                </th>
              </tr>
            </thead>
            <tbody>
              {sessions.map((s) => (
                <tr key={s.id} style={{ borderBottom: "1px solid var(--border-subtle)" }}>
                  <td style={{ padding: "var(--space-2)", fontFamily: "var(--font-mono)" }}>{s.id}</td>
                  <td style={{ padding: "var(--space-2)" }}>{s.user ?? "—"}</td>
                  <td style={{ padding: "var(--space-2)" }}>{s.database ?? "—"}</td>
                  <td style={{ padding: "var(--space-2)" }}>{s.state ?? "—"}</td>
                  <td style={{ padding: "var(--space-2)", whiteSpace: "nowrap" }}>{formatDuration(s.durationMs)}</td>
                  <td
                    style={{
                      padding: "var(--space-2)",
                      fontFamily: "var(--font-mono)",
                      maxWidth: 320,
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                    title={s.query ?? undefined}
                  >
                    {s.query ?? "—"}
                  </td>
                  <td style={{ padding: "var(--space-2)", display: "flex", gap: "var(--space-1)" }}>
                    <Button variant="ghost" disabled={busyId === s.id} onClick={() => void stopSession(s.id, false)}>
                      <T>Cancel Query</T>
                    </Button>
                    <Button variant="ghost" disabled={busyId === s.id} onClick={() => void stopSession(s.id, true)}>
                      <T>Terminate</T>
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </Dialog>
  );
}
