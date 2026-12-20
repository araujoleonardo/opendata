import { renderHook } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { _resetI18nForTests, setLocale, useI18n } from "@/platform/i18n";
import { isSignInErrorMessage, useAgentErrorText } from "./loginHint";

afterEach(() => _resetI18nForTests());

async function setPortugueseSignInLocale() {
  await setLocale("pt");
  useI18n.setState((s) => ({
    texts: {
      ...s.texts,
      "{name} needs you to sign in. {hint}": "{name} precisa que você entre. {hint}",
      "Run `{command}` in a terminal.": "Execute `{command}` em um terminal.",
      "Run `{command}` in a terminal and sign in.": "Execute `{command}` em um terminal e entre.",
    },
  }));
}

it("recognizes IDE sign-in guidance messages", () => {
  expect(isSignInErrorMessage("GitHub Copilot needs you to sign in. Run `copilot login` in a terminal.")).toBe(true);
  expect(isSignInErrorMessage("Agent says: authentication failed")).toBe(false);
});

it.each([
  ["Run `cursor-agent login` in a terminal.", "Execute `cursor-agent login` em um terminal."],
  [
    "Run `'/registry path/cursor-agent' login` in a terminal.",
    "Execute `'/registry path/cursor-agent' login` em um terminal.",
  ],
  [
    "Run `& 'C:\\Agent Tools\\cursor-agent.cmd' login` in a terminal.",
    "Execute `& 'C:\\Agent Tools\\cursor-agent.cmd' login` em um terminal.",
  ],
  ["Run `'/registry/claude'` in a terminal and sign in.", "Execute `'/registry/claude'` em um terminal e entre."],
])("translates sign-in guidance with its command intact: %s", async (hint, translated) => {
  await setPortugueseSignInLocale();
  const { result } = renderHook(() => useAgentErrorText(`Cursor needs you to sign in. ${hint}`));
  expect(result.current).toBe(`Cursor precisa que você entre. ${translated}`);
});

it("preserves external agent errors", async () => {
  await setPortugueseSignInLocale();
  const { result } = renderHook(() => useAgentErrorText("Agent says: authentication failed"));
  expect(result.current).toBe("Agent says: authentication failed");
});

it("translates Qoder CN sign-in guidance through the existing template", async () => {
  await setPortugueseSignInLocale();
  const { result } = renderHook(() =>
    useAgentErrorText("Qoder CN needs you to sign in. Run `qoderclicn login` in a terminal."),
  );
  expect(result.current).toBe("Qoder CN precisa que você entre. Execute `qoderclicn login` em um terminal.");
});

it("translates only the guidance when the agent adds its own explanation", async () => {
  await setPortugueseSignInLocale();
  const details = "Authentication failed: token expired.\nRun `account repair` in a terminal.";
  const { result } = renderHook(() =>
    useAgentErrorText(
      `Google Antigravity needs you to sign in. Run \`'/registry/antigravity' auth login\` in a terminal.\n\n${details}`,
    ),
  );
  expect(result.current).toBe(
    `Google Antigravity precisa que você entre. Execute \`'/registry/antigravity' auth login\` em um terminal.\n\n${details}`,
  );
});
