# CircuitForge v2.0 — Security Model & Hardening Reference

This document summarizes the threat boundaries, controls, cryptographic choices, SSRF protections, and verified CI/signing posture of CircuitForge v2.0.

## Trust Boundaries

1. **Circuit TSX input (untrusted)** — Parsed by a strict, finite-checked lexer/parser (`cf-core::ir`); CSV fields are RFC-4180 quoted and formula-neutralized; UI snippet insertion escapes JSX special characters (`"`, `<`, `>`, `{`, `}`); no `eval` or HTML injection from TSX content.
2. **Loopback HTTP boundary (`cf-server`)** — Bound strictly to `127.0.0.1:<port>` (default `47821`, `CF_PORT` validated integer `1..=65535`). Defended against DNS rebinding, cross-site CSRF, request smuggling, slowloris/thread exhaustion, and unauthenticated secret exposure.
3. **Outbound BYOK AI boundary (`cf-ai`)** — User-supplied `base_url` values pass strict URL validation, CIDR filtering, DNS resolution checks, socket-level IP pinning, and hop-by-hop redirect revalidation before opening any network connection.
4. **Desktop/Mobile WebView boundary (`apps/desktop`)** — Deny-by-default Tauri v2 capability (`core:default` only). The WebView has **zero** direct access to `tauri-plugin-store` or `tauri-plugin-keyring-store`; all credential storage and AI calls happen inside audited Rust commands.
5. **VS Code workspace boundary (`apps/vscode-ext`)** — Untrusted workspaces are disabled (`untrustedWorkspaces.supported: false`). Executable path (`serverPath`) and `autoStartServer` are `scope: "machine"` so a malicious repo's `.vscode/settings.json` cannot execute arbitrary commands.

## SSRF, DNS Pinning & Redirect Protection (`crates/cf-core/src/security.rs`, `crates/cf-ai`)

`validate_byok_base_url` parses URLs via `url::Url` and `std::net::IpAddr` (never fragile string splitting):

- **Pre-parse rejections**: empty or `> 256` chars; control chars, whitespace, `\`, `?`, `#`; embedded `user:pass@` credentials; port `0`; non-canonical IPv4 literals (decimal `2130706433`, hex `0x7f000001`, octal `0177.0.0.1`, short `127.1`, trailing-dot `127.0.0.1.`).
- **Scheme policy**: `https://` required for all remote hosts. Plaintext `http://` is permitted **only** when `allow_local_ollama == true` and the target is an explicit loopback host (`127.0.0.1`, `localhost`, `[::1]`). Trailing-dot `localhost.` is explicitly rejected.
- **Blocked IP ranges** (for both IPv4, IPv6, IPv4-mapped IPv6 `::ffff:x.x.x.x`, and deprecated IPv4-compatible IPv6 `::a.b.c.d`):
  - `0.0.0.0/8` (this-network / unspecified)
  - `127.0.0.0/8` (loopback — allowed only with `allow_local_ollama == true` and never via IPv4-mapped IPv6)
  - `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` (RFC 1918 private networks)
  - `169.254.0.0/16` (link-local & AWS/GCP/Azure IMDS metadata)
  - `100.64.0.0/10` (CGNAT / shared address space, covering Alibaba metadata `100.100.100.200`)
  - `224.0.0.0/4`, `240.0.0.0/4`, `255.255.255.255` (multicast, reserved, broadcast)
  - `::`, `::1` (loopback opt-in only), `fc00::/7` (ULA incl. AWS IPv6 metadata `fd00:ec2::254`), `fe80::/10` (link-local), `ff00::/8` (multicast)
- **Blocked metadata domains**: `metadata.google.internal`, `metadata.goog`, `instance-data`, and any `*.internal`.
- **DNS resolution & socket-level IP pinning**: `resolve_and_pin_endpoint` resolves DNS, verifies **every** returned IP against `is_blocked_ip`, and pins the exact validated `SocketAddr` into a custom `ureq` `Resolver` (`PinnedResolver`) to close TOCTOU DNS-rebinding windows.
- **Redirect revalidation**: `ureq` runs with `max_redirects(0)`. `cf-ai` manually handles up to 3 redirect hops (`301`/`302`/`303`/`307`/`308`), calling `validate_redirect_target` on every hop and blocking HTTPS → HTTP scheme downgrades.
- **Secret redaction & memory hygiene**: API keys live in `zeroize::Zeroizing<String>`. Errors returned from `cf-ai` strip any literal occurrence of the API key (`[REDACTED]`) and truncate provider bodies to 240 chars.

## Keyring Host Allowlist (`byok_keyring_account`)

Tauri's `save_byok_key`, `delete_byok_key`, and `ai_propose_diff` commands accept **no** caller-chosen `provider` string. The keyring account name is derived strictly in Rust from a validated host allowlist:

| Host | Keyring Account |
| --- | --- |
| `openrouter.ai` | `byok.openrouter.ai` |
| `api.openai.com` | `byok.api.openai.com` |
| `api.anthropic.com` | `byok.api.anthropic.com` |
| `generativelanguage.googleapis.com` | `byok.generativelanguage.googleapis.com` |
| Loopback (`allow_local_ollama == true`) | `byok.local-ollama` |
| Any other host | Rejected (`DISALLOWED_BYOK_HOST`) |

Raw OS keyring error strings are never returned to the WebView; commands emit generic codes (`KEYRING_WRITE_FAILED`, `KEYRING_READ_FAILED`, `KEYRING_DELETE_FAILED`, `BYOK_KEY_NOT_FOUND`).

## Loopback Server Hardening (`crates/cf-server`)

- **CSPRNG CSRF token**: Generated at startup via `getrandom::fill` into 32 bytes (64 hex chars). Startup fails closed (exit code `4`) if OS CSPRNG fails. Compared via `constant_time_eq` (no early exit on mismatching content).
- **DNS rebinding & CSRF checks**: Every request validates a single exact `Host: 127.0.0.1:<port>`. Mutating `POST` routes require matching `x-cf-token`, reject `Sec-Fetch-Site: cross-site`, and verify `Origin == http://127.0.0.1:<port>` when present.
- **HTTP framing safety**: Rejects `Transfer-Encoding`, duplicate `Content-Length`, non-numeric `Content-Length`, malformed header lines, and headers `> 32,768` bytes. Uses `checked_add` capped at `2,000,000` bytes (`413 Payload Too Large`).
- **Bounded concurrency & timeouts**: 5-second read/write socket timeouts; fixed worker pool of **16 threads** with a bounded channel of **64 queued connections** (returns `503 Service Unavailable` when saturated instead of spawning unbounded threads).
- **Health endpoint privacy**: `GET /api/health` returns only `{"status":"ok","bind":"127.0.0.1","port":<u16>}` — `keyFingerprint` is omitted.
- **Strict CSP (`cf-server`)**:
  ```text
  default-src 'self'; style-src 'self'; script-src 'self'; font-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'self'
  ```
- **Strict CSP (Tauri)**:
  ```text
  default-src 'self'; style-src 'self'; script-src 'self'; font-src 'self'; img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'
  ```

## Path Traversal Confinement (`sanitize_project_path`)

- Rejects empty paths, `\`, `\0`, control characters, absolute paths, `..`, and non-UTF-8 segments.
- Rejects reserved Windows device names regardless of extension or case (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`).
- Calls `canonicalize()` on both root and existing targets (or deepest existing ancestor for new files) and verifies `starts_with(&canon_root)` to defeat symlink escapes.

## Android, VS Code & CI/CD Hardening

- **Android overlay** (`apps/desktop/android-overlay/`): Applied immediately after `cargo tauri android init --ci`: sets `android:allowBackup="false"`, `android:usesCleartextTraffic="false"`, `android:hardwareAccelerated="true"`, explicit `android:exported="true"` and `android:windowSoftInputMode="adjustResize"` on `MainActivity`, dark `themes.xml` (`#111214`, `shortEdges` cutout mode), `WindowInsetsCompat` padding (`systemBars | displayCutout | ime`) in `MainActivity.kt` so headers never overlap status bars/notches/keyboards on Android 10–15, `isMinifyEnabled = true`, `isShrinkResources = true`, and commits `proguard-rules.pro`. CI passes `--locked` and cleans up `$RUNNER_TEMP/release.keystore` and `aligned.apk` via `trap ... EXIT`.
- **VS Code extension**: `isServerUp()` parses JSON and verifies `status === "ok"`. Reuses a single webview panel (disposing previous message subscriptions), tracks port per spawned child process, cleans up child processes on `deactivate()`, and proxies API calls through the extension host instead of exposing wildcard `vscode-webview:` origins in `frame-ancestors`.
- **GitHub Actions**: Top-level `permissions: contents: read`; `contents: write` scoped strictly to release creation/upload jobs. Every Action is pinned to a full verified commit SHA, and `@vscode/vsce` is pinned to `4.1.1`. PR/push CI runs `check-rust-and-ui` and `check-tauri` (including `clippy -D warnings`).

## Verification & Honest Limits

- Automated security regressions live in `crates/cf-core/tests/security_tests.rs`, `crates/cf-server/tests/server_security.rs`, `crates/cf-ai/src/lib.rs`, `apps/vscode-ext/extension.test.js`, `apps/desktop/android-overlay/overlay.test.mjs`, and `apps/desktop/src-tauri/src/lib.rs`.
- `docs/redteam-results.json` is generated strictly by executing `node scripts/run-redteam-report.mjs --with-tauri` — never hand-edited.
- **Known limits / deferred**: Native Android SAF file picker (`tauri-plugin-android-fs`) is deferred (web Blob fallback active); Windows installer is unsigned unless Azure Trusted Signing secrets are configured; macOS signing/notarization runs only when Apple secrets are configured.
