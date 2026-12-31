# CircuitForge v2.0 — Technical Architecture Reference

This document details the architecture, coordinate systems, compiler pipeline, manufacturing export formats, CAD solid generation, and multi-target delivery of CircuitForge v2.0.

## System Overview

CircuitForge is a Rust-first, local-first hardware IDE (~8,300 LOC across 6 Rust crates, 1 Tauri v2 shell, 1 VS Code extension, and 1 esbuild-bundled browser workbench). The same `cf-api` JSON surface backs the embedded loopback HTTP server (`cf-server`, 3.8 MB fat-LTO release binary), the native Tauri v2 desktop/mobile app, and the VS Code extension preview proxy.

```mermaid
flowchart LR
    subgraph Frontends
        Browser["Browser UI\n(packages/ui)\nThree.js WebGL2 + @tracespace/parser"]
        VSCode["VS Code Extension\n(apps/vscode-ext)\nExtension-host API proxy"]
        Tauri["Tauri v2 Shell\n(Windows / macOS / Android)\nZero WebView keyring access"]
    end

    subgraph Transport
        HTTP["cf-server\n127.0.0.1:47821\nCSPRNG CSRF + Host/Origin/CSP"]
        IPC["Tauri IPC Commands\n(invoke_handler)"]
    end

    subgraph RustEngine["Shared Rust Engine (MIT / Apache-2.0)"]
        API["cf-api\nShared serde_json API"]
        Core["cf-core\nIR Parser · DRC · Gerber/Excellon/ZIP · Security"]
        Parts["cf-parts\nOffline JLCPCB/LCSC Catalog · jlc-lint E001–W004"]
        CAD["cf-cad\ntruck-modeling + truck-stepio\nISO-10303-21 STEP B-Rep"]
        AI["cf-ai\nureq + rustls · DNS-pinned BYOK HTTPS"]
    end

    Browser -->|HTTP/1.1 + x-cf-token| HTTP
    VSCode -->|proxied postMessage| HTTP
    Tauri -->|Native IPC| IPC
    HTTP --> API
    IPC --> API
    IPC --> AI
    API --> Core
    API --> Parts
    API --> CAD
    Core --> Parts
    AI --> Core
```

## Workspace & Package Layout

| Path | Role | Key Dependencies (License) |
| --- | --- | --- |
| `crates/cf-core` | Stateful JSX IR lexer/parser, spatial/electrical DRC, RS-274X Gerber & Excellon exporter, ZIP archiver, SSRF/DNS-pinning/path-confinement/SHA-256 guards | `url`, `serde`, `serde_json`, `gerber-types 0.7.0`, `zip 9.0.3` (`MIT` / `Apache-2.0`); dev: `gerber_parser 0.5.0` |
| `crates/cf-parts` | Offline JLCPCB/LCSC component catalog separating **JLC SMT Assembly Stock** from **LCSC Retail Stock**, `jlc-lint` `E001`–`W004`, `normalize_package()`, case-sensitive R/C parsers, Basic/Preferred swap engine | Zero external runtime crates |
| `crates/cf-cad` | Parametric ISO-10303-21 STEP B-Rep solid exporter (PCB slab + hollow 5-solid enclosure) | `truck-modeling 0.6.0`, `truck-stepio 0.3.0` (`Apache-2.0`) |
| `crates/cf-ai` | Live BYOK HTTPS client for OpenRouter, OpenAI, Anthropic, Google Gemini, and local Ollama with socket-level DNS IP pinning and secret redaction | `ureq 3.6.1`, `rustls`, `zeroize 1.9.2` (`MIT` / `Apache-2.0`) |
| `crates/cf-api` | Shared `serde_json` API contract returning identical bodies for `cf-server` and Tauri IPC | `cf-core`, `cf-parts`, `cf-cad`, `serde_json` |
| `crates/cf-server` | Loopback-only HTTP/1.1 server embedding all production UI assets & local `IBM Plex` `.woff2` fonts into a single 3.8 MB binary | `getrandom`, `serde`, `serde_json`, `zeroize`, `cf-api`, `cf-ai`, `cf-core` |
| `packages/tokens` | Obsidian Carbon (dark) and Archival Cream (light) CSS token system meeting WCAG AA `>= 4.5:1` | None (pure CSS) |
| `packages/ui` | WebGL2 3D PCB/enclosure viewer, parsed RS-274X/Excellon Gerber viewer, 2D PCB canvas, `circuit-json` converter, LCS diff, Undo/Redo, paginated parts, New/Open/Save `.tsx` | `three 0.188.0`, `three-mesh-bvh 0.10.1`, `circuit-json 0.0.575`, `@tracespace/parser 5.0.0-next.0`, `esbuild 0.28.2` (`MIT` / `ISC`) |
| `apps/desktop/src-tauri` | Tauri v2 shell (excluded from root Cargo workspace so desktop/GTK deps do not block `cargo test --workspace`) | `tauri 2`, `tauri-plugin-keyring-store 0.3.2`, `zeroize` |
| `apps/desktop/android-overlay` | Committed Android manifest (`allowBackup="false"`, `usesCleartextTraffic="false"`, explicit `exported`) and Gradle R8 hardening overlay | Node 22 built-ins |
| `apps/vscode-ext` | Trusted-workspace-only VS Code extension with single reusable webview panel, extension-host API proxy, and live editor sync | Node / VS Code API `^1.90.0` |
| `scripts/` | `bundle-ui.mjs` (allowlist bundler excluding `pl.md`/source/tests) and `run-redteam-report.mjs` (real test runner generating `docs/redteam-results.json`) | Node 22 built-ins |

## Coordinate Convention

All four representations share a single **bottom-left board origin** `(0, 0)` in millimetres:

- **IR / DRC / Gerber / Excellon / CPL**: `+X` right across board width `w`, `+Y` up across board height `h`.
- **STEP (`cf-cad`)**: `+X` right `[0, w]`, `+Y` up `[0, h]`, `+Z` thickness `[0, t]`. Hollow enclosure sits below/around the PCB starting at `z = -(clearance + wall)` with outer width `w + 2 * (clearance + wall)`, outer depth `h + 2 * (clearance + wall)`, floor thickness `wall`, and perimeter walls of height `height - wall`.
- **3D WebGL2 (`viewer3d.js`)**: Centered around `(w / 2, h / 2)` for ergonomic orbiting, mapping board `X -> +X`, board `Y -> -Z` (so looking from above preserves right-handed bottom-left orientation), and thickness `Z -> +Y`. Bottom-layer components (`layer="bottom"`) and `B.Cu` traces render beneath `y = 0`.
- **2D PCB & Gerber Viewers**: Canvas Y-axis is flipped relative to board height so `(0, 0)` renders at bottom-left, matching KiCad/JLCPCB output.

## Compilation & IR Pipeline (`cf-core::ir`)

`parse_circuit_tsx` runs a stateful lexer and recursive-descent-style tag parser rather than line splitting:

1. Strips `//`, `/* ... */`, and `{/* ... */}` comments cleanly while preserving line numbers.
2. Parses multi-line JSX tags, tabs/arbitrary whitespace, quoted strings containing `>`/`<`/`x=`, and nested `{ ... }` expressions (e.g., `size={[72, 48]}`).
3. Rejects unrecognized component tags, unknown attributes, duplicate attributes, unclosed tags, or mismatched closing tags with structured `ParseError { line, message }`.
4. Enforces `is_finite()` on every float; rejects extra elements in `size={[w, h]}` and non-positive `w`, `d`, `h`, `wall`, `drill`, `pad`, `width`, or `thickness` (bounds: `0 < thickness <= 10 mm`; `layers` in `{2, 4, 6}`).
5. Rejects empty component IDs and IDs containing commas (preventing BOM CSV ambiguity).
6. Normalizes layer aliases:
   - Components: `top`/`front`/`F.Cu` → `"top"`, `bottom`/`bot`/`back`/`B.Cu` → `"bottom"`.
   - Traces: `top`/`front`/`F.Cu` → `"F.Cu"`, `bottom`/`bot`/`back`/`B.Cu` → `"B.Cu"`, `In1.Cu`..`In4.Cu` preserved (and verified against `board.layers`).
7. Derives default `(width, depth, height)` package-first (e.g., `0402` vs `0805` vs `1206`), then part number, then kind.
8. Generates representative footprint pad geometry (`footprint_pads`) for copper, solder mask expansion (`+0.10 mm` total / `+0.05 mm` per side), solder paste (SMD only), and THT drills.

## Manufacturing Export Pipeline (`cf-core::export`)

- **RS-274X Gerbers**: Built via `gerber-types 0.7.0` with coordinate format `4:6` (`mm`, absolute, leading zero omission), `G04` layer headers, dark polarity, linear interpolation, and **dynamic deduplicated aperture tables (`D10..D999`)** computed from actual trace widths, pad rectangles, and via/silkscreen circles. Every emitted `.gbr` file is round-trip parsed by `gerber_parser 0.5.0` inside `crates/cf-core/tests/export_tests.rs`.
- **Excellon Drill Files**: `PTH.drl` (vias + any THT pads) and `NPTH.drl` (real `<MountingHole>` elements) emit `M48`, `;FILE_FORMAT=3:3`, `FMAT,2`, `METRIC,TZ`, dynamic sorted tool tables (`T1..Tn` grouped to `0.0001 mm`), `G90`, `G05`, fixed-width `X{:06}Y{:06}` integer coordinates, and `M30`.
- **BOM.csv**: Grouped **strictly by canonical uppercase LCSC** (preventing JLCPCB's duplicate-row untick bug / `jlc-lint` `W002`). Excludes `dnp={true}` components, adds `Quantity`, quotes every field per RFC-4180, and prefixes leading `=`, `+`, `-`, `@`, `\t`, or `\r` with `'` to neutralize spreadsheet formula injection.
- **CPL.csv**: Excludes `dnp={true}` components, computes `(comp.rot_deg + part.cpl_offset_deg).rem_euclid(360.0)` from `cf-parts` (e.g., `C2297` Emerald Green LED applies `+180.0°`), and applies JLCPCB bottom-side mirroring `(180.0 - rot).rem_euclid(360.0)` when `layer == "bottom"`.
- **ZIP Archive**: Deflate-compressed archive created via `zip 9.0.3` and served directly from `POST /api/export-jlc-zip` and Tauri command `export_jlc_zip`.

## Gerber Preview Architecture (`packages/ui/src/gerberRenderer.js`)

`@tracespace/parser@5.0.0-next.0` parses RS-274X Gerber ASTs completely (`coordinateFormat`, `units`, `loadPolarity`, `interpolateMode`, `toolDefinition`, `toolChange`, `graphic`, `done`) but stops after `T1C...` headers on Excellon drill bodies. Therefore `gerberRenderer.js`:

- Uses `@tracespace/parser` for all `.gbr` layers (`Edge.Cuts`, `F.Cu`, `B.Cu`, `F.Mask`, `B.Mask`, `F.Paste`, `B.Paste`, `F.Silkscreen`, `B.Silkscreen`).
- Uses a dedicated strict Excellon parser for `PTH.drl` and `NPTH.drl` (honoring `T<n>C<diam>`, `3:3` `METRIC,TZ` coordinates, and tool changes).

## Parametric STEP CAD (`crates/cf-cad`)

`export_step` constructs exact boundary-representation (B-Rep) solids via `truck-modeling::builder::tsweep` and serializes them with `truck-stepio` to ISO-10303-21 STEP (`MANIFOLD_SOLID_BREP`):

- Enclosure disabled: **1 solid** (PCB slab).
- Enclosure enabled: **6 solids** (1 PCB slab + 1 floor slab + 4 perimeter side walls honoring `wall_mm`, `clearance_mm`, and `height_mm`).

## Design System & Accessibility

- **Themes**: Obsidian Carbon (`#111214` / `#181a1d`) and Archival Cream (`#f5f3ee` / `#eceae2`), accented with matte Archive Moss and hairline borders.
- **Contrast**: Verified automatically in `packages/ui/src/core.test.mjs` to meet WCAG AA `>= 4.5:1` across both dark and light themes.
- **Fonts**: Bundled locally (`IBM Plex Sans` 400/500-700, `IBM Plex Mono` 400-700 under SIL OFL 1.1) with zero external CDN requests — compatible with `default-src 'self'; font-src 'self'`.
- **Mobile & Touch**: `viewport-fit=cover`, `env(safe-area-inset-*)` padding for Android 15 edge-to-edge, Pointer Events with `touch-action: none` (1-finger orbit, 2-finger pan + pinch zoom), docked non-overlapping mobile viewport toolbar, horizontally scrolling TSX editor, and `>= 44px` mobile touch targets.

## Strict Permissive License Firewall

Every runtime and build dependency was audited from the Cargo registry and `npm`:

- Only `MIT`, `Apache-2.0`, `ISC`, or `BSD` dependencies are allowed (with standard Cargo platform shim `r-efi` dual-licensed `MIT OR Apache-2.0 OR LGPL-2.1-or-later`).
- **Zero GPL-3.0 code** (`kelvin`, `PCBCraft`, `freerouting`) and **zero non-standard licensed code** (`lib_gerber_edit`) are merged into this repository.
- 213 Cargo registry crates and 36 npm packages verified with zero GPL/AGPL dependencies.
