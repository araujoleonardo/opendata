import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import type { ServiceTab } from "@/bindings";
import { getAction, registerAction } from "@/platform/actions";
import { setLocale, tx, VerbatimTextContext } from "@/platform/i18n";
import { Button, EmptyState } from "@/ui";
import { InputDialogsHost, pickItems } from "@/workbench/inputDialogs";
import { confirm, MessagesHost } from "@/workbench/messages";
import { createMemoryPluginsBackend, setPluginsBackend } from "../backend";
import { ServicePane } from "../views/ServicePane";

// "Settings" and "Refresh" are IDE text too ("Configurações", "Atualizar"); a plugin means its own.
beforeEach(async () => {
  await setLocale("pt");
});

afterEach(async () => {
  cleanup();
  setPluginsBackend(null);
  await setLocale("en");
});

describe("plugin text", () => {
  it("primitives show given text as written below plugin UI, their own words translated", () => {
    render(
      <>
        <Button>Refresh</Button>
        <VerbatimTextContext.Provider value={true}>
          <Button>Refresh</Button>
          <EmptyState title="Settings" />
        </VerbatimTextContext.Provider>
      </>,
    );
    expect(screen.getByRole("button", { name: "Atualizar" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Refresh" })).toBeTruthy();
    expect(screen.getByText("Settings")).toBeTruthy();
  });

  it("keeps a plugin command's title, translating its IDE category", () => {
    const disposers = [
      registerAction({ id: "test.ide.refresh", title: "Refresh", category: "Tools", run: () => {} }),
      registerAction({ id: "test.plugin.refresh", title: "Refresh", category: "Tools", verbatim: true, run: () => {} }),
    ];
    expect(getAction("test.ide.refresh")?.title).toBe(tx("Refresh"));
    expect(getAction("test.plugin.refresh")?.title).toBe("Refresh");
    expect(getAction("test.plugin.refresh")?.category).toBe(tx("Tools"));
    for (const d of disposers) d();
  });

  it("shows a plugin's service tabs as written", async () => {
    const tabs: ServiceTab[] = [{ id: "settings", label: "Settings", body: { kind: "text", value: "a: 1" } }];
    setPluginsBackend({ ...createMemoryPluginsBackend([]), serviceDetail: async () => tabs });
    render(<ServicePane pluginId="kube" view="pods" itemKey="pod:a" />);
    expect(await screen.findByRole("tab", { name: "Settings" })).toBeTruthy();
  });

  it("asks a plugin's questions as written, with the IDE's own buttons translated", async () => {
    render(
      <>
        <InputDialogsHost />
        <MessagesHost />
      </>,
    );
    act(() => {
      void pickItems({ title: "Settings", items: [{ key: "a", label: "Refresh" }], multiple: false, verbatim: true });
    });
    expect(await screen.findByRole("dialog", { name: "Settings" })).toBeTruthy();
    expect(screen.getByText("Refresh")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Cancelar" })).toBeTruthy();
    cleanup();

    render(<MessagesHost />);
    act(() => {
      void confirm({ title: "Settings", message: "Refresh", ok: tx("OK"), verbatim: true });
    });
    expect(await screen.findByRole("dialog", { name: "Settings" })).toBeTruthy();
    expect(screen.getByText("Refresh")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Cancelar" })).toBeTruthy();
  });
});
