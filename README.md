# CircuitForge

Lightweight, Rust-first 3D circuit, PCB, and parametric enclosure IDE with BYOK AI diff editing, JLCPCB/LCSC parts lookup, and one-click RS-274X Gerber/BOM/CPL export.

## Quick Start (Zero Dependencies, < 1 MB Binary)

```bash
cargo test --workspace
cargo run --release --bin cf-server
```

Then open **`http://127.0.0.1:47821`** in your browser. The UI is embedded in the `cf-server` binary, so it runs from any folder.

Other ways to run it:

- **VS Code**: install the `.vsix` from Releases and run `CircuitForge: Open Live 3D Circuit Preview`. It starts `cf-server` for you if `circuitforge.serverPath` points at the binary.
- **Desktop / Android app** (Tauri v2, `apps/desktop`): the app calls the Rust engine directly, so no server is needed. Build with `cd apps/desktop && cargo tauri build` (Windows/macOS) or `cargo tauri android build --apk --target aarch64 --target armv7` (Android). `scripts/bundle-ui.mjs` (Node 18+) runs automatically before each build to copy the UI and design tokens into `apps/desktop/dist`.

## Releases

Pushing a `v*` tag builds and attaches a **signed** Android APK (arm64 + armv7), the Windows installer, the macOS universal DMG and the VS Code `.vsix`. The APK is signed in CI with the `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD` and `ANDROID_KEY_ALIAS` repository secrets. The Windows installer is not code-signed yet, so SmartScreen may show a warning.

## What Is Inside

- **`crates/cf-core`** — Pure-Rust declarative Circuit IR parser, deterministic DRC/JLCDFM rules engine (annular-ring, trace width, bounds, duplicate RefDes, enclosure clearance, polarized CPL warnings), RS-274X Gerber + Excellon + BOM/CPL exporter, SSRF guard, and pure-Rust SHA-256 API key fingerprinter.
- **`crates/cf-parts`** — Offline-first JLCPCB & LCSC catalog explicitly separating **JLCPCB SMT Assembly Stock** from **LCSC Retail Stock**.
- **`crates/cf-api`** — Shared JSON API used by both `cf-server` and the Tauri app, so every frontend gets identical responses.
- **`crates/cf-server`** — Zero-dependency `127.0.0.1` loopback HTTP/1.1 workbench server with per-session CSRF token and strict CSP (`455 KB` release binary).
- **`packages/tokens` & `packages/ui`** — Anti-slop Obsidian Carbon / Archive Moss / Archival Cream UI with interactive 3D/2D/Gerber viewport, 60fps parametric enclosure sliders, green/red diff review, BYOK key vault, and a built-in 5-minute beginner guide.
- **`apps/desktop`** — Tauri v2 shell for Windows `.exe`, macOS universal `.dmg`, and Android `.apk` with OS keyring storage (`tauri-plugin-keyring-store`).
- **`apps/vscode-ext`** — Split-pane VS Code Custom Editor Webview extension.
- **`.github/workflows/release.yml`** — Automated PR checks + tag-triggered EXE, DMG, VSIX, and APK builds.

See `pl.md` for the full beginner guide, verified architecture decisions, color tokens, and 5-layer 15-agent red-team plan.
