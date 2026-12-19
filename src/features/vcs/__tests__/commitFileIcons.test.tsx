import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import type { FileStatus } from "@/bindings";

vi.mock("@/platform/ipc", async (original) => {
  const real = await original<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    commands: {
      ...real.commands,
    },
  };
});

vi.mock("@/ui", async (original) => ({
  ...(await original<typeof import("@/ui")>()),
  Icon: ({ name }: { name: string }) => <span data-testid={`icon-${name}`} />,
}));

vi.mock("../DiffEditor", () => ({ DiffEditor: () => <div /> }));

import { useProject } from "@/platform/project";
import { useBuildPresentation } from "@/platform/projectPresentation";
import { useProjectRoots } from "@/platform/projectRoots";
import { ChangesTree } from "../CommitView";
import { useCommit } from "../commitStore";
import { useVcs } from "../store";

const ROOT = "/p";

const statusFile = (
  relPath: string,
  unstaged: FileStatus["unstaged"] = "modified",
  staged: FileStatus["staged"] = null,
  renamedFrom: string | null = null,
): FileStatus => ({
  path: `${ROOT}/${relPath}`,
  relPath,
  staged,
  unstaged,
  renamedFrom,
});

function iconOf(label: string): string | null {
  return screen.getByText(label).previousElementSibling?.getAttribute("data-testid") ?? null;
}

describe("Commit changes tree file icons", () => {
  beforeEach(() => {
    localStorage.clear();
    useProject.setState({
      project: { name: "p", root: ROOT, trusted: true, isGit: true, settings: {} } as never,
      settings: {} as never,
    });
    useProjectRoots.setState({
      root: ROOT,
      detected: [
        { path: "src/test/java", kind: "test", detectedFrom: "pom.xml" },
        { path: "src/main/resources", kind: "resources", detectedFrom: "pom.xml" },
      ],
      attached: [],
    });
    useBuildPresentation.setState({ modules: new Map(), spring: false });
    useCommit.setState({
      groupByDir: false,
      groupByStaging: false,
      groupByRepo: false,
      showUnversionedSeparately: true,
    });
    useVcs.setState({
      root: ROOT,
      repo: ROOT,
      roots: [ROOT],
      heads: {},
      status: [],
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("shows Project-tree directory, package, module, and excluded folder icons when grouped by directory", async () => {
    useBuildPresentation.setState({ modules: new Map([["app", "maven"]]), spring: false });
    useProjectRoots.setState({
      root: ROOT,
      detected: [
        { path: "app/src/main/java", kind: "source", detectedFrom: "app/pom.xml" },
        { path: "app/src/test/java", kind: "test", detectedFrom: "app/pom.xml" },
        { path: "app/src/main/resources", kind: "resources", detectedFrom: "app/pom.xml" },
        { path: "app/target", kind: "excluded", detectedFrom: "app/pom.xml" },
      ],
      attached: [],
    });
    useCommit.setState({ groupByDir: true, groupByRepo: false });
    useVcs.setState({
      status: [
        statusFile("app/src/main/java/App.java"),
        statusFile("app/src/main/java/com/acme/Order.java"),
        statusFile("app/src/main/java/com/other/Helper.java"),
        statusFile("app/src/test/java/OrderTest.java"),
        statusFile("app/src/main/resources/application.yml"),
        statusFile("app/target/gen.txt"),
        statusFile(".github/CODEOWNERS"),
        statusFile(".github/workflows/ci.yml"),
      ],
    });

    render(<ChangesTree mode="commit" />);
    expect(await screen.findByTestId("icon-module")).toBeInTheDocument();
    expect(iconOf("app")).toBe("icon-module");
    expect(iconOf("java")).toBe("icon-folder-source");
    expect(iconOf("com")).toBe("icon-package");
    expect(iconOf("acme")).toBe("icon-package");
    expect(iconOf("test/java")).toBe("icon-folder-test");
    expect(iconOf("resources")).toBe("icon-folder-resources");
    expect(iconOf("target")).toBe("icon-folder-excluded");
    expect(iconOf(".github")).toBe("icon-folder-github");
  });
});
