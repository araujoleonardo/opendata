import { useProject } from "./project";

let session = 0;
useProject.subscribe((s, prev) => {
  if (s.project?.root !== prev.project?.root) session++;
});

/** Metadata refreshes preserve undo history. A different backend can reuse both the root and edit IDs. */
export const projectSession = () => session;
