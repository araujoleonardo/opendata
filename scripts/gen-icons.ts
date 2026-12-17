import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const kit = join(root, "opendata-kit-visual");
const icons = join(root, "src-tauri/icons");
const source = join(icons, "source");
const cli = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");

function writeBrandAssets() {
  const icon = join(kit, "opendata-icone.svg");
  copyFileSync(icon, join(root, "src/assets/opendata-logo.svg"));
  copyFileSync(icon, join(root, "docs/favicon.svg"));
  copyFileSync(join(kit, "opendata-logo-curta-fundo-claro.svg"), join(root, "src/ui/openidea/general/openidea.svg"));
  copyFileSync(
    join(kit, "opendata-logo-curta-fundo-escuro.svg"),
    join(root, "src/ui/openidea/general/openidea_dark.svg"),
  );

  const svg = readFileSync(icon, "utf8").trim();
  const artwork = svg.slice(svg.indexOf("\n") + 1, svg.lastIndexOf("\n</svg>"));
  const grey = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 128 128" role="img" aria-label="OpenData Dogfood">
  <defs><filter id="grey"><feColorMatrix type="saturate" values="0"/></filter></defs>
  <g filter="url(#grey)">${artwork}</g>
</svg>
`;
  for (const suffix of ["", "-macos", "-linux", "-windows"]) {
    copyFileSync(icon, join(source, `openidea${suffix}.svg`));
    writeFileSync(join(source, `openidea-dogfood${suffix}.svg`), grey);
  }
  copyFileSync(icon, join(source, "openidea-small.svg"));
  copyFileSync(icon, join(source, "openidea-mark.svg"));
  for (const [theme, background, suffix] of [
    ["light", "claro", ""],
    ["dark", "escuro", "-dark"],
  ] as const) {
    const wordmark = join(kit, `opendata-logo-fundo-${background}.svg`);
    copyFileSync(wordmark, join(source, `openidea-wordmark${suffix}.svg`));
    copyFileSync(wordmark, join(root, `src/assets/opendata-wordmark${suffix}.svg`));
    copyFileSync(wordmark, join(root, `docs/logo/${theme}.svg`));
  }
}

const windows = [
  "icon.ico",
  "StoreLogo.png",
  ...[30, 44, 71, 89, 107, 142, 150, 284, 310].map((size) => `Square${size}x${size}Logo.png`),
];
const windowsOnly = process.argv.includes("--windows");
if (!windowsOnly) writeBrandAssets();

const output = mkdtempSync(join(tmpdir(), "opendata-icons-"));
try {
  const icon = join(kit, "opendata-icone-1024.png");
  const manifest = join(output, "manifest.json");
  const background = join(output, "android-background.svg");
  writeFileSync(
    background,
    '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><rect width="128" height="128" fill="#081426"/></svg>',
  );
  writeFileSync(
    manifest,
    JSON.stringify({
      default: icon,
      bg_color: "#081426",
      android_bg: background,
      android_fg: icon,
      android_fg_scale: 64,
    }),
  );
  execFileSync(process.execPath, [cli, "icon", manifest, "--output", output], { stdio: "inherit" });
  const files = windowsOnly
    ? windows
    : [...windows, "icon.png", "32x32.png", "128x128.png", "128x128@2x.png", "icon.icns"];
  for (const name of files) copyFileSync(join(output, name), join(icons, name));
  if (!windowsOnly) {
    for (const name of files) copyFileSync(join(output, name), join(root, "mobile/icons", name));
    const mobileSource = join(root, "mobile/icons/source");
    for (const name of readdirSync(mobileSource).filter((name) => name.endsWith(".svg"))) {
      if (name === "openidea-android-background.svg") copyFileSync(background, join(mobileSource, name));
      else if (name === "openidea-android-foreground.svg" || name === "openidea-mobile.svg")
        copyFileSync(join(kit, "opendata-icone.svg"), join(mobileSource, name));
      else copyFileSync(join(source, name), join(mobileSource, name));
    }
    const ios = join(root, "mobile/gen/apple/Assets.xcassets/AppIcon.appiconset");
    for (const name of readdirSync(ios).filter((name) => name.endsWith(".png")))
      copyFileSync(join(output, "ios", name), join(ios, name));
    const android = join(root, "mobile/gen/android/app/src/main/res");
    for (const density of readdirSync(android).filter(
      (name) => name.startsWith("mipmap-") && name !== "mipmap-anydpi-v26",
    ))
      for (const name of readdirSync(join(android, density)).filter((name) => name.endsWith(".png")))
        copyFileSync(join(output, "android", density, name), join(android, density, name));
  }
} finally {
  rmSync(output, { recursive: true, force: true });
}
