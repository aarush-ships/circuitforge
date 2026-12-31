# CircuitForge v2.0

**Write a circuit as code, inspect the PCB and hollow parametric enclosure in WebGL2 3D, check it against JLCPCB & `jlc-lint` PCBA rules, and export fabricable Gerbers, Excellon drills, BOM, CPL, ZIP, and ISO-10303-21 STEP solids in one click.**

CircuitForge is a lightweight, Rust-first, local-first circuit, PCB, and enclosure IDE (`MIT` license, ~8,300 LOC, **3.8 MB** fat-LTO `cf-server` release binary with embedded UI & local `IBM Plex` webfonts). It runs identically in any browser, inside VS Code (trusted workspaces), and as a Tauri v2 desktop/Android app — with **zero** GPL dependencies, **zero** mocked AI fallbacks, and **16/16** automated verification checks regenerated from real test execution.

[![License: MIT](https://img.shields.io/badge/license-MIT-3e5243.svg)](./LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-3e5243.svg)](./Cargo.toml)
[![Verification](https://img.shields.io/badge/audit-16%2F16%20passing-3e5243.svg)](./docs/redteam-results.json)
[![Live Site](https://img.shields.io/badge/docs-GitHub%20Pages-3e5243.svg)](https://aarush-ships.github.io/circuitforge/)

---

## Live Screenshots (v2.0)

Captured directly from the release `cf-server` binary using headless Chrome + SwiftShader WebGL2 with **0 console errors**, **0 404s**, **0 page errors**, and all local `IBM Plex` webfonts loaded.

### Desktop Workbench

| 3D PCB & Parametric Enclosure (Dark) | 3D Component Picking & Inspection HUD |
| --- | --- |
| ![CircuitForge 3D WebGL2 workbench in Obsidian Carbon dark theme](./site/img/workbench-3d.png) | ![CircuitForge 3D BVH component picking HUD showing ESP32-S3 metadata](./site/img/workbench-3d-selected.png) |
| *Demand-driven Three.js WebGL2 PBR PCB with procedural silkscreen textures, brushed ESP32 RF shield + gold antenna bars, USB-C shell, metallic-cap passives, glowing emerald LED, camera presets (`Iso`/`Top`/`Bot`/`Fit`), and visible `Board Checks`.* | *Tap or click any 3D part (`three-mesh-bvh` raycast) to highlight it and jump straight to its TSX source line.* |

| 3D PCB & Parametric Enclosure (Light) | 2D PCB Layout (Pan & Pinch-Zoom) |
| --- | --- |
| ![CircuitForge 3D WebGL2 workbench in Archival Cream light theme](./site/img/workbench-3d-light.png) | ![CircuitForge 2D PCB layout view](./site/img/workbench-2d.png) |
| *Archival Cream high-contrast light theme (`WCAG AA >= 4.5:1`, persisted across restarts) with subtle studio grid and dark-moss controls.* | *Consistent bottom-left `(0, 0)` origin axes, interactive drag pan & pinch/wheel zoom, silkscreen designators, traces, pads, vias, and mounting holes.* |

| Parsed RS-274X Gerber & Excellon Preview | JLCPCB Manufacturing Export Modal |
| --- | --- |
| ![CircuitForge parsed RS-274X Gerber and Excellon preview](./site/img/workbench-gerber.png) | ![CircuitForge JLCPCB manufacturing bundle export modal](./site/img/workbench-export.png) |
| *LRU-cached `@tracespace/parser` RS-274X rendering + strict Excellon parser with single-row toggles for all 11 layers and interactive pan/pinch-zoom.* | *One-click export modal displaying all 13 generated files, live `Quantity`-grouped BOM and offset-adjusted CPL previews, double-tap guards, and `Download ZIP`.* |

### Mobile & Android Landscape UI (`320px`–`412px` Zero Header Overflow)

| Mobile 3D Viewport (`390×844`) | Mobile Code Editor Tab (`390×844`) |
| --- | --- |
| <img src="./site/img/workbench-mobile.png" alt="CircuitForge mobile 3D viewport with compact 90px header and docked toolbar" width="300"> | <img src="./site/img/workbench-mobile-code.png" alt="CircuitForge mobile Code editor tab" width="300"> |
| *Compact `90px` 2-row header (zero overflow down to **`320px`**), docked `Front / Back / Enc / Iso / Top / Bot / Fit` bar, smooth damped Pointer Events, and `WindowInsetsCompat` cutout/nav/IME padding.* | *Dedicated mobile `Code` tab with `New / Open / Save / Undo / Redo` toolbar and horizontally scrolling TSX editor.* |

![CircuitForge Android phone landscape side-by-side 3D layout](./site/img/workbench-landscape.png)
*Phone landscape (`844×390`, `44px` single-row header): automatic side-by-side WebGL2 3D viewport + AI Copilot/Parts inspector.*

---

## Table of Contents

- [Quick Start](#quick-start)
- [Workspace & Architecture](#workspace--architecture)
- [Declarative Circuit IR Reference](#declarative-circuit-ir-reference)
- [DRC & `jlc-lint` PCBA Rules (`E001`–`W004`)](#drc--jlc-lint-pcba-rules-e001w004)
- [JLCPCB Manufacturing Export Matrix](#jlcpcb-manufacturing-export-matrix)
- [Parametric STEP B-Rep CAD Export (`cf-cad`)](#parametric-step-b-rep-cad-export-cf-cad)
- [Live BYOK AI Client (`cf-ai`)](#live-byok-ai-client-cf-ai)
- [HTTP API & Tauri IPC Reference](#http-api--tauri-ipc-reference)
- [Security Architecture](#security-architecture)
- [Releases, CI/CD & Signing Status](#releases-cicd--signing-status)
- [Strict License Firewall](#strict-license-firewall)
- [Verification & Automated Audit](#verification--automated-audit)
- [Remediation Scorecard (`CF-01`–`CF-31` & `CF-CAD-01`)](#remediation-scorecard-cf-01cf-31--cf-cad-01)
- [Documentation Index](#documentation-index)

---

## Quick Start

### 1. Local Browser Server (`cf-server`)

Requires **Rust 1.88+** and **Node.js 22+**.

```bash
git clone https://github.com/aarush-ships/circuitforge.git
cd circuitforge
npm --prefix packages/ui ci && npm --prefix packages/ui run build
cargo test --workspace
cargo run --release --bin cf-server
```

Open **`http://127.0.0.1:47821`** in your browser. All HTML, JS, CSS, icon, and `IBM Plex` `.woff2` font assets are compiled directly into the single `target/release/cf-server` binary (**3.8 MB**). Set `CF_PORT` (integer `1..=65535`) to bind a different loopback port.

### 2. VS Code Extension (`apps/vscode-ext`)

Install `circuitforge-vscode.vsix` (packaged with pinned `@vscode/vsce@4.1.1`) and run **`CircuitForge: Open Live 3D Circuit Preview`**.

- **Trusted workspaces only** (`capabilities.untrustedWorkspaces.supported: false`).
- `circuitforge.serverPath` and `circuitforge.autoStartServer` are `"scope": "machine"` so repository settings cannot execute arbitrary commands.
- `circuitforge.port` is validated to integer `1..=65535`.
- Reuses a single webview panel, verifies `GET /api/health` returns JSON `status === "ok"`, tracks port per child process, cleans up on `deactivate()`, and proxies API calls through the extension host (no wildcard `vscode-webview:` `frame-ancestors`).
- Live-syncs edits via `onDidChangeTextDocument` and `onDidSaveTextDocument`.

### 3. Desktop & Android App (Tauri v2, `apps/desktop`)

```bash
npm --prefix packages/ui ci && npm --prefix packages/ui run build
node scripts/bundle-ui.mjs
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Invokes the Rust engine directly via native IPC (`compile_circuit`, `export_jlc`, `export_jlc_zip`, `export_step`, `search_parts`, `save_byok_key`, `delete_byok_key`, `ai_propose_diff`). `scripts/bundle-ui.mjs` allowlists strictly production assets (`index.html`, `app.js`, `tokens.css`, `fonts/`) into `apps/desktop/dist` (excluding internal docs, `pl.md`, `src/`, tests, and `node_modules/`).

---

## Workspace & Architecture

See [docs/architecture.md](./docs/architecture.md) for the full Mermaid system diagram, coordinate convention, and rendering pipeline.

| Crate / Package | Responsibility | Key Tech |
| --- | --- | --- |
| [`crates/cf-core`](./crates/cf-core) | Stateful JSX IR lexer/parser, spatial/electrical DRC, RS-274X Gerber & Excellon exporter, ZIP builder, SSRF/DNS-pinning/path/SHA-256 guards | `url`, `gerber-types 0.7.0`, `zip 9.0.3`, dev `gerber_parser 0.5.0` |
| [`crates/cf-parts`](./crates/cf-parts) | Offline JLCPCB/LCSC catalog separating **JLC SMT Stock** from **LCSC Retail Stock**, `jlc-lint` `E001`–`W004`, `normalize_package()`, case-sensitive R/C parsers, Basic/Preferred swap suggestions | Pure Rust (zero runtime deps) |
| [`crates/cf-cad`](./crates/cf-cad) | Real ISO-10303-21 STEP B-Rep solid exporter (PCB slab + hollow 5-solid enclosure) | `truck-modeling 0.6.0`, `truck-stepio 0.3.0` (`Apache-2.0`) |
| [`crates/cf-ai`](./crates/cf-ai) | Live BYOK HTTPS client (OpenRouter, OpenAI, Anthropic, Gemini, local Ollama) with socket-level DNS IP pinning, redirect revalidation, secret redaction, and `Zeroizing<String>` keys | `ureq 3.6.1`, `rustls`, `zeroize 1.9.2` |
| [`crates/cf-api`](./crates/cf-api) | Shared `serde_json` response layer powering both `cf-server` and Tauri IPC identically | `serde_json`, `cf-core`, `cf-parts`, `cf-cad` |
| [`crates/cf-server`](./crates/cf-server) | Hardened `127.0.0.1` HTTP/1.1 loopback server (CSPRNG CSRF, strict `Host`/`Origin`/CSP, 16-thread bounded pool, 5s timeouts, 2 MB cap) | `getrandom`, `serde_json`, `zeroize` |
| [`packages/tokens`](./packages/tokens) | Obsidian Carbon (dark) & Archival Cream (light) CSS tokens verified to WCAG AA `>= 4.5:1` | Pure CSS |
| [`packages/ui`](./packages/ui) | Three.js WebGL2 3D viewer, `@tracespace/parser` Gerber + strict Excellon viewer, 2D PCB view, `circuit-json` converter, LCS diff, Undo/Redo, paginated parts, New/Open/Save `.tsx` | `three 0.188.0`, `three-mesh-bvh 0.10.1`, `circuit-json 0.0.575`, `@tracespace/parser`, `esbuild 0.28.2` |
| [`apps/desktop/src-tauri`](./apps/desktop/src-tauri) | Tauri v2 desktop & mobile wrapper with deny-by-default WebView capabilities (`core:default` only) | `tauri 2`, `tauri-plugin-keyring-store 0.3.2` |
| [`apps/desktop/android-overlay`](./apps/desktop/android-overlay) | Committed Android manifest (`allowBackup="false"`, `usesCleartextTraffic="false"`, explicit `exported`) & Gradle R8 minify/shrink overlay | Node 22 built-ins |
| [`apps/vscode-ext`](./apps/vscode-ext) | Trusted-workspace VS Code preview extension with single reusable panel & API proxy | VS Code API `^1.90.0` |

---

## Declarative Circuit IR Reference

`cf-core::ir::parse_circuit_tsx` uses a stateful lexer/parser that supports multi-line JSX tags, tabs/arbitrary whitespace, `//` / `/* ... */` / `{/* ... */}` comments, quoted strings containing `><` or `x=`, and nested `{...}` expressions. Unknown tags, unknown/duplicate attributes, non-finite floats, extra `size` array elements, commas in component `id`, and non-positive dimensions return structured line-numbered `ParseError` diagnostics — **zero silent drops**.

```tsx
import { Board, IC, Connector, Resistor, Capacitor, LED, Trace, Via, MountingHole } from "@circuitforge/core"

export default function PowerSupply() {
  return (
    <Board size={[72, 48]} layers={2} enclosure="frosted" thickness={1.6}>
      <Enclosure wall={2.0} clearance={1.5} height={14.0} />
      <MountingHole x={4} y={4} drill={3.2} />
      <Connector id="J1" type="USB-C" lcsc="C2765186" package="USB-C-16P" x={5} y={24} rot={90} />
      <IC id="U1" part="ESP32-S3-WROOM-1" lcsc="C2913202" package="ESP32-S3" x={52} y={24} />
      <Resistor id="R1" value="5.1k" lcsc="C27834" package="0805" x={16} y={32} rot={90} />
      <LED id="D1" value="Green" lcsc="C2297" package="0805" x={33} y={14} cplVerified="false" />
      <Trace net="VBUS" x1={9.5} y1={24} x2={18.5} y2={24} width={0.4} layer="F.Cu" />
      <Via net="GND" x={28} y={32} drill={0.3} pad={0.6} />
    </Board>
  );
}
```

### Supported Tags & Attributes

| Tag | Allowed Attributes | Validation / Notes |
| --- | --- | --- |
| `<Board>` | `size`, `layers`, `thickness`, `enclosure`, `mask` | `size={[w, h]}` strictly 2 positive finite mm values; `layers` ∈ `{2, 4, 6}`; `0 < thickness <= 10 mm`; `enclosure="none"`/`"false"` disables shell. |
| `<Enclosure>` | `enabled`, `wall`, `clearance`, `height`, `style` | `wall > 0`, `clearance >= 0`, `height > 0`. |
| `<MountingHole>` | `x`, `y`, `drill`, `pad` | Emitted into `NPTH.drl` and rendered with copper ring + dark bore; `drill > 0`, `pad >= 0`. |
| `<IC>`, `<Connector>`, `<Header>`, `<Resistor>`, `<Capacitor>`, `<LED>` | `id`, `part`, `type`, `value`, `lcsc`, `package`, `x`, `y`, `rot`, `layer`, `w`, `d`, `h`, `cplVerified`, `dnp`, `nets` | `id` required (non-empty, no commas); defaults keyed off **package first**, then part, then kind; `cplVerified` defaults to `false`; `dnp={true}` omits from BOM/CPL and Economic PCBA checks. |
| `<Trace>` | `net`, `x1`, `y1`, `x2`, `y2`, `width`, `layer` | `width > 0`; `layer` normalized and checked against `board.layers`. |
| `<Via>` | `net`, `x`, `y`, `drill`, `pad` | Emitted to all copper layers + `PTH.drl`; `drill > 0`, `pad > 0`. |

### Layer Aliases

- **Component `layer`**: `top` / `front` / `F.Cu` → `top`; `bottom` / `bot` / `back` / `B.Cu` → `bottom`.
- **Trace `layer`**: `top` / `front` / `F.Cu` → `F.Cu`; `bottom` / `bot` / `back` / `B.Cu` → `B.Cu`; `In1.Cu`..`In4.Cu` preserved (4-layer allows `In1.Cu`/`In2.Cu`; 6-layer allows `In1.Cu`–`In4.Cu`).

---

## DRC & `jlc-lint` PCBA Rules (`E001`–`W004`)

### Spatial, Electrical & Mechanical DRC (`crates/cf-core/src/drc.rs`)

| Code | Severity | Threshold / Rule |
| --- | --- | --- |
| `DRC-DUP-ID` | Error | Duplicate component designator. |
| `DRC-OUT-OF-BOUNDS` | Error | Rotated AABB `((w*\|cos θ\| + d*\|sin θ\|)/2, (w*\|sin θ\| + d*\|cos θ\|)/2)` extends outside board (connectors get `2.5 mm` overhang allowance). |
| `DRC-OVERLAP` | Error | Same-layer component rotated courtyard bounding boxes intersect. |
| `DRC-LAYER-COUNT` | Error | Trace references `In1..In4.Cu` absent from board's `layers` stackup. |
| `JLC-TRACE-WIDTH` | Error | Trace width `< 0.127 mm` (5 mil JLCPCB minimum). |
| `DRC-TRACE-BOUNDS` | Error | Trace copper extends outside board outline. |
| `JLC-EDGE-CLEARANCE` | Error | Trace or via copper `< 0.30 mm` from board edge. |
| `DRC-SHORT` | Error | Same-layer traces on different nets intersect or overlap (`dist < (w1 + w2) / 2`). |
| `JLC-CLEARANCE` | Error | Same-layer copper spacing `< 0.127 mm` (5 mil). |
| `JLC-VIA-DRILL` | Error | Via drill `< 0.30 mm`. |
| `JLC-ANNULAR-RING` | Error | `(pad - drill) / 2 < 0.125 mm`. |
| `DRC-VIA-BOUNDS` | Error | Via pad extends outside board outline. |
| `CAD-ENC-CLEARANCE` | Error | Enclosure clearance `< 0.50 mm`. |
| `CAD-ENC-HEIGHT` | Error | Inner cavity `(height - 2 * wall)` `< thickness + max_top_h + max_bot_h + 1.0 mm`. |
| `DRC-FLOATING-NET` | Warning | Declared net (excluding `GND`/`NC`) appears on only 1 node. |
| `JLC-CPL-VERIFY` | Warning | Polarized non-DNP part (`IC`, `Connector`, `LED`, `USB`, `DIODE`, `QFN`, `SOT-23`, `ESP32`) with `cplVerified="false"`. |
| `JLC-LCSC-MISSING` | Warning | Active non-DNP part fails strict `^C\d{4,}$` LCSC validation. |

### Integrated `jlc-lint` PCBA Economics & Assembly Rules (`crates/cf-parts`)

Ported directly from `aarush-ships/jlc-lint`:

| Code | Severity | Rule & Cost Impact |
| --- | --- | --- |
| `E001` | Error | `standard_only` part, `0201`, `01005`, or `BGA` forces Standard PCBA (`$8.00 → $25.00`, **+$17.00** setup). |
| `E002` | Error | Active (non-DNP) SMD components on both `top` and `bottom` disqualify Economic PCBA (**+$17.00** setup). |
| `E003` | Error | `> 300` unique active BOM lines exceed Economic PCBA limit (**+$17.00** setup). |
| `W001` | Warning | `Extended` feeder part adds **+$3.00** per unique LCSC; suggests drop-in `Basic`/`Preferred` R/C swaps (normalized package, `jlc_smt_stock > 1000`, `1e-3` value tolerance, case-sensitive `m` vs `M`/`meg` & `4k7` parsing). |
| `W002` | Warning | Duplicate LCSC split across multiple BOM rows (triggers JLCPCB untick bug). |
| `W003` | Warning | `jlc_smt_stock == 0` (out of stock) or `< 100` (low stock). |
| `W004` | Warning | Missing or invalid LCSC ID (`^C\d{4,}$`) on active non-DNP component. |

---

## JLCPCB Manufacturing Export Matrix

All files are generated deterministically by `cf-core::export::generate_jlc_export` and zipped via `generate_jlc_zip`:

| File | Format | Contents & Guarantees |
| --- | --- | --- |
| `Edge.Cuts.gbr` | RS-274X (`4:6`, mm) | Closed rectangular PCB outline (`0.15 mm` aperture). |
| `F.Cu.gbr`, `B.Cu.gbr` | RS-274X (`4:6`, mm) | Real rotated SMD/THT component pads, copper traces, and via pads; dynamic deduplicated `D10..D999` apertures. |
| `In1.Cu.gbr`..`In4.Cu.gbr` | RS-274X (`4:6`, mm) | Emitted automatically when `layers >= 4` (`In1`/`In2`) or `layers == 6` (`In3`/`In4`). |
| `F.Mask.gbr`, `B.Mask.gbr` | RS-274X (`4:6`, mm) | Solder mask openings expanded `+0.10 mm` (`+0.05 mm` per side) around every pad. |
| `F.Paste.gbr`, `B.Paste.gbr` | RS-274X (`4:6`, mm) | Stencil paste openings for SMD pads only (never THT). |
| `F.Silkscreen.gbr`, `B.Silkscreen.gbr` | RS-274X (`4:6`, mm) | Rotated component courtyard outlines (`0.12 mm`) and Pin-1 dots (`0.35 mm`). |
| `PTH.drl` | Excellon (`3:3`, `FMAT,2`, `METRIC,TZ`) | Dynamic sorted tool table (`T1..Tn`) for vias and any THT pad drills. |
| `NPTH.drl` | Excellon (`3:3`, `FMAT,2`, `METRIC,TZ`) | Dynamic sorted tool table for `<MountingHole>` drills. |
| `BOM.csv` | RFC-4180 CSV | `Comment,Designator,Footprint,Quantity,LCSC Part #`; grouped strictly by uppercase LCSC; DNP excluded; formula-injection neutralized (`=`, `+`, `-`, `@`, `\t`, `\r` prefixed with `'`). |
| `CPL.csv` | RFC-4180 CSV | `Designator,Mid X,Mid Y,Layer,Rotation`; applies catalog `cpl_offset_deg` (e.g. `C2297` `+180°`) and JLCPCB bottom-side mirroring `(180 - rot) mod 360`; DNP excluded. |

Every `.gbr` output is round-trip parsed and verified with `gerber_parser 0.5.0` in `crates/cf-core/tests/export_tests.rs`.

---

## Parametric STEP B-Rep CAD Export (`cf-cad`)

Clicking **Export STEP** (or calling `POST /api/export-step` / Tauri `export_step`) builds real ISO-10303-21 STEP B-Rep solids using `truck-modeling 0.6.0` + `truck-stepio 0.3.0` (`Apache-2.0`):

- **PCB only** (`enclosure="none"` or `enabled={false}`): 1 `MANIFOLD_SOLID_BREP` slab matching `[width_mm, height_mm, thickness_mm]`.
- **PCB + enclosure**: 6 `MANIFOLD_SOLID_BREP` solids (PCB slab + floor slab + 4 perimeter side walls honoring `wall_mm`, `clearance_mm`, and `height_mm`).

---

## Live BYOK AI Client (`cf-ai`)

There are **zero** hardcoded mock diffs anywhere in v2.0. Without a key, the UI states clearly: `No AI key set (no LLM calls made)`.

| Provider | Allowlisted Host (Tauri Keyring) | Default Model | Notes |
| --- | --- | --- | --- |
| OpenRouter | `openrouter.ai` | `google/gemini-2.5-flash` | Keyring account `byok.openrouter.ai` |
| OpenAI | `api.openai.com` | `gpt-4o-mini` | Keyring account `byok.api.openai.com` |
| Anthropic | `api.anthropic.com` | `claude-3-5-sonnet-latest` | Keyring account `byok.api.anthropic.com` |
| Google Gemini | `generativelanguage.googleapis.com` | `gemini-2.5-flash` | Keyring account `byok.generativelanguage.googleapis.com` |
| Local Ollama | Loopback (`allow_local_ollama=true`) | `qwen2.5-coder:7b` | Opt-in `http://127.0.0.1:11434/v1` / `localhost` |

In `cf-server`, keys live strictly in RAM (`Zeroizing<String>`) for the current session only and can be cleared via `POST /api/ai/clear-key`. In Tauri desktop/Android, keys are stored strictly in the OS keyring via audited Rust commands (never exposed to WebView). All outbound calls pin resolved IPs at the socket layer, enforce `max_redirects(0)` with 3-hop manual revalidation, apply 8s connect / 30s global timeouts, cap responses at 1 MB, and redact API keys from errors.

---

## HTTP API & Tauri IPC Reference

### `cf-server` HTTP/1.1 Endpoints (`127.0.0.1:47821`)

All mutating `POST` routes enforce `Host: 127.0.0.1:<port>`, `Origin` / `Sec-Fetch-Site` checks, and constant-time `x-cf-token` CSRF validation.

| Method & Route | Auth | Description |
| --- | --- | --- |
| `GET /`, `/index.html`, `/tokens.css`, `/app.js`, `/fonts/*`, `/icon.png`, `/favicon.ico` | Host | Embedded UI assets (HTML injects session CSPRNG CSRF token). |
| `GET /api/health` | Host | Returns `{"status":"ok","bind":"127.0.0.1","port":<u16>}` (no key fingerprint). |
| `GET /api/parts?q=<query>&basic=<0\|1>` | Host | Searches offline catalog (separates `jlcSmtStock` vs `lcscRetailStock`). |
| `POST /api/compile` | Host + Origin + CSRF | Parses TSX, runs DRC + `jlc-lint`, returns scene JSON + diagnostics. |
| `POST /api/export-jlc` | Host + Origin + CSRF | Returns JSON bundle of all Gerber, Excellon, BOM, and CPL strings. |
| `POST /api/export-jlc-zip` | Host + Origin + CSRF | Returns downloadable `application/zip` JLCPCB archive. |
| `POST /api/export-step` | Host + Origin + CSRF | Returns downloadable `application/step` ISO-10303-21 CAD file. |
| `POST /api/ai/verify-key` | Host + Origin + CSRF | Validates SSRF policy, verifies key live against provider, stores in session RAM. |
| `POST /api/ai/clear-key` | Host + Origin + CSRF | Drops session AI key immediately. |
| `POST /api/ai/propose-diff` | Host + Origin + CSRF | Requests live proposed TSX diff from configured provider (never mocked). |

### Tauri v2 IPC Commands (`apps/desktop/src-tauri/src/lib.rs`)

`compile_circuit`, `export_jlc`, `export_jlc_zip`, `export_step`, `search_parts`, `save_byok_key(base_url, api_key, allow_local_ollama)`, `delete_byok_key(base_url, allow_local_ollama)`, `ai_propose_diff(base_url, model, code, prompt, drc_summary, allow_local_ollama)`.

---

## Security Architecture

Full threat model, CIDR tables, and controls are documented in [docs/security.md](./docs/security.md):

- **SSRF & DNS pinning**: `url::Url` + `std::net::IpAddr`, unmaps IPv4-mapped/compatible IPv6, rejects decimal/octal/hex/short IPv4, trailing dots, `\`, `?`, `#`, private/CGNAT/metadata CIDRs, and `.internal` hosts; pins resolved IP per socket; revalidates up to 3 redirects and blocks HTTPS downgrade.
- **HTTP hardening**: `serde_json`, rejects `Transfer-Encoding`/duplicate/non-numeric/overflowing `Content-Length` (2 MB cap), 5s socket timeouts, 16-thread bounded worker pool (64 queue, 503 on saturation).
- **Crypto**: `getrandom::fill` fail-closed 256-bit CSRF token, `constant_time_eq`, pure-Rust FIPS 180-4 SHA-256 fingerprints (`as_chunks::<64>()`), `Zeroizing<String>`.
- **CSP**: Zero `'unsafe-inline'`, local `'self'` fonts, `base-uri 'none'`, `frame-ancestors 'none'` (Tauri) / `'self'` (server).
- **Path confinement**: `canonicalize()` + root `starts_with()`, rejects symlink escapes, `\`, null/control chars, and Windows reserved names (`CON`..`LPT9`).
- **Tauri & Android**: `tauri-plugin-store` removed; WebView capability limited to `core:default`; Android manifest enforces `allowBackup="false"`, `usesCleartextTraffic="false"`, explicit `exported`, and Gradle R8 minify/shrink.

---

## Releases, CI/CD & Signing Status

Workflows in [`.github/workflows/release.yml`](./.github/workflows/release.yml) and [`.github/workflows/pages.yml`](./.github/workflows/pages.yml) enforce `permissions: contents: read` at the top level (scoping `contents: write` strictly to release upload jobs), pin **every** GitHub Action to full verified commit SHAs, and pin `@vscode/vsce@4.1.1`.

| Target | CI Job | Signing / Status |
| --- | --- | --- |
| PR & Push CI (Rust + UI + VS Code + Android overlay) | `check-rust-and-ui` | `fmt`, `clippy --locked -D warnings`, `cargo test --locked`, `npm test`, `bundle-ui.mjs` (`! -f pl.md`), release `cf-server` build |
| PR & Push CI (Tauri desktop) | `check-tauri` | `cargo check`, `clippy -D warnings`, `cargo test` on Linux WebKitGTK runner |
| Android APK (`arm64-v8a` + `armeabi-v7a`) | `build-android` | `--locked`, `android-overlay` R8 hardening, signed APK, `trap EXIT` keystore cleanup |
| Windows Installer (`.exe`) | `build-desktop` (`windows-latest`) | `--locked`; unsigned unless Azure Trusted Signing secrets (`AZURE_SIGNING_ENDPOINT`, etc.) are configured (SmartScreen may warn) |
| macOS `.dmg` | `build-desktop` (`macos-15` + `macos-15-intel`) | Split `aarch64-apple-darwin` & `x86_64-apple-darwin` with `--locked`; signed/notarized when Apple secrets are configured |
| VS Code `.vsix` | `build-vscode` | Packaged with pinned `@vscode/vsce@4.1.1` and `.vscodeignore` |
| GitHub Pages (`site/`) | `pages.yml` | Publishes live v2.0 documentation & screenshots to `https://aarush-ships.github.io/circuitforge/` |

---

## Strict License Firewall

- Only `MIT`, `Apache-2.0`, `ISC`, and `BSD` dependencies are permitted (audited across **213** Cargo registry crates and **36** npm packages; only `r-efi` carries `MIT OR Apache-2.0 OR LGPL-2.1-or-later`).
- **Zero GPL-3.0 code** (`kelvin`, `PCBCraft`, `freerouting`) and **zero non-standard licensed code** (`lib_gerber_edit`) are merged into CircuitForge.
- Local `IBM Plex` `.woff2` fonts are bundled under SIL OFL 1.1 (`packages/ui/fonts/LICENSE.txt`).

---

## Verification & Automated Audit

[`docs/redteam-results.json`](./docs/redteam-results.json) is generated **strictly from real command execution** by running:

```bash
node scripts/run-redteam-report.mjs --with-tauri
```

It never contains hand-edited passes. Current automated coverage spans **16 verification checks**:

1. `cargo clippy --workspace --all-targets -- -D warnings`
2. `cf-core::security_tests` (SSRF IPv4/IPv6/mapped-v4/alt-IPv4, DNS pinning, redirect downgrade, path confinement, Windows device names, keyring allowlist)
3. `cf-core::parser_tests` (multi-line JSX, comments, quoted special chars, `NaN`/non-positive rejection, package-first dims, layer aliases)
4. `cf-core::drc_tests` (rotated AABB, overlap, shorts, clearance, via bounds, edge clearance, cavity height, LCSC)
5. `cf-core::export_tests` (round-trip `gerber_parser 0.5`, dynamic apertures, `PTH.drl`/`NPTH.drl`, `C2297` CPL offset & bottom mirror, CSV formula injection, ZIP archive)
6. `cf-parts` (`jlc-lint` `E001`–`W004`, `^C\d{4,}$`, case-sensitive R/C parsers, Basic/Preferred swaps)
7. `cf-cad` (ISO-10303-21 STEP B-Rep solids: 6 solids with enclosure, 1 without)
8. `cf-ai` (live HTTP/redirect block, 401 secret redaction, provider parsing)
9. `cf-api` (shared JSON compilation, export, ZIP, STEP, and key validation)
10. `cf-server::server_security` (`Host`, `Origin`, CSRF, `Transfer-Encoding`, duplicate/overflowing `Content-Length`, CSP, `/api/health`, ZIP/STEP routes)
11. `npm --prefix packages/ui run build` (esbuild Three.js WebGL2 + `@tracespace/parser` + `circuit-json`)
12. `npm --prefix packages/ui test` (LCS diff, JSX escape, `circuit-json`, Gerber + Excellon parser, WCAG AA `>= 4.5:1` contrast)
13. `node --test apps/vscode-ext/extension.test.js` (security, lifecycle, single panel, proxy, live sync)
14. `node --test apps/desktop/android-overlay/overlay.test.mjs` (manifest + Gradle R8 hardening)
15. `cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml -- -D warnings`
16. `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml`

---

## Remediation Scorecard (`CF-01`–`CF-31` & `CF-CAD-01`)

Remediated incrementally from base commit `0295e90` across Phases P0 (`78d9c22`) → P1 (`a6af3ce`) → P2 (`669015a`) → P3 (`036a2a9`) → P4 (`60d7ee1`, `d177720` + final polish & docs).

| ID | Summary | Status | Evidence / Commit |
| --- | --- | --- | --- |
| `CF-01` | Fabricable RS-274X Gerbers with real footprint padstacks & dynamic apertures | **FIXED** | `a6af3ce`, `669015a`, `export_tests` |
| `CF-02` | Dynamic Excellon `PTH.drl`/`NPTH.drl` tool tables (`3:3`, `FMAT,2`, `METRIC,TZ`) | **FIXED** | `a6af3ce`, `export_tests` |
| `CF-03` | Catalog CPL offset (`C2297` = 180°), bottom mirror, stop auto `cplVerified="true"` | **FIXED** | `a6af3ce`, `669015a`, `export_tests` |
| `CF-04` | Rotated AABB, shorts/clearance, via/edge/cavity DRC, strict LCSC, `jlc-lint` `E001`–`W004` | **FIXED** | `a6af3ce`, `drc_tests`, `cf-parts` |
| `CF-05` | VS Code `scope: "machine"`, `untrustedWorkspaces: false`, port `1..=65535`, `.vscodeignore` | **FIXED** | `78d9c22`, `extension.test.js` |
| `CF-06` | SSRF validator (`url::Url`/`IpAddr`, IPv6/mapped-v4/alt-IPv4, DNS pinning, redirects) | **FIXED** | `78d9c22`, `security_tests`, `cf-ai` |
| `CF-07` | Removed 3 hardcoded mock AI diffs; built real `cf-ai` HTTPS client | **FIXED** | `78d9c22`, `cf-ai` tests |
| `CF-08` | Stateful JSX lexer/parser with line-numbered `ParseError` (zero silent drops) | **FIXED** | `a6af3ce`, `parser_tests` |
| `CF-09` | `is_finite()`, non-positive dimension rejection, reject extra `size` elements | **FIXED** | `a6af3ce`, `parser_tests` |
| `CF-10` | `cf-server` `serde_json`, `Host`/`Origin`/CSRF, TE/CL framing, timeouts, worker pool | **FIXED** | `78d9c22`, `server_security` |
| `CF-11` | `getrandom::fill` fail-closed CSRF token & `constant_time_eq` | **FIXED** | `78d9c22`, `server_security` |
| `CF-12` | Package-first default dims & normalized layer aliases | **FIXED** | `a6af3ce`, `parser_tests` |
| `CF-13` | CI `contents: read`, SHA-pinned Actions, `@vscode/vsce@4.1.1`, `check-tauri` job | **FIXED** | `036a2a9`, `release.yml`, `pages.yml` |
| `CF-14` | Mobile `Code` tab, Pointer Events orbit/pan/pinch, `viewport-fit=cover`, 44px targets | **FIXED** | `669015a` + mobile screenshots |
| `CF-15` | New/Open/Save `.tsx` & ZIP/STEP download (Android `tauri-plugin-android-fs` SAF deferred) | **PARTIAL / DEFERRED (Android SAF)** | `669015a`; SAF requires device/emulator test |
| `CF-16` | Split macOS `macos-15` (`arm64`) + `macos-15-intel` (`x64`) with `--locked` | **FIXED** | `036a2a9`, `release.yml` |
| `CF-17` | `sanitize_project_path` (`canonicalize`, symlink check, Windows reserved names) | **FIXED** | `78d9c22`, `security_tests` |
| `CF-18` | `rust-version = "1.88"` matching `as_chunks::<64>()` and `zip 9` | **FIXED** | `78d9c22`, `Cargo.toml` |
| `CF-19` | Removed `keyFingerprint` from `/api/health`; removed wildcard `vscode-webview:` CSP | **FIXED** | `78d9c22`, `server_security` |
| `CF-20` | Escaped JSX snippet insertion, safe edits, VS Code live doc sync | **FIXED** | `78d9c22`, `669015a`, `core.test.mjs`, `extension.test.js` |
| `CF-21` | RFC-4180 formula-safe CSV, `Quantity`, LCSC-grouped BOM, ZIP export routes | **FIXED** | `a6af3ce`, `export_tests`, `server_security` |
| `CF-22` | Three.js WebGL2 3D viewer & `@tracespace/parser` Gerber + Excellon viewer | **FIXED** | `669015a`, `core.test.mjs`, screenshots |
| `CF-23` | `env(safe-area-inset-*)`, mobile overflow fix, docked viewport toolbar | **FIXED** | `669015a` + mobile screenshots |
| `CF-24` | Android `--locked`, `trap EXIT` keystore cleanup, manifest & R8 overlay | **FIXED** | `036a2a9`, `overlay.test.mjs` |
| `CF-25` | Undo/Redo, deterministic IDs, seq-guarded compiles, LCS diff, modal trap, dynamic bar | **FIXED** | `669015a`, `core.test.mjs` |
| `CF-26` | Honest AI UI, real screenshots, regenerated `redteam-results.json`, synced docs | **FIXED** | `036a2a9`, `d177720`, current docs |
| `CF-27` | Tauri keyring host allowlist, `Zeroizing`, dropped `store`/WebView keyring perms | **FIXED** | `78d9c22`, `60d7ee1`, Tauri unit test |
| `CF-28` | VS Code JSON health check, single panel, port tracking, clean `deactivate()` | **FIXED** | `78d9c22`, `extension.test.js` |
| `CF-29` | Dropped `'unsafe-inline'` in Tauri CSP; added `base-uri 'none'; frame-ancestors 'none'` | **FIXED** | `78d9c22`, `tauri.conf.json` |
| `CF-30` | Pin/net graph metadata (`nets`, floating-net check) & strict attribute checks | **FIXED** | `a6af3ce`, `parser_tests`, `drc_tests` |
| `CF-31` | WCAG AA `>= 4.5:1`, bundled `IBM Plex` fonts, `.sr-only`, `bundle-ui.mjs` excludes `pl.md` | **FIXED** | `669015a`, `core.test.mjs`, screenshots |
| `CF-CAD-01` | Real ISO-10303-21 STEP B-Rep export via `truck-modeling` + `truck-stepio` | **FIXED** | `a6af3ce`, `cf-cad` tests |

**Deferred optional items**: Native Android SAF file picker (`tauri-plugin-android-fs`, `CF-15` Android portion); optional `kicanvas` `.kicad_pcb` import vendoring; Windows Azure Trusted Signing & Apple notarization (awaiting secrets); external `aarush-ships.github.io` caption update ([`docs/pages-update-note.md`](./docs/pages-update-note.md)).

---

## Documentation Index

- [Architecture Reference (`docs/architecture.md`)](./docs/architecture.md)
- [Security Model & Hardening (`docs/security.md`)](./docs/security.md)
- [Automated Audit Results (`docs/redteam-results.json`)](./docs/redteam-results.json)
- [Portfolio Caption Update Note (`docs/pages-update-note.md`)](./docs/pages-update-note.md)
- [Live GitHub Pages Showcase](https://aarush-ships.github.io/circuitforge/)
