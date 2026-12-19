import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { provideAgentsService, useConsoleRules } from "@/workbench/contributions";
import { MessagesHost } from "@/workbench/messages";
import { createMemoryPluginsBackend, setPluginsBackend, type PluginsBackend } from "./backend";
import { handleRuntimeEvent } from "./runtimeUi";

describe("links and clipboard writes from a plugin", () => {
  let open: ReturnType<typeof vi.spyOn>;
  let writeText: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    open = vi.spyOn(window, "open").mockImplementation(() => null);
    writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(<MessagesHost />);
  });

  afterEach(() => {
    open.mockRestore();
  });

  it("acts at once for plugins running on this machine", () => {
    handleRuntimeEvent({ type: "copyToClipboard", pluginId: "p", text: "local" });
    handleRuntimeEvent({ type: "openUrl", pluginId: "p", url: "https://example.com/" });
    expect(writeText).toHaveBeenCalledWith("local");
    expect(open).toHaveBeenCalledWith("https://example.com/", "_blank", "noopener");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("clipboard reads for a plugin command", () => {
  let answerClipboard: ReturnType<typeof vi.fn<PluginsBackend["answerClipboard"]>>;
  let readText: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    answerClipboard = vi.fn<PluginsBackend["answerClipboard"]>().mockResolvedValue(undefined);
    setPluginsBackend({ ...createMemoryPluginsBackend(), answerClipboard });
    readText = vi.fn().mockResolvedValue("curl https://example.com");
    Object.defineProperty(navigator, "clipboard", { value: { readText }, configurable: true });
    render(<MessagesHost />);
  });

  afterEach(() => {
    setPluginsBackend(null);
  });

  const request = (requestId: string) =>
    act(() => void handleRuntimeEvent({ type: "clipboardRequested", pluginId: "p", requestId }));

  it("answers at once with this machine's clipboard for plugins running here", async () => {
    request("1");
    await vi.waitFor(() =>
      expect(answerClipboard).toHaveBeenCalledWith("1", {
        kind: "content",
        text: "curl https://example.com",
        png: null,
      }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("answers an empty clipboard as empty, and a failed read as failed", async () => {
    readText.mockResolvedValueOnce("");
    request("2");
    await vi.waitFor(() =>
      expect(answerClipboard).toHaveBeenCalledWith("2", { kind: "content", text: null, png: null }),
    );
    readText.mockRejectedValueOnce(new Error("Read permission denied."));
    request("3");
    await vi.waitFor(() =>
      expect(answerClipboard).toHaveBeenCalledWith("3", { kind: "failed", message: "Read permission denied." }),
    );
  });
});

describe("agent task handoff from a plugin", () => {
  afterEach(() => provideAgentsService(undefined));

  it("opens the task with its prompt through the agents service", () => {
    const openTaskWithPrompt = vi.fn();
    provideAgentsService({ openTaskWithPrompt });
    expect(handleRuntimeEvent({ type: "openAgentTask", taskId: "t1", prompt: "Summarize the diff" })).toBe(true);
    expect(openTaskWithPrompt).toHaveBeenCalledWith("t1", "Summarize the diff");
  });

  it("is handled gracefully when this window has no agents service", () => {
    provideAgentsService(undefined);
    expect(handleRuntimeEvent({ type: "openAgentTask", taskId: "t1", prompt: "Summarize the diff" })).toBe(true);
  });
});

describe("console rules from a plugin", () => {
  it("replace that plugin's rules and go away with an empty list", () => {
    const rule = {
      pattern: "JOB-\\d+",
      ignoreCase: false,
      foreground: "cyan",
      background: null,
      styles: [],
      wholeLine: false,
      enabled: true,
    };
    expect(handleRuntimeEvent({ type: "consoleRulesChanged", pluginId: "acme.grep", rules: [rule] })).toBe(true);
    expect(useConsoleRules.getState().providers.get("acme.grep")).toEqual([rule]);
    handleRuntimeEvent({ type: "consoleRulesChanged", pluginId: "acme.grep", rules: [] });
    expect(useConsoleRules.getState().providers.has("acme.grep")).toBe(false);
  });
});
