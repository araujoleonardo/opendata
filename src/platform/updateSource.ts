import type { UpdateSource } from "@/platform/ipc";
import { useProject } from "@/platform/project";

/** System Settings > Updates > Update source; `auto` picks the CNB mirror for Chinese locales. */
export function updateSource(): UpdateSource {
  const { settings } = useProject.getState();
  const chosen = settings?.general?.updateSource;
  if (chosen === "github" || chosen === "cnb") return chosen;
  // Matches the backend's UpdateSource::resolve, which picks CNB for every `zh*` tag.
  let tag = (settings?.appearance?.locale ?? "").trim();
  if (!tag || tag === "system" || tag === "auto")
    tag = typeof navigator !== "undefined" ? (navigator.language ?? "") : "";
  return tag.toLowerCase().startsWith("zh") ? "cnb" : "github";
}
