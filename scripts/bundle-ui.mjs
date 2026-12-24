// Copies the static UI and its design tokens into apps/desktop/dist so the
// Tauri builds (Windows, macOS, Android) ship tokens.css next to index.html.
// cf-server embeds the same files at compile time, so both modes stay in sync.
import { cpSync, mkdirSync, rmSync, copyFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "apps", "desktop", "dist");

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync(join(root, "packages", "ui"), out, { recursive: true });
copyFileSync(join(root, "packages", "tokens", "tokens.css"), join(out, "tokens.css"));
console.log("CircuitForge UI bundled into " + out);
