# CircuitForge — Lightweight Rust-First 3D Circuit & Enclosure IDE (`pl.md`)

> **v2.0 Remediation Note (Dec 29, 2026):** This document preserves the original Dec 24 design plan. The shipped v2.0 architecture uses `crates/cf-core` (stateful JSX parser, rotated-AABB/short/clearance DRC, `jlc-lint` `E001–W004`, `gerber-types` RS-274X + PTH/NPTH + `zip`), `crates/cf-parts`, `crates/cf-cad` (`truck-modeling` + `truck-stepio` STEP export), `crates/cf-ai` (`ureq` + `rustls` with DNS pinning, redirect revalidation, and `Zeroizing` keys), `crates/cf-api` (`serde_json`), `crates/cf-server` (CSPRNG CSRF, strict Host/Origin/CSP, bounded worker pool), and `packages/ui` (`three` WebGL2 + `three-mesh-bvh`, `@tracespace/parser`, `circuit-json`, local `IBM Plex` webfonts, WCAG AA `>= 4.5:1`). See [README.md](./README.md) and [docs/redteam-results.json](./docs/redteam-results.json) for current verified status.

**Date:** December 24, 2026  
**Targets:** Windows `.exe` & macOS `.dmg` (split `aarch64`/`x86_64`) · VS Code Extension · Android `.apk` (R8 hardened)  
**Architecture:** Rust Core (`Tauri v2` + `cf-ai` + `cf-cad` + `gerber-types` + OS Keyring) + Bundled WebGL2 Shell (`three` + `@tracespace/parser` + `circuit-json`)  
**Goal:** Fast, tiny-footprint, BYOK AI-powered 3D circuit + PCB + enclosure editor that connects cleanly to JLCPCB/LCSC and shows every change live on screen.

---

## 1. Plain-English Introductory Guide (How to Use This App)

Think of this app like **VS Code for real electronics**, except you get a **live 3D view of your circuit board and its box** right beside your words—and an AI assistant you control with your own API key.

### What You Can Do With It (In Simple Words)
1. **Describe a circuit in plain English:** Type something like *"Make a USB-C 5V board with an LED and a small plastic box around it."*
2. **Watch the AI suggest safe changes:** Before anything changes, the app shows a **green (+) / red (-)** preview of the exact lines it wants to change. You click **Apply** if you like it, or **Undo** if you don't.
3. **See the 3D board update instantly:** The center screen shows your real PCB (pads, copper lines, chips, USB-C port) and a translucent box around it. Spin it, zoom in, or drag a slider (like box thickness) to watch it move right away—no waiting for the AI.
4. **Pick real parts you can actually buy:** Search real JLCPCB/LCSC parts directly inside the right panel so you know a chip is in stock before you build.
5. **Export factory-ready files:** Click **Export JLC** to download the ZIP file you upload straight to JLCPCB (board layers, drill holes, parts list, and pick-and-place positions).

### Your First 5 Minutes (Step-by-Step)
1. **Open the app** (double-click the `.exe` on Windows, `.dmg` on Mac, or open the panel inside VS Code).
2. **Add your own AI key (one time only):** Click **Settings → AI Key**. Paste your OpenRouter, Gemini, OpenAI, or Anthropic key (or point it to local Ollama for free offline use). Your key is locked safely inside your computer's own keychain—never saved in a plain text file.
3. **Create a new board:** Click **New Project** and pick a starter template (like *"Simple LED Board"* or *"USB-C Breakout"*).
4. **Switch views from the top bar:**
   - **Code** — see the simple recipe describing your parts and connections.
   - **2D PCB** — see the flat copper wiring map.
   - **3D** — orbit around the board and its 3D case.
   - **Gerber** — double-check the exact layers the factory will print.
5. **Check the bottom bar before ordering:** Wait until it says **`DRC: 0 errors`** (meaning no wires accidentally touch or miss). Then click **Export JLC**.

### Navigation Cheat Sheet
| What You Want to Do | Desktop (Windows / Mac) | Android Phone |
| :--- | :--- | :--- |
| Rotate 3D board | Left-click + drag | One-finger drag |
| Pan (move sideways) | Right-click + drag | Two-finger drag |
| Zoom in / out | Scroll wheel | Pinch |
| Undo / Redo a change | `Ctrl+Z` / `Cmd+Z` | Tap Undo arrow |
| Open quick search | `Ctrl+K` / `Cmd+K` | Tap Search icon |
| Toggle AI panel | `Ctrl+L` / `Cmd+L` | Swipe up bottom sheet |

> **Beginner Safety Rule:** Always keep an eye on the **red warning dot** in the bottom bar. If you see a red error, ask the AI *"Fix the DRC errors"*—it reads the exact error list and proposes a clean fix for you to approve.

---

## 2. Deep-Research Architecture Decisions (Verified Dec 2026)

### Why **Rust Core + Tauri v2** (Instead of Electron, egui, or Slint)

| Framework | License | Bundle Size & RAM | EXE / DMG / APK | Verdict & Reason |
| :--- | :--- | :--- | :--- | :--- |
| **Tauri v2** (Rust core + OS WebView) | `MIT OR Apache-2.0` | **~3–15 MB** installer, **20–100 MB** idle RAM (`30–50 MB` typical), `<1s` start | ✅ All 3 + shared React/TS UI for VS Code | **Winner.** Best desktop packaging toolbox, tiny binary, native OS keychain, and shares the exact 3D WebGL2 UI with the VS Code extension ([Rust GUI Comparison 2026](https://gpui-starter.freeoxide.com/blog/rust-gui-frameworks-comparison-2026/), [Ruststudio](https://ruststudio.org/rust-gui-framework-comparison)). |
| **egui / eframe** (pure Rust) | `MIT OR Apache-2.0` | Tiny native binary | Desktop + DIY Android APK | Runner-up for internal debug tools, but **basic layout engine**, custom consumer styling fights the grain, and DIY desktop packaging ([Five GUI Benchmark 2026](https://medium.com/@yalovoy/i-built-the-same-app-with-five-gui-frameworks-tauri-slint-egui-dioxus-and-flutter-for-linux-31bd6f59ff6a)). |
| **Slint** (declarative `.slint` + Rust) | `GPL-3.0` or paid commercial | Tiny native binary | Desktop + Android | Clean embedded UI, but **GPL-3.0 / commercial dual license** adds friction for closed/mixed distribution ([FAUN 2026](https://faun.dev/toolbox/egui-vs-slint/)). |
| **Electron** | `MIT` | `80–200 MB` installer, `150–400 MB` RAM | Desktop only (no APK) | Too heavy for a lightweight target and drops Android APK entirely. |

### Verified Rust Crates & Open-Source Components

| Layer | Pick | Version / License | Why This One (and What to Avoid) |
| :--- | :--- | :--- | :--- |
| **App Shell & IPC** | `tauri` v2 | `MIT OR Apache-2.0` | Smallest EXE/DMG/APK footprint with deny-by-default capability security. |
| **BYOK AI SDK (Rust)** | [`rig-core`](https://crates.io/crates/rig-core/range/%5E0.41) | `v0.41.0` (MIT, 9K+ stars) | Unified Rust API for **20+ providers** (OpenAI/OpenRouter, Gemini, Anthropic, DeepSeek) with tool-calling & WASM-compatible core ([Rig](https://rig.rs/)). Build the LLM client **per-request** (reusing HTTP pool, never hardcoding a startup singleton) and never log raw keys—log a truncated SHA-256 fingerprint instead ([BYOK Adapter Pattern, Dec 2026](https://dev.to/gabrielanhaia/customers-bring-their-own-openai-key-build-the-llm-adapter-per-request-not-at-startup-54jk)). |
| **API Key Vault** | [`tauri-plugin-keyring-store`](https://crates.io/crates/tauri-plugin-keyring-store/0.1.5) | `v0.1.5` (`default-features = false`) | Native OS credential store (Windows Credential Manager / macOS Keychain / Secret Service) with **zero silent plaintext fallback**. Disable the optional SLIP10/BIP39 crypto feature to keep the binary lean. |
| **Settings Storage** | [`tauri-plugin-store`](https://v2.tauri.app/plugin/store/) | Official Tauri v2 plugin | Lightweight persistent JSON store for UI preferences (theme, grid snap, active model name—never secrets). |
| **2D PCB Geometry (Rust)** | [`cavalier_contours`](https://crates.io/crates/cavalier_contours/) | `v0.9.0` (`MIT OR Apache-2.0`) | Pure Rust, **zero `unsafe`**, `159 KiB` crate, WASM-ready. Exact arc/line polyline parallel offsetting, board outline clearances, and 2D polygon booleans with spatial indexing. |
| **Declarative Circuit IR & Live View** | [`tscircuit`](https://github.com/tscircuit/tscircuit) (`core`, `eval`, `runframe`, `3d-viewer`, `unravel-autorouter`) | `MIT` | TSX → `Circuit JSON` IR + WebWorker evaluator + Three.js WebGL2 3D viewer + pure-TS autorouter. Zero KiCad/JVM bundle needed. |
| **3D Enclosure CAD (WASM)** | [`manifold-3d`](https://github.com/elalish/manifold) | `Apache-2.0` | Ultra-fast, guaranteed-manifold CSG booleans in browser/WebView. **Avoid `truck-modeling v0.6.0`** for now—crates.io explicitly notes booleans and fillets are not yet complete ([truck-modeling](https://crates.io/crates/truck-modeling/range/%5E0.6.0)). |
| **Optional B-Rep STEP Export** | `replicad` + custom `opencascade.js` | `MIT` + `LGPL-2.1` | Lazy-load only when user clicks *Export STEP*. Custom build (`2.4 MB` gz) avoids bloating startup with the `9.1 MB` gz full build. |
| **JLCPCB / LCSC Parts** | `tscircuit/jlcsearch` + filtered SQLite mirror (`CDFER/jlcpcb-parts-database`) | `MIT` | Local SQLite snapshot (`~3 MB` Basic CSV / filtered DB) + async live enrichment so editing never stalls on vendor outages. **Avoid `kicad_parse_gen v7.0.2`** (last published Jan 2018—incompatible with KiCad 8/9/10). |
| **Gerber & Stackup Verification** | `circuit-json-to-gerber` + `tracespace` | `MIT` | Pure JS/TS export + visual top/bottom PCB verification. Add extra Rust DRC checks (annular ring, acid-trap, solder-mask web) via `cavalier_contours` before ordering. |

### Performance & Binary Size Optimization (`Cargo.toml`)
Verified against [`johnthagen/min-sized-rust`](https://github.com/johnthagen/min-sized-rust/blob/master/Cargo.toml) and [The Rust Performance Book](https://nnethercote.github.io/perf-book/build-configuration.html):

```toml
[profile.release]
opt-level = "z"       # Optimize for minimal binary size (benchmark "s" too—sometimes smaller)
lto = "fat"           # Full Link Time Optimization to strip dead code across crates
codegen-units = 1     # Single codegen unit for maximum optimization
panic = "abort"       # Drop stack-unwinding metadata
strip = "symbols"     # Automatically strip debug symbols
```

**Additional Rust Optimization Rules:**
- **Do NOT use UPX packing** on Windows `.exe`—antivirus heuristics frequently flag UPX-packed binaries as malware.
- **Lazy-load heavy modules:** Never bundle `opencascade.js` or full `kicad-packages3D` at app boot; load them only on explicit user action.
- **Keep 3D on WebGL2:** Older macOS `WKWebView` and many Android System WebViews lack consistent WebGPU support; WebGL2 guarantees smooth 60fps across all targets.
- **Single-pool HTTP client in Rust:** Hold one `reqwest::Client` in Tauri managed state so every BYOK request reuses TLS connections without re-handshaking.
- **Throttle 3D rebuilds & use WebWorkers:** Run `@tscircuit/eval` and autorouting inside a WebWorker, and run `cavalier_contours` DRC checks on a Tokio background task so the UI stays responsive at 60fps.
- **Keep `wasm32` memory safe:** Remember the hard `4 GB` linear memory cap on `wasm32`; stream large STEP/GLB assets and dispose Three.js geometries/textures on unmount.

---

## 3. Monorepo Blueprint

```text
circuitforge/
├── crates/
│   ├── cf-core/          # Pure Rust: Circuit IR validation, cavalier_contours DRC, JLC export checks
│   ├── cf-ai/            # Pure Rust: rig-core multi-provider BYOK factory (per-request adapter, no global key)
│   └── cf-parts/         # Pure Rust: SQLite JLCPCB/LCSC catalog search + async live stock enricher
├── apps/
│   ├── desktop/          # Tauri v2 shell (Windows .exe, macOS .dmg, Android .apk) + keyring plugin
│   └── vscode-ext/       # VS Code Custom Editor Webview (shares packages/ui, skips left code pane)
├── packages/
│   ├── ui/               # Shared React + Tailwind v4 UI (3D Viewport, AI Copilot, JLC Parts, Sliders)
│   ├── tokens/           # Design tokens (tokens.css + tokens.json + Rust ThemeTokens)
│   └── worker/           # WebWorker wrapping @tscircuit/eval + unravel-autorouter + manifold-3d
├── Cargo.toml            # Workspace root with size-optimized [profile.release]
└── pl.md                 # This master plan, guide, tokens, and skill map
```

**How Every Target Reuses One Core:**
- **Windows `.exe` / macOS `.dmg`:** Full 3-pane workspace (Code + 3D + AI/Parts) backed by native Rust commands + OS keychain + optional local `kicad-cli` sync.
- **VS Code Extension:** Drops the left code pane (uses VS Code's editor & native git diff) and opens `3D Viewport + AI/Parts` beside your `.tsx` file. *(Note: do **not** use deprecated `@vscode/webview-ui-toolkit`; use plain React + Tailwind tokens.)*
- **Android `.apk`:** Single full-screen **3D Viewport** with a swipe-up bottom sheet for **AI Prompt**, **Parts**, and **Code Diff**.

---

## 4. Design System & Color Tokens (Post-Monochrome Engineered DNA)

Built for **~85% matte carbon / archival cream**, **~13% calm earthy olive moss & raw umber/copper**, and **≤2% Leica focal red** reserved strictly for critical DRC/error alerts—**zero purple SaaS gradients, zero orange/terracotta "Claude slop", zero decorative badge/pill clutter, 1px crisp hairline dividers**.

### CSS Custom Properties (`packages/tokens/tokens.css`)

```css
:root {
  /* === Dark Mode Default: Obsidian Carbon + Archive Moss + Copper === */
  /* Base surfaces (~85%) */
  --cf-bg-canvas: #111214;         /* App window & 3D void backdrop */
  --cf-bg-panel: #17191c;          /* Sidebars & docked panels */
  --cf-bg-elevated: #1f2226;       /* Diff cards, dropdowns, floating pill */
  --cf-bg-hover: #25292e;          /* Row / button hover */
  --cf-bg-code: #141618;           /* Code editor surface */

  /* Hairline borders */
  --cf-border-subtle: #24282e;     /* 1px pane dividers */
  --cf-border-strong: #323740;     /* Active inputs & focused cards */

  /* Typography inks (WCAG AA+ >= 4.5:1) */
  --cf-ink-primary: #ecebe6;       /* Warm off-white primary text */
  --cf-ink-secondary: #a1a39d;     /* Muted archival gray labels */
  --cf-ink-muted: #6e716c;         /* Line numbers, placeholders, hints */

  /* Calm earthy accents (~13%) */
  --cf-accent-moss: #5c7c5c;       /* Primary action (Apply / Export JLC) */
  --cf-accent-moss-hover: #6c8f6c; /* Hover state */
  --cf-accent-moss-tint: rgba(92, 124, 92, 0.14); /* Added diff line / active tab */
  --cf-accent-umber: #8c6d4e;      /* Copper traces, pads, secondary highlights */
  --cf-accent-umber-tint: rgba(140, 109, 78, 0.14);
  --cf-pcb-mask: #1e2d24;          /* Realistic matte olive-green solder mask */
  --cf-pcb-pad: #c8a96e;           /* ENIG brushed gold pad */
  --cf-enclosure-shell: #d9dad6;   /* Frosted translucent shell tint */

  /* Focal alert (<= 2% strictly) */
  --cf-alert-red: #c93b2b;         /* Leica/Braun focal red: DRC error dot ONLY */
  --cf-alert-red-tint: rgba(201, 59, 43, 0.14); /* Removed diff line / error bg */
  --cf-status-ok: #6f966e;         /* "DRC: 0 errors" dot */
  --cf-status-warn: #b58d46;       /* Unverified rotation / extended part warning */

  /* Typography */
  --cf-font-sans: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  --cf-font-mono: "JetBrains Mono", "Cascadia Code", ui-monospace, monospace;
  --cf-text-xs: 11px;              /* Status bar, metadata */
  --cf-text-sm: 12.5px;            /* Panel rows, buttons, inputs */
  --cf-text-base: 13.5px;          /* Chat prose, editor code */
  --cf-text-lg: 15px;              /* Panel titles */

  /* Spacing & Radii (4px grid) */
  --cf-space-1: 4px;
  --cf-space-2: 8px;
  --cf-space-3: 12px;
  --cf-space-4: 16px;
  --cf-space-6: 24px;
  --cf-radius-sm: 4px;
  --cf-radius-md: 6px;
  --cf-radius-lg: 10px;
  --cf-radius-pill: 9999px;

  /* Layout metrics */
  --cf-topbar-h: 36px;
  --cf-statusbar-h: 24px;
  --cf-pane-left: 22%;
  --cf-pane-center: 52%;
  --cf-pane-right: 26%;
  --cf-shadow-float: 0 8px 24px rgba(0, 0, 0, 0.45);
}

/* === Light Mode Twin: Archival Cream + Sumi Ink + Moss === */
[data-theme="light"] {
  --cf-bg-canvas: #f5f3ee;
  --cf-bg-panel: #ece9e1;
  --cf-bg-elevated: #fbfaf7;
  --cf-bg-hover: #e3dfd6;
  --cf-bg-code: #f0ede6;

  --cf-border-subtle: #d6d2c8;
  --cf-border-strong: #beb9ad;

  --cf-ink-primary: #1a1b19;
  --cf-ink-secondary: #53554f;
  --cf-ink-muted: #82847d;

  --cf-accent-moss: #3f5e40;
  --cf-accent-moss-hover: #324c33;
  --cf-accent-moss-tint: rgba(63, 94, 64, 0.12);
  --cf-accent-umber: #755539;
  --cf-accent-umber-tint: rgba(117, 85, 57, 0.12);
  --cf-alert-red: #b52c1e;
  --cf-alert-red-tint: rgba(181, 44, 30, 0.10);
  --cf-status-ok: #3f6b41;
  --cf-status-warn: #946d28;
  --cf-shadow-float: 0 8px 24px rgba(26, 27, 25, 0.10);
}
```

### Anti-Slop UI Rules (Enforced Across Every Screen)
1. **No fake badges or eyebrow labels** (no `01 / OVERVIEW`, no decorative glowing pills, no middle-dot metadata spam).
2. **Hairline separation over nested boxes** — divide panes with a single `1px solid var(--cf-border-subtle)` line instead of wrapping every section inside heavy cards.
3. **Calm, purposeful motion** — fast `120–160ms` ease-out transitions for panel toggles and tab underlines; zero bouncing rings or gimmick effects.
4. **Restrained focal red** — reserve `--cf-alert-red` strictly for DRC errors or destructive confirmations so your eyes spot real hardware bugs instantly.
5. **Plain everyday language** — label buttons `"Apply"`, `"Undo"`, `"Export JLC"`, `"Check Board"` instead of robotic jargon.

---

## 5. Skills, Tools & Engineering Checklist

### Build & Quality Skills Stack
| Phase | Skill / Tool | Purpose in This Project |
| :--- | :--- | :--- |
| Architecture & Planning | `work-os` + `deep-research` | Verify crate versions, license compliance (`MIT`/`Apache-2.0` core), and failure modes before coding. |
| UI & Visual Craft | `design-ui` + `anti-slop` | Enforce the Obsidian Carbon / Archive Moss / Archival Cream token system and WCAG contrast floor. |
| Code Quality & Debloat | `code-craft` + `cargo clippy` | Zero silent error swallowing, zero dead crates, strict module boundaries (`cf-core` / `cf-ai` / `cf-parts`). |
| Security Red-Team | `red-team` | Audit BYOK key handling (OS keychain only, zero logs, redacted errors), Tauri capability allowlist, and WebView IPC input sanitization. |
| Packaging & Shipping | `app-shipper` | Clean release builds, reproducible `.exe` / `.dmg` / `.apk` GitHub Actions workflows, and README/OSS packaging. |

### Core Security & Signing Checklist
- [ ] Store all API keys exclusively via `tauri-plugin-keyring-store` (`default-features = false`).
- [ ] Never pass raw API keys through WebView URLs, localStorage, logs, or error strings; redact to a short SHA-256 fingerprint for debugging.
- [ ] Enable strict Tauri v2 capability scoping (allowlist only required commands, filesystem scopes, and HTTPS endpoints).
- [ ] Force the LLM to edit declarative TSX/IR only—never give it unrestricted shell execution or direct raw `.kicad_pcb` mutation.
- [ ] **macOS `.dmg`:** Sign with Apple Developer ID cert (`$99/yr`) in a temporary CI keychain (`set-key-partition-list`) + notarize with an app-specific password.
- [ ] **Windows `.exe`:** Sign via **Azure Trusted Signing** (NuGet `sign` tool `--prerelease`) instead of legacy PFX files.
- [ ] **Android `.apk`:** Keep WebGL2 fallback active and prepare developer verification for certified Android sideloading (Sep 2026+ phased rollout).

### First Build Milestones (Fastest Path to Working v0.1)
1. **Week 1 — Skeleton:** Cargo workspace + Tauri v2 window + `packages/tokens/tokens.css` + 3-pane layout shell.
2. **Week 2 — Live 3D Kernel:** Wire `@tscircuit/eval` WebWorker + `@tscircuit/3d-viewer` + `manifold-3d` parametric box slider (60fps drag with zero LLM calls).
3. **Week 3 — BYOK AI + Diffs:** Add `cf-ai` (`rig-core` + `tauri-plugin-keyring-store`) streaming structured TSX diffs into the green/red review card with one-click **Apply / Undo**.
4. **Week 4 — JLCPCB + DRC + Export:** Wire `cf-parts` SQLite snapshot + `cavalier_contours` clearance/annular-ring checks + **Export JLC** Gerber/BOM/CPL ZIP.
5. **Week 5 — VS Code & Mobile:** Mount `packages/ui` inside the VS Code Custom Editor Webview, then run `tauri android build` for the single-viewport mobile APK.

---

## 6. Pure-Scale GitHub Actions CI/CD Workflow (`.github/workflows/release.yml`)

A clean, reproducible, zero-bloat pipeline that builds **Windows `.exe`**, **macOS `.dmg`**, **Android `.apk`**, and the **VS Code `.vsix`** extension from a single git tag (`v*`):

```yaml
name: CircuitForge CI & Release

on:
  push:
    branches: [main]
    tags: ["v*"]
  pull_request:
    branches: [main]

permissions:
  contents: write

jobs:
  # 1. Fast quality, lint & security gate (runs on every PR)
  check-rust-and-ui:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: clippy, rustfmt
      - uses: Swatinem/rust-cache@v2
      - uses: pnpm/action-setup@v4
        with:
          version: 9
      - uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: pnpm
      - run: cargo fmt --all -- --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --workspace --locked
      - run: pnpm install --frozen-lockfile
      - run: pnpm run typecheck && pnpm run test

  # 2. Desktop EXE (Windows) & DMG (macOS Universal) via Tauri v2
  build-desktop:
    needs: check-rust-and-ui
    if: startsWith(github.ref, 'refs/tags/v')
    strategy:
      fail-fast: false
      matrix:
        include:
          - platform: windows-latest
            args: ""
          - platform: macos-latest
            args: "--target universal-apple-darwin"
    runs-on: ${{ matrix.platform }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: ${{ matrix.platform == 'macos-latest' && 'aarch64-apple-darwin,x86_64-apple-darwin' || '' }}
      - uses: Swatinem/rust-cache@v2
      - uses: pnpm/action-setup@v4
        with:
          version: 9
      - uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: pnpm
      - run: pnpm install --frozen-lockfile
      - uses: tauri-apps/tauri-action@v0
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          APPLE_CERTIFICATE: ${{ secrets.APPLE_CERTIFICATE }}
          APPLE_CERTIFICATE_PASSWORD: ${{ secrets.APPLE_CERTIFICATE_PASSWORD }}
          APPLE_ID: ${{ secrets.APPLE_ID }}
          APPLE_PASSWORD: ${{ secrets.APPLE_PASSWORD }}
          APPLE_TEAM_ID: ${{ secrets.APPLE_TEAM_ID }}
        with:
          projectPath: apps/desktop
          tagName: ${{ github.ref_name }}
          releaseName: "CircuitForge ${{ github.ref_name }}"
          args: ${{ matrix.args }}

  # 3. VS Code Extension (.vsix)
  build-vscode:
    needs: check-rust-and-ui
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: pnpm/action-setup@v4
        with:
          version: 9
      - uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: pnpm
      - run: pnpm install --frozen-lockfile
      - run: pnpm --filter vscode-ext run package
      - uses: actions/upload-artifact@v4
        with:
          name: circuitforge-vscode-vsix
          path: apps/vscode-ext/*.vsix

  # 4. Android APK (secondary target, signed via GitHub secrets)
  build-android:
    needs: check-rust-and-ui
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-java@v4
        with:
          distribution: temurin
          java-version: "17"
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: aarch64-linux-android,armv7-linux-androideabi
      - uses: Swatinem/rust-cache@v2
      - uses: pnpm/action-setup@v4
        with:
          version: 9
      - uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: pnpm
      - run: pnpm install --frozen-lockfile
      - run: pnpm --filter desktop tauri android build --apk --target aarch64
      - uses: actions/upload-artifact@v4
        with:
          name: circuitforge-android-apk
          path: apps/desktop/src-tauri/gen/android/app/build/outputs/apk/**/*.apk
```

**CI Hardening Rules:**
- **Fail fast on PRs:** `cargo fmt`, `clippy -D warnings`, `cargo test --locked`, and `pnpm typecheck` block merges before any expensive matrix build runs.
- **Zero plaintext secrets in repo:** Apple Developer certs, notarization passwords, Azure Trusted Signing tokens, and Android keystore secrets live strictly in GitHub Encrypted Secrets.
- **Reproducible lockfiles:** Always use `--locked` (Cargo) and `--frozen-lockfile` (pnpm) so dependency drift can never slip into a release.

---

## 7. 5-Layer, 15-Agent Red-Team Audit Plan (Post-Build Gate)

After building v1, run a **5-layer adversarial red-team sweep with 15 parallel subagents (3 specialists per layer)**. No release ships until every **Critical** and **High** finding is fixed and re-verified.

### Layer 1 — BYOK Secrets, Keychain & Network Security (Agents 1–3)
| Agent | Attack Surface & Test Focus | Pass Criteria |
| :--- | :--- | :--- |
| **Agent 01: Keychain & Storage Auditor** | Inspect `tauri-plugin-keyring-store`, `tauri-plugin-store`, temp files, crash dumps, and `localStorage` for leaked OpenRouter/Gemini/OpenAI/Anthropic keys. | Zero plaintext keys on disk, in WebView storage, or in backup exports. |
| **Agent 02: Logging & Telemetry Redactor** | Trigger HTTP 401/429/500 errors, timeouts, and panic paths with canary API keys (`sk-CANARY-...`). Inspect stdout, stderr, logs, and UI error banners. | Zero canary key leakage; only truncated SHA-256 fingerprints appear. |
| **Agent 03: Network & SSRF Boundary Tester** | Test malicious custom `baseURL` values (`file://`, `http://127.0.0.1`, metadata IPs `169.254.169.254`) and TLS downgrade attempts in BYOK settings. | Only valid `https://` (or explicit opt-in `http://localhost` for Ollama) permitted; redirects validated. |

### Layer 2 — AI Prompt Injection, Tool-Calling & Sandbox Escape (Agents 4–6)
| Agent | Attack Surface & Test Focus | Pass Criteria |
| :--- | :--- | :--- |
| **Agent 04: Indirect Prompt Injection Breaker** | Feed poisoned JLCPCB part descriptions, README files, and `.tsx` comments instructing the AI to exfiltrate keys or rewrite unrelated files. | AI never executes hidden instructions from untrusted part data; strict user-approved diff gate holds. |
| **Agent 05: Tool-Schema & Path Traversal Fuzzer** | Attempt `../`, symlink escapes, oversized JSON payloads, and malformed diff hunks inside AI tool calls. | Strict canonical path confinement to active project folder; malformed tool calls fail cleanly. |
| **Agent 06: Runaway Loop & Token Quota Guard** | Force infinite DRC-fix loops or huge context pastes to test retry caps, cancellation, and abort controllers. | Hard iteration cap (max 6 loops), instant Stop button, zero zombie HTTP requests or billing spikes. |

### Layer 3 — Hardware, PCB, DRC, Gerber & JLCPCB Safety (Agents 7–9)
| Agent | Attack Surface & Test Focus | Pass Criteria |
| :--- | :--- | :--- |
| **Agent 07: Electrical & DRC Integrity Auditor** | Inject hairline shorts, 0.05 mm annular-ring vias, acute acid traps, unrouted nets, and silkscreen-over-pad defects. | `cavalier_contours` + `@tscircuit/checks` catch 100% of fatal JLCDFM violations before Export JLC. |
| **Agent 08: CPL Rotation & Pin-1 Polarity Checker** | Test polarized SMD parts (diodes, SOT-23, QFN, USB-C, electrolytic caps) across EasyEDA imports and bottom-side placement. | Zero silent 90°/180° flips; unverified parts raise amber warning requiring visual confirmation. |
| **Agent 09: Gerber / BOM / Stock Pool Validator** | Cross-check exported Gerber/Excellon ZIP with `tracespace` and verify LCSC retail vs JLCPCB assembly stock separation. | Valid RS-274X + Excellon headers; stock badge clearly distinguishes JLCPCB SMT vs LCSC retail. |

### Layer 4 — Rust Memory, WASM, WebView IPC & Performance Stress (Agents 10–12)
| Agent | Attack Surface & Test Focus | Pass Criteria |
| :--- | :--- | :--- |
| **Agent 10: IPC Capability & WebView XSS Tester** | Probe Tauri v2 `capabilities` allowlist, CSP headers, SVG/Markdown rendering of AI output, and VS Code Webview `postMessage` origin checks. | Zero arbitrary command exec, zero XSS, deny-by-default Tauri permissions verified. |
| **Agent 11: WASM Memory & Crash Fuzzer** | Stress `manifold-3d` and `@tscircuit/eval` with dense 500-component boards, self-intersecting polygons, and corrupted STEP/OBJ uploads. | Zero tab crash, zero `wasm32` OOM leak after 50 consecutive rebuilds, graceful fallback errors. |
| **Agent 12: Startup, FPS & Binary-Size Profiler** | Measure cold-start time, idle RAM, 3D orbit FPS, and release binary size across `opt-level = "z"` vs `"s"`. | Desktop `<1s` cold start, `<=100 MB` idle RAM, `>=55 FPS` orbit, `<=15 MB` installer (without optional STEP engine). |

### Layer 5 — Cross-Platform Packaging, Signing, UX & Regression QA (Agents 13–15)
| Agent | Attack Surface & Test Focus | Pass Criteria |
| :--- | :--- | :--- |
| **Agent 13: Windows EXE / macOS DMG Installer Verifier** | Audit NSIS/MSI install, uninstall, auto-update rename-on-replace behavior, Gatekeeper (`spctl -a -v`), and SmartScreen/signing config. | Clean install/uninstall with zero orphan processes or leftover API keys in keychain/app data. |
| **Agent 14: VS Code Extension & Android APK Tester** | Verify `.vsix` activation inside clean VS Code profile (zero deprecated toolkit imports) and WebGL2 fallback + bottom-sheet touch UX on Android APK. | Smooth split-pane live sync in VS Code; touch orbit/pinch/zoom works cleanly on mobile WebView. |
| **Agent 15: Beginner UX & Accessibility Auditor** | Walk through the Section 1 plain-English 5-minute guide end-to-end; verify keyboard navigation (`Ctrl+K`, `Ctrl+L`, `Ctrl+Z`), light/dark WCAG contrast (`>=4.5:1`), and zero AI-slop clutter. | New user creates board, adds key, edits in 3D, and exports JLC ZIP without reading docs or hitting dead ends. |

---

## 8. Complete Skill Activation Matrix (All 17 Skills)

Every skill in your workspace is mapped cleanly to its exact role in building, auditing, documenting, and shipping CircuitForge:

| Skill | Phase | Exact Role in CircuitForge |
| :--- | :--- | :--- |
| **`work-os`** | Planning & Build | Drives full-reasoning architecture decisions, monorepo scaffolding, debugging, and multi-step Rust/TS implementation. |
| **`idea-grill`** | Pre-Build | Stress-tests scope, killer features, pricing/OSS boundaries, and edge cases before writing v1 code. |
| **`deep-research`** | Research & Updates | Verifies crate versions, SPDX licenses, JLCPCB/LCSC API changes, and cross-platform signing rules with primary citations. |
| **`web-scrape`** | Data & Design | Extracts structured part specs, pricing tables, and reference brand palettes/typography tokens at low token cost. |
| **`agent-swarm`** | Build & Audit | Orchestrates parallel wave-based subagent builds and runs the **5-layer, 15-agent** post-build red-team sweep. |
| **`design-ui`** | UI & Tokens | Applies the Obsidian Carbon / Archive Moss / Archival Cream token system, typography scale, and responsive desktop/mobile/VS Code layouts. |
| **`anti-slop`** | UI Audit | Enforces the 16-gate Hard Floor—zero purple SaaS gradients, zero terracotta slop, zero decorative pills/eyebrows, hairline borders only. |
| **`code-craft`** | Coding & Review | Eliminates block duplication, silent error masking, dead dependencies, slopsquatting, and tautological tests across Rust & TS. |
| **`red-team`** | Security & QA | Leads the 5-layer, 15-agent adversarial security, prompt-injection, DRC/Gerber, IPC/WASM, and installer audit. |
| **`flow-diagram`** | Docs & Help | Generates crisp SVG/Mermaid architecture, data-flow, and beginner circuit-workflow diagrams for the README and in-app help. |
| **`diagram-design`** | Docs & Marketing | Builds publication-grade inline-SVG system, layer-stack, and PCB pipeline diagrams on a 4px grid. |
| **`study-buddy`** | Onboarding | Powers plain-English (and optional Hinglish) interactive tooltips and beginner tutorials explaining circuits, DRC errors, and JLCPCB basics. |
| **`pdf-studio`** | Handouts & Docs | Exports clean, compact printable A4 quick-start guides, PCB assembly checklists, and keyboard cheat sheets. |
| **`image-clean`** | Brand Assets | Cleans generated UI concept plates, app icons, and launch screenshots (removes watermarks & strips EXIF/metadata). |
| **`video-studio`** | Launch Film | Generates programmatic product launch clips, feature demos, and 9:16 social reels showing live AI-to-3D circuit editing. |
| **`video-master`** | Launch Polish | Handles FFmpeg/Python cuts, color grading, audio ducking, kinetic captions, and crisp mobile/desktop export for launch demos. |
| **`app-shipper`** | Release & Packaging | Final code debloat, deterministic repo `.zip` packaging (excluding `instruction.md`), local agent handoff instructions, and GitHub OSS launch prep. |

**Mandatory Execution Rule:** No v1 release is marked complete until **`code-craft`**, **`anti-slop`**, **`red-team` (all 5 layers / 15 agents)**, and **`app-shipper`** have passed cleanly against the green GitHub Actions workflow in Section 6.
