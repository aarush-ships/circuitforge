// Copies ONLY the production runtime UI assets into apps/desktop/dist.
// Explicitly excludes internal plans (pl.md), source files, tests, and node_modules.
import { copyFileSync, cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const uiDir = join(root, "packages", "ui");
const out = join(root, "apps", "desktop", "dist");

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

copyFileSync(join(uiDir, "index.html"), join(out, "index.html"));
copyFileSync(join(uiDir, "app.js"), join(out, "app.js"));
copyFileSync(join(root, "packages", "tokens", "tokens.css"), join(out, "tokens.css"));

const iconSrc = join(root, "site", "icon.png");
if (existsSync(iconSrc)) {
  copyFileSync(iconSrc, join(out, "icon.png"));
}

const fontsSrc = join(uiDir, "fonts");
if (existsSync(fontsSrc)) {
  cpSync(fontsSrc, join(out, "fonts"), { recursive: true });
}
console.log("CircuitForge production UI bundled into " + out);
