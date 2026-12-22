/**
 * File › New Project…: creates an empty project folder (optionally initialized with Git)
 * and opens it in a new window (or this one when it has no project).
 *
 * In the desktop app the wizard has its own native window (`new-project-<parent>`, see
 * `newProjectWindow.tsx`), which hands the created folder back to its project window; the
 * browser build shows it as a dialog in the page.
 */
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { call, commands, isTauri } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { isModuleLocation } from "@/platform/projectModules";
import { useTx } from "@/platform/i18n";
import { logError } from "@/platform/errorLog";
import { windowBackgroundHex } from "@/workbench/theme";
import { WindowDialogFrame } from "@/workbench/WindowDialogFrame";
import { Checkbox, Dialog, type DialogButton, Icon, IconButton, Input, T } from "@/ui";
import { defaultProjectDirectory, openProjectWithPolicy } from "./windows";
import styles from "./newProject.module.css";

const useNewProject = create<{ open: boolean }>(() => ({ open: false }));
const showInPage = () => useNewProject.setState({ open: true });

/** Sent by the New Project window to its project window with the created folder. */
export const NEW_PROJECT_CREATED = "openidea://new-project/created";

/** File › New Project…: its own window in the desktop app, else a dialog in this page. */
export function showNewProject() {
  if (!isTauri()) return showInPage();
  void call(commands.windowOpenNewProject(windowBackgroundHex())).catch((e: unknown) => {
    logError("cannot open the New Project window", e);
    showInPage();
  });
}

/** Opens a project the New Project window created, like the in-page dialog does. */
export function openCreatedProject(dir: string) {
  void getCurrentWebviewWindow()
    .setFocus()
    .catch(() => {});
  return openProjectWithPolicy(dir);
}

export function NewProjectOverlay() {
  const open = useNewProject((s) => s.open);
  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let off: (() => void) | undefined;
    void getCurrentWebviewWindow()
      .listen<{ dir: string }>(NEW_PROJECT_CREATED, ({ payload }) => {
        void openCreatedProject(payload.dir).catch((e: unknown) => logError("cannot open the new project", e));
      })
      .then((u) => (disposed ? u() : (off = u)));
    return () => {
      disposed = true;
      off?.();
    };
  }, []);
  return open ? <NewProjectDialog onClose={() => useNewProject.setState({ open: false })} /> : null;
}

/** Why `name` cannot be a project folder name, or null. */
export function projectNameError(name: string): string | null {
  const n = name.trim();
  if (!n) return "Enter a project name";
  if (/[/\\:*?"<>|]/.test(n) || n === "." || n === ".." || n.startsWith("."))
    return "The name contains characters a folder name cannot have";
  return null;
}

export function joinPath(dir: string, name: string): string {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.endsWith("/") || dir.endsWith("\\") ? `${dir}${name.trim()}` : `${dir}${sep}${name.trim()}`;
}

function errorText(e: unknown) {
  return e instanceof Error ? e.message : String(e);
}

const LOCATION_KEY = "openidea.newProject.location";
const DEFAULT_NAME = "untitled";

function lastLocation(): string {
  try {
    return localStorage.getItem(LOCATION_KEY) ?? "";
  } catch {
    return "";
  }
}

function saveLocation(dir: string) {
  try {
    localStorage.setItem(LOCATION_KEY, dir);
  } catch {
    /* ignore */
  }
}

function initialLocation(): string {
  const saved = lastLocation();
  if (saved) return saved;
  const current = useProject.getState().project?.root;
  if (current) {
    const i = Math.max(current.lastIndexOf("/"), current.lastIndexOf("\\"));
    if (i > 0) return current.slice(0, i);
  }
  return "";
}

export function NewProjectDialog({
  onClose,
  standalone = false,
  onCreated,
  moduleRoot,
  location: presetLocation,
}: {
  onClose: () => void;
  standalone?: boolean;
  /** Opens the created project; defaults to opening it from this window. */
  onCreated?: (dir: string, values?: Record<string, string>) => Promise<void>;
  /** New Module reuses the dialog, keeping the result in the open project. */
  moduleRoot?: string;
  location?: string;
}) {
  const tx = useTx();
  const [name, setName] = useState(DEFAULT_NAME);
  const [nameEdited, setNameEdited] = useState(false);
  const [location, setLocation] = useState(
    () => presetLocation ?? (initialLocation() || defaultProjectDirectory() || ""),
  );
  const [git, setGit] = useState(false);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const dir = location.trim();
    if (nameEdited || !dir) return;
    let live = true;
    const timer = setTimeout(() => {
      call(commands.fsFreeName(dir, DEFAULT_NAME))
        .then((free) => live && setName(free))
        .catch(() => {});
    }, 200);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [location, nameEdited]);

  const syntaxError = projectNameError(name);
  const path = location.trim() && !syntaxError ? joinPath(location.trim(), name.trim()) : "";
  const moduleLocationError = moduleRoot && path && !isModuleLocation(moduleRoot, path);
  const nameError = syntaxError ?? (moduleLocationError ? "Create the module inside the opened project" : null);
  const invalid = !!nameError || !location.trim() || creating;

  const browse = async () => {
    if (!isTauri()) return;
    const { open } = await import("@/platform/dialog");
    const picked = await open({
      directory: true,
      multiple: false,
      title: "Project Location",
      defaultPath: location || undefined,
    });
    const dir = Array.isArray(picked) ? picked[0] : picked;
    if (dir) setLocation(dir);
  };

  const createProject = async () => {
    if (invalid || !path) return;
    setCreating(true);
    setError(null);
    try {
      await call(commands.fsCreateDir(path));
      if (git) {
        await call(commands.vcsInit(path));
      }
      if (!moduleRoot) saveLocation(location.trim());
      if (onCreated) {
        if (moduleRoot) await onCreated(path, {});
        else await onCreated(path);
        return;
      }
      onClose();
      await openProjectWithPolicy(path);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setCreating(false);
    }
  };

  const title = moduleRoot ? "New Module" : "New Project";
  const buttons: DialogButton[] = [
    { label: tx("Cancel"), role: "cancel", onClick: onClose },
    { label: tx("Create"), role: "default", disabled: invalid, onClick: () => void createProject() },
  ];

  const body = (
    <div className={styles.form}>
      <label className={styles.row}>
        <span className={styles.label}>
          <T>Name:</T>
        </span>
        <div className={styles.control}>
          <Input
            value={name}
            autoFocus
            onChange={(e) => {
              setNameEdited(true);
              setName(e.target.value);
            }}
            onKeyDown={(e) => e.key === "Enter" && !invalid && void createProject()}
          />
          {nameError && <div className={styles.error}>{tx(nameError)}</div>}
        </div>
      </label>
      <label className={styles.row}>
        <span className={styles.label}>
          <T>Location:</T>
        </span>
        <div className={styles.control}>
          <div className={styles.pathRow}>
            <Input
              value={location}
              onChange={(e) => setLocation(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && !invalid && void createProject()}
            />
            {isTauri() && <IconButton icon="folder" title={tx("Browse")} onClick={() => void browse()} />}
          </div>
          {path && <div className={styles.hint}>{path}</div>}
        </div>
      </label>
      <div className={styles.row}>
        <span className={styles.label} />
        <div className={styles.control}>
          <Checkbox checked={git} onChange={setGit} label={tx("Create Git repository")} />
        </div>
      </div>
      {error && (
        <div className={styles.error}>
          <Icon name="error" /> {error}
        </div>
      )}
    </div>
  );

  if (standalone) {
    return (
      <WindowDialogFrame title={tx(title)} buttons={buttons} onCancel={onClose}>
        {body}
      </WindowDialogFrame>
    );
  }
  return (
    <Dialog open title={tx(title)} buttons={buttons} onClose={onClose} width={540}>
      {body}
    </Dialog>
  );
}
