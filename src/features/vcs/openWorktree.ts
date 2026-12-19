import { executeAction } from "@/platform/actions";

/** Opens a worktree as a project in the current or a new window. */
export async function openWorktree(path: string, newWindow = false): Promise<void> {
  await executeAction("file.openProjectPath", newWindow ? { path, newWindow } : path);
}
