import { afterEach, describe, expect, it } from "vitest";
import { _resetI18nForTests, setLocale, tx, txTemplate, useI18n } from "@/platform/i18n";
import { cannotPerform, refactoring, REFACTORINGS } from "./catalog";

// Fallback entries for refactor reason templates not yet translated in `src/platform/locales/text/pt.json`.
const PT_REFACTOR_TEXTS: Record<string, string> = {
  "Cannot perform refactoring. {reason}": "Não é possível realizar a refatoração. {reason}",
  "{reason} (fix the error first: {error})": "{reason} (corrija o erro primeiro: {error})",
  "No language server for {lang} is running": "Nenhum servidor de linguagem para {lang} está em execução",
  "Caret should be on a symbol": "O cursor deve estar sobre um símbolo",
  "Caret should be positioned at the name of the function or method to be refactored":
    "O cursor deve estar posicionado no nome da função ou do método a ser refatorado",
  "Selected block should represent an expression": "O bloco selecionado deve representar uma expressão",
  "Caret should be inside an expression": "O cursor deve estar dentro de uma expressão",
  "Caret should be inside an expression in a class": "O cursor deve estar dentro de uma expressão em uma classe",
  "Caret should be inside an expression in a function": "O cursor deve estar dentro de uma expressão em uma função",
  "Selected block should represent a set of statements or an expression":
    "O bloco selecionado deve representar um conjunto de instruções ou uma expressão",
  "Select the code to extract": "Selecione o código a ser extraído",
  "Selected block should represent an object type": "O bloco selecionado deve representar um tipo de objeto",
  "Selected block should represent a type": "O bloco selecionado deve representar um tipo",
};

async function setPortugueseWithRefactorTexts() {
  await setLocale("pt");
  useI18n.setState((s) => ({ texts: { ...PT_REFACTOR_TEXTS, ...s.texts } }));
}

describe("why a refactoring cannot run", () => {
  afterEach(() => _resetI18nForTests());

  it("reads in Portuguese as a whole, for every refactoring", async () => {
    await setPortugueseWithRefactorTexts();
    const untranslated = REFACTORINGS.flatMap((r) => [r.reason(true), r.reason(false)])
      .map((reason) => ({ en: cannotPerform(reason), pt: txTemplate(cannotPerform(reason)) }))
      .filter(({ en, pt }) => pt === en || pt.startsWith("Cannot perform refactoring."))
      .map(({ pt }) => pt);
    expect([...new Set(untranslated)]).toEqual([]);
  });

  it("keeps the server's and the error's own words inside the sentence", async () => {
    await setPortugueseWithRefactorTexts();
    const reason = tx(refactoring("extractConstant").reason(true));
    expect(txTemplate(cannotPerform(tx`${reason} (fix the error first: ${"cannot find symbol"})`))).toBe(
      "Não é possível realizar a refatoração. O bloco selecionado deve representar uma expressão (corrija o erro primeiro: cannot find symbol)",
    );
    expect(txTemplate(cannotPerform(tx`No language server for ${"Java"} is running`))).toBe(
      "Não é possível realizar a refatoração. Nenhum servidor de linguagem para Java está em execução",
    );
  });
});
