import { afterEach, expect, it } from "vitest";
import { _resetI18nForTests, setLocale, tx } from "@/platform/i18n";
import { usePlatform } from "@/platform/platformInfo";
import { patchSavedBody } from "../patches";

afterEach(() => _resetI18nForTests());

it.each([
  [
    "macos",
    "Patch file created successfully. Show it in Finder?",
    "Arquivo de patch criado com sucesso. Mostrar no Finder?",
  ],
  [
    "windows",
    "Patch file created successfully. Show it in Explorer?",
    "Arquivo de patch criado com sucesso. Mostrar no Explorer?",
  ],
  [
    "linux",
    "Patch file created successfully. Show it in Files?",
    "Arquivo de patch criado com sucesso. Mostrar nos Arquivos?",
  ],
])("asks to show the saved patch in the %s file manager", async (os, english, portuguese) => {
  const previous = usePlatform.getState().os;
  try {
    usePlatform.setState({ os });
    expect(patchSavedBody()).toBe(english);
    await setLocale("pt");
    expect(tx(patchSavedBody())).toBe(portuguese);
  } finally {
    usePlatform.setState({ os: previous });
  }
});
