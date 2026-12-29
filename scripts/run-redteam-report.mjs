// Executes real automated checks and regenerates docs/redteam-results.json
// strictly from actual process exit codes and parsed test counts.
// Never hand-edit docs/redteam-results.json.
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

function runCheck(id, name, cmd, args, cwd = root) {
  const started = Date.now();
  const res = spawnSync(cmd, args, { cwd, encoding: "utf8", maxBuffer: 20 * 1024 * 1024 });
  const durationMs = Date.now() - started;
  const output = `${res.stdout || ""}\n${res.stderr || ""}`;
  const passed = res.status === 0;
  let passedCount = null;
  let failedCount = null;

  // Parse Rust cargo test summary lines (`test result: ok. N passed; M failed;`)
  const rustMatches = [...output.matchAll(/test result:\s+\w+\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;/g)];
  if (rustMatches.length > 0) {
    passedCount = rustMatches.reduce((s, m) => s + Number.parseInt(m[1], 10), 0);
    failedCount = rustMatches.reduce((s, m) => s + Number.parseInt(m[2], 10), 0);
  } else {
    // Parse Node TAP summary (`# pass N` / `# fail M`)
    const np = /^# pass (\d+)/m.exec(output);
    const nf = /^# fail (\d+)/m.exec(output);
    if (np && nf) {
      passedCount = Number.parseInt(np[1], 10);
      failedCount = Number.parseInt(nf[1], 10);
    }
  }

  return {
    id,
    name,
    command: [cmd, ...args].join(" "),
    exit_code: res.status ?? -1,
    passed,
    tests_passed: passedCount,
    tests_failed: failedCount,
    duration_ms: durationMs,
    detail: passed
      ? (passedCount !== null ? `${passedCount} passed, ${failedCount} failed` : "Exit 0")
      : output.trim().split("\n").slice(-6).join(" | "),
  };
}

const gitSha = spawnSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).stdout.trim();
const includeTauri = process.argv.includes("--with-tauri");

const checks = [
  runCheck("rust-clippy", "Workspace Clippy (-D warnings)", "cargo", ["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
  runCheck("rust-core-security", "SSRF, DNS Pinning, Redirects, Path Confinement, Keyring Allowlist", "cargo", ["test", "-p", "cf-core", "--test", "security_tests"]),
  runCheck("rust-core-parser", "Strict JSX Lexer/Parser (multi-line, comments, NaN, layers, pkg dims)", "cargo", ["test", "-p", "cf-core", "--test", "parser_tests"]),
  runCheck("rust-core-drc", "Spatial/Electrical DRC (rotated AABB, shorts, clearance, cavity, LCSC)", "cargo", ["test", "-p", "cf-core", "--test", "drc_tests"]),
  runCheck("rust-core-export", "Gerber Round-Trip (gerber_parser 0.5), PTH/NPTH, BOM/CPL, CSV Injection, ZIP", "cargo", ["test", "-p", "cf-core", "--test", "export_tests"]),
  runCheck("rust-parts-lint", "jlc-lint PCBA Rules (E001-W004, LCSC, R/C, Basic swaps)", "cargo", ["test", "-p", "cf-parts"]),
  runCheck("rust-cad-step", "Real ISO-10303-21 STEP B-Rep Export (cf-cad)", "cargo", ["test", "-p", "cf-cad"]),
  runCheck("rust-ai-byok", "Real BYOK HTTPS AI Client, 401 Redaction & Redirect Block (cf-ai)", "cargo", ["test", "-p", "cf-ai"]),
  runCheck("rust-api", "Shared JSON API Layer (cf-api)", "cargo", ["test", "-p", "cf-api"]),
  runCheck("rust-server-sec", "Loopback Server Host/Origin/CSRF/TE/CL/CSP/ZIP/STEP (cf-server)", "cargo", ["test", "-p", "cf-server", "--test", "server_security"]),
  runCheck("ui-build", "UI esbuild Bundle (Three.js WebGL2 + @tracespace/parser + circuit-json)", "npm", ["--prefix", "packages/ui", "run", "build"]),
  runCheck("ui-tests", "UI Tests (LCS diff, JSX escape, circuit-json, Gerber AST, WCAG AA contrast)", "npm", ["--prefix", "packages/ui", "test"]),
  runCheck("vscode-ext", "VS Code Extension Security & Lifecycle Tests", "node", ["--test", "apps/vscode-ext/extension.test.js"]),
  runCheck("android-overlay", "Android Manifest & Gradle R8 Hardening Overlay Tests", "node", ["--test", "apps/desktop/android-overlay/overlay.test.mjs"]),
];

if (includeTauri) {
  checks.push(
    runCheck("tauri-clippy", "Tauri Desktop Clippy (-D warnings)", "cargo", ["clippy", "--manifest-path", "apps/desktop/src-tauri/Cargo.toml", "--", "-D", "warnings"]),
    runCheck("tauri-test", "Tauri Desktop Rust Unit Tests", "cargo", ["test", "--manifest-path", "apps/desktop/src-tauri/Cargo.toml"])
  );
}

const allPassed = checks.every((c) => c.passed);
const report = {
  schema_version: 2,
  generated_at: new Date().toISOString(),
  commit_sha: gitSha,
  all_passed: allPassed,
  passed_checks: checks.filter((c) => c.passed).length,
  total_checks: checks.length,
  results: checks,
};

writeFileSync(join(root, "docs", "redteam-results.json"), JSON.stringify(report, null, 2) + "\n");
console.log(`Wrote docs/redteam-results.json: ${report.passed_checks}/${report.total_checks} checks passed (commit ${gitSha.slice(0, 7)})`);
if (!allPassed) process.exit(1);
