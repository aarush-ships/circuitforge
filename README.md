# CircuitForge v2.0

Lightweight, Rust-first 3D circuit, PCB, and parametric enclosure IDE with real BYOK AI diff editing, JLCPCB/LCSC parts + `jlc-lint` PCBA rules, Three.js WebGL2 3D viewport, parsed RS-274X Gerber preview, ISO-10303-21 STEP export, and one-click fabricable JLCPCB ZIP export.

## Screenshots

| 3D PCB & Parametric Enclosure | RS-274X Gerber Preview |
| --- | --- |
| ![CircuitForge 3D workbench](./site/img/workbench-3d.png) | ![CircuitForge Gerber layer preview](./site/img/workbench-gerber.png) |

## Quick Start

```bash
npm --prefix packages/ui ci && npm --prefix packages/ui run build
cargo test --workspace
cargo run --release --bin cf-server
```

Then open **`http://127.0.0.1:47821`** in your browser. All UI assets and local `IBM Plex` webfonts are embedded into the `cf-server` binary.

Other targets:

- **VS Code**: install `circuitforge-vscode.vsix` and run `CircuitForge: Open Live 3D Circuit Preview`. Requires a trusted workspace; `serverPath` and `autoStartServer` are machine-scoped. Uses a single reusable panel with an extension-host API proxy (no wildcard `vscode-webview:` `frame-ancestors`).
- **Desktop / Android app** (Tauri v2, `apps/desktop`): invokes the Rust engine directly via native IPC (`compile_circuit`, `export_jlc`, `export_jlc_zip`, `export_step`, `search_parts`, `save_byok_key`, `delete_byok_key`, `ai_propose_diff`). `scripts/bundle-ui.mjs` copies strictly production assets (`index.html`, `app.js`, `tokens.css`, `fonts/`) into `apps/desktop/dist`.

## Architecture (v2.0)

- **`crates/cf-core`** — Stateful JSX-like Circuit IR lexer/parser (multi-line tags, comments, quoted special chars, finite positive validation, package-first dimensions, layer aliases, nets, DNP, mounting holes), spatial/electrical DRC (rotated AABB, courtyard overlap, copper shorts/clearance, via bounds, edge clearance, floating nets, wall-adjusted top+bottom enclosure cavity, integrated `jlc-lint` `E001–W004`), `gerber-types` RS-274X exporter (all copper/mask/paste/silkscreen layers, real footprint padstacks, dynamic apertures, `PTH.drl` + `NPTH.drl`, LCSC-grouped RFC-4180 formula-safe `BOM.csv` + `Quantity`, `CPL.csv` with catalog offset & bottom mirroring, `zip` archive), and SSRF/DNS-pinning/path-confinement security guards.
- **`crates/cf-parts`** — Offline-first JLCPCB/LCSC catalog separating **JLCPCB SMT Assembly Stock** from **LCSC Retail Stock**, plus full `jlc-lint` `E001–W004` PCBA rules engine, strict `^C\d{4,}$` validator, `normalize_package()`, case-sensitive R/C parsers, and Basic/Preferred drop-in swap suggestions.
- **`crates/cf-cad`** — Real ISO-10303-21 STEP B-Rep solid exporter (`truck-modeling` + `truck-stepio`, `Apache-2.0`) emitting the PCB slab and hollow parametric enclosure walls.
- **`crates/cf-ai`** — Live BYOK HTTPS AI client (`ureq` + `rustls`, `MIT OR Apache-2.0`) for OpenRouter, OpenAI, Anthropic, Gemini, and local Ollama with socket-level DNS IP pinning, hop-by-hop redirect revalidation, secret redaction, `Zeroizing<String>` keys, and zero hardcoded fallback diffs.
- **`crates/cf-api`** — Shared `serde_json` API layer for both `cf-server` and Tauri.
- **`crates/cf-server`** — Hardened `127.0.0.1` HTTP/1.1 loopback server (OS CSPRNG `getrandom` fail-closed CSRF token, constant-time compare, `Host`/`Origin` DNS-rebinding defense, strict `Content-Length`/`Transfer-Encoding` checks, 5s socket timeouts, bounded worker pool, strict CSP without `'unsafe-inline'` or wildcard `vscode-webview:`).
- **`packages/tokens` & `packages/ui`** — WCAG AA `>= 4.5:1` Obsidian Carbon / Archival Cream design system, bundled local `IBM Plex` webfonts, Three.js WebGL2 3D viewer (`three` + `three-mesh-bvh`), `@tracespace/parser` Gerber renderer + strict Excellon parser, `circuit-json` converter, LCS diff, Undo/Redo, New/Open/Save `.tsx`, and mobile Pointer Events + `safe-area-inset-*` + 44px touch targets.
- **`apps/desktop/android-overlay`** — Committed Android manifest (`allowBackup="false"`, `usesCleartextTraffic="false"`, explicit `exported`) and Gradle R8 hardening overlay applied in CI after `cargo tauri android init --ci`.

## Releases & Signing Status

Tagging `v*` runs SHA-pinned GitHub Actions jobs (`.github/workflows/release.yml`):

- **Android APK**: Signed (`arm64-v8a` + `armeabi-v7a`) with R8 enabled and guaranteed keystore cleanup via `trap EXIT`.
- **Windows installer**: Unsigned unless Azure Trusted Signing secrets (`AZURE_SIGNING_ENDPOINT`, etc.) are configured; SmartScreen may warn when unsigned.
- **macOS `.dmg`**: Split `aarch64-apple-darwin` (`macos-15`) and `x86_64-apple-darwin` (`macos-15-intel`) builds with `--locked`. Signed/notarized when Apple secrets are configured.
- **VS Code `.vsix`**: Packaged with pinned `@vscode/vsce@4.1.1` and `.vscodeignore`.

## Verification

See [docs/redteam-results.json](./docs/redteam-results.json) for automated test results generated directly from test execution (never hand-edited). Run `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`, `npm --prefix packages/ui test`, `node --test apps/vscode-ext/extension.test.js`, and `node --test apps/desktop/android-overlay/overlay.test.mjs`.
