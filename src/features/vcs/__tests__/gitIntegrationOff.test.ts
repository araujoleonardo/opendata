import { afterEach, describe, expect, it } from "vitest";
import { getAction } from "@/platform/actions";
import { useOtherVcsRoots } from "@/platform/gitEnabled";
import { useProject } from "@/platform/project";
import { hiddenMenuEntries } from "@/platform/workflowSettings";
import { registerVcsActions } from "../actions";
import { trackOtherVcsRoots, useVcs } from "../store";

let off: Array<() => void> = [];

afterEach(() => {
  off.reverse().forEach((dispose) => dispose());
  off = [];
  useVcs.setState({ roots: [], kinds: {}, repo: null });
  useProject.setState({ settings: null });
});

describe("Settings › Git › Enable Git integration off (Review #2 P1 14)", () => {
  it("leaves nothing of version control when Git is off and no repository is found", () => {
    useProject.setState({ settings: { vcs: { git: { enabled: false } } } as never });
    useVcs.setState({ root: "/p", roots: [], kinds: {}, repo: null });
    off = [trackOtherVcsRoots(), registerVcsActions()];
    // Git's repositories are not looked for: nothing of it is left.
    expect(getAction("vcs.commit")).toBeUndefined();
    expect(hiddenMenuEntries(undefined, useOtherVcsRoots.getState().present)).toEqual(["git", "vcs.cloneProject"]);
  });
});
