const vscode = require("vscode");
const http = require("http");
const crypto = require("crypto");
const { spawn } = require("child_process");

const MAX_HEALTH_BYTES = 16 * 1024;
const MAX_PROXY_BYTES = 2 * 1024 * 1024;
const DEFAULT_PORT = 47821;

/** Active cf-server child process and the validated port it was launched on. */
let serverState = null; // { proc: ChildProcess, port: number }
/** Single reusable CircuitForge preview panel and its message listener. */
let previewPanel = null;
let previewMsgSub = null;

/** Strictly parse a TCP port integer in 1..=65535. */
function parsePort(raw, fallback = DEFAULT_PORT) {
  if (raw === undefined || raw === null) {
    return parsePort(fallback, DEFAULT_PORT);
  }
  const text = String(raw).trim();
  if (!/^\d+$/.test(text)) {
    throw new Error(`Invalid CF_PORT/circuitforge.port value: ${text}`);
  }
  const port = Number.parseInt(text, 10);
  if (!Number.isSafeInteger(port) || port < 1 || port > 65535) {
    throw new Error(`Port out of valid range (1..=65535): ${port}`);
  }
  return port;
}

function config() {
  const c = vscode.workspace.getConfiguration("circuitforge");
  const cfgPort = parsePort(c.get("port", DEFAULT_PORT), DEFAULT_PORT);
  const envPort = process.env.CF_PORT;
  return {
    port: envPort !== undefined ? parsePort(envPort, cfgPort) : cfgPort,
    serverPath: String(c.get("serverPath", "cf-server")),
    autoStart: Boolean(c.get("autoStartServer", true)),
  };
}

function httpRequest(port, reqPath, options = {}) {
  const method = options.method || "GET";
  const headers = Object.assign({ Host: `127.0.0.1:${port}` }, options.headers || {});
  const maxBytes = options.maxBytes || MAX_PROXY_BYTES;
  const timeoutMs = options.timeoutMs || 5000;
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: "127.0.0.1", port, path: reqPath, method, headers, timeout: timeoutMs },
      (res) => {
        const chunks = [];
        let total = 0;
        res.on("data", (chunk) => {
          total += chunk.length;
          if (total > maxBytes) {
            req.destroy(new Error("Response exceeded maximum allowed size"));
            return;
          }
          chunks.push(chunk);
        });
        res.on("end", () => {
          resolve({
            statusCode: res.statusCode || 0,
            headers: res.headers,
            body: Buffer.concat(chunks),
          });
        });
      }
    );
    req.on("timeout", () => req.destroy(new Error("Request timed out")));
    req.on("error", reject);
    if (options.body) req.write(options.body);
    req.end();
  });
}

/** Resolves true ONLY when cf-server responds 200 JSON with status === "ok". */
async function isServerUp(port) {
  let validPort;
  try {
    validPort = parsePort(port);
  } catch {
    return false;
  }
  try {
    const res = await httpRequest(validPort, "/api/health", {
      maxBytes: MAX_HEALTH_BYTES,
      timeoutMs: 1000,
    });
    if (res.statusCode !== 200) return false;
    const parsed = JSON.parse(res.body.toString("utf8"));
    return Boolean(parsed && parsed.status === "ok" && parsed.bind === "127.0.0.1");
  } catch {
    return false;
  }
}

async function waitForServer(port, ms) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    if (await isServerUp(port)) return true;
    await new Promise((r) => setTimeout(r, 250));
  }
  return false;
}

function stopServer() {
  if (!serverState) return;
  const { proc } = serverState;
  serverState = null;
  if (!proc.killed) {
    proc.kill();
  }
}

function startServer(cfg, output) {
  const port = parsePort(cfg.port);
  if (serverState) {
    if (serverState.port === port && !serverState.proc.killed) return;
    stopServer();
  }
  output.appendLine(`Starting ${cfg.serverPath} on 127.0.0.1:${port}`);
  const proc = spawn(cfg.serverPath, [], {
    env: Object.assign({}, process.env, { CF_PORT: String(port) }),
    windowsHide: true,
    shell: false,
  });
  serverState = { proc, port };
  proc.stdout.on("data", (d) => output.append(d.toString()));
  proc.stderr.on("data", (d) => output.append(d.toString()));
  proc.on("error", (err) => {
    output.appendLine(`Could not start cf-server: ${err.message}`);
    if (serverState && serverState.proc === proc) serverState = null;
  });
  proc.on("exit", (code) => {
    output.appendLine(`cf-server (port ${port}) exited with code ${code}`);
    if (serverState && serverState.proc === proc) serverState = null;
  });
}

function offlineHtml(port) {
  const nonce = crypto.randomBytes(16).toString("base64");
  const safePort = Number(port);
  return [
    "<!doctype html>",
    '<html lang="en"><head><meta charset="utf-8">',
    `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}';">`,
    `<style nonce="${nonce}">body{font-family:system-ui,sans-serif;background:#111214;color:#ecebe6;padding:24px;line-height:1.5}code{background:#1f2226;padding:2px 6px;border-radius:4px}</style>`,
    "</head><body>",
    "<h2>CircuitForge server is not running</h2>",
    `<p>The preview needs <code>cf-server</code> listening on <code>127.0.0.1:${safePort}</code>.</p>`,
    "<p>Start it from the CircuitForge repo with <code>cargo run --release --bin cf-server</code>, ",
    "or configure <code>circuitforge.serverPath</code> in User/Machine settings. ",
    "Then run <b>CircuitForge: Open Live 3D Circuit Preview</b> again.</p>",
    "</body></html>",
  ].join("");
}

function extractCsrfToken(html) {
  const m = html.match(/<meta\s+name=["']cf-csrf-token["']\s+content=["']([^"']+)["']/i);
  return m ? m[1] : "";
}

async function loadProxiedHtml(port) {
  const [indexRes, cssRes, jsRes, iconRes] = await Promise.all([
    httpRequest(port, "/"),
    httpRequest(port, "/tokens.css"),
    httpRequest(port, "/app.js"),
    httpRequest(port, "/icon.png").catch(() => ({ statusCode: 404, body: Buffer.alloc(0) })),
  ]);
  if (indexRes.statusCode !== 200 || cssRes.statusCode !== 200 || jsRes.statusCode !== 200) {
    throw new Error("Could not load CircuitForge UI assets from local cf-server");
  }
  const rawHtml = indexRes.body.toString("utf8");
  const csrfToken = extractCsrfToken(rawHtml);
  const nonce = crypto.randomBytes(16).toString("base64");
  const csp = `default-src 'none'; img-src data:; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'; connect-src 'none'; base-uri 'none';`;
  const bridge = `<script nonce="${nonce}">window.__CF_VSCODE__={mode:"vscode"};(function(){const api=acquireVsCodeApi();const pending=new Map();let seq=0;window.addEventListener("message",function(ev){const m=ev.data;if(!m||typeof m!=="object")return;if(m.type==="cf-api-resp"&&pending.has(m.id)){const fn=pending.get(m.id);pending.delete(m.id);fn(m);}else if(m.type==="cf-doc-sync"&&typeof window.__CF_ON_DOC_SYNC__==="function"){window.__CF_ON_DOC_SYNC__(m.code,m.fileName);}});window.__CF_VSCODE_FETCH__=function(route,method,body){return new Promise(function(resolve,reject){const id=++seq;pending.set(id,function(res){if(res.error)reject(new Error(res.error));else resolve({status:res.status,body:res.body,isBase64:res.isBase64});});api.postMessage({type:"cf-api-req",id:id,route:route,method:method||"GET",body:body||null});});};})();</script>`;

  const safeCss = cssRes.body.toString("utf8").replace(/<\/style>/gi, "");
  const safeJs = jsRes.body.toString("utf8").replace(/<\/script>/gi, "<\\/script>");
  const logoReplacement =
    iconRes.statusCode === 200 && iconRes.body.length > 0
      ? `src="data:image/png;base64,${iconRes.body.toString("base64")}"`
      : null;
  let patched = rawHtml
    .replace(
      /<meta\s+name=["']cf-csrf-token["'][^>]*>/i,
      `<meta http-equiv="Content-Security-Policy" content="${csp}">`
    )
    .replace(/<link\s+rel=["']icon["'][^>]*\/?>/i, "")
    .replace(/<link\s+rel=["']stylesheet["']\s+href=["']\/tokens\.css["']\s*\/?>/i, `<style nonce="${nonce}">${safeCss}</style>`)
    .replace(/<script\s+src=["']\/app\.js["']><\/script>/i, `${bridge}<script nonce="${nonce}">${safeJs}</script>`);
  if (logoReplacement) {
    patched = patched.replace(/src=["']\/icon\.png["']/i, logoReplacement);
  } else {
    patched = patched.replace(/<img\s+class=["']cf-logo["'][^>]*\/?>/i, "");
  }
  return { html: patched, csrfToken };
}

const ALLOWED_API_ROUTES = new Set([
  "/api/health",
  "/api/compile",
  "/api/export-jlc",
  "/api/export-jlc-zip",
  "/api/export-step",
  "/api/ai/verify-key",
  "/api/ai/clear-key",
  "/api/ai/propose-diff",
]);

function isAllowedRoute(route) {
  return ALLOWED_API_ROUTES.has(route) || route.startsWith("/api/parts?");
}

function activeTsxDocument() {
  const ed = vscode.window.activeTextEditor;
  if (!ed || !ed.document) return null;
  const fname = ed.document.fileName || "";
  if (fname.endsWith(".tsx") || ed.document.languageId === "typescriptreact") {
    return ed.document;
  }
  return null;
}

/**
 * Mounts CircuitForge inside a single reusable VS Code Webview Panel via the
 * extension-host API proxy (no arbitrary `vscode-webview:` frame-ancestors needed).
 */
function activate(context) {
  const output = vscode.window.createOutputChannel("CircuitForge");
  context.subscriptions.push(output);

  const cmd = vscode.commands.registerCommand("circuitforge.openPreview", async () => {
    let cfg;
    try {
      cfg = config();
    } catch (err) {
      output.appendLine(String(err));
      vscode.window.showErrorMessage(`CircuitForge: ${err.message}`);
      return;
    }

    if (previewPanel) {
      previewPanel.reveal(vscode.ViewColumn.Beside);
    } else {
      previewPanel = vscode.window.createWebviewPanel(
        "circuitforgePreview",
        "CircuitForge 3D",
        vscode.ViewColumn.Beside,
        { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [] }
      );
      previewPanel.onDidDispose(() => {
        if (previewMsgSub) {
          previewMsgSub.dispose();
          previewMsgSub = null;
        }
        previewPanel = null;
      });
    }
    const panel = previewPanel;

    let up = await isServerUp(cfg.port);
    if (!up && cfg.autoStart) {
      startServer(cfg, output);
      up = await waitForServer(cfg.port, 6000);
    }
    if (!up) {
      panel.webview.html = offlineHtml(cfg.port);
      vscode.window
        .showErrorMessage(`CircuitForge: cf-server is not reachable on 127.0.0.1:${cfg.port}.`, "Show log")
        .then((choice) => {
          if (choice === "Show log") output.show();
        });
      return;
    }

    try {
      const { html, csrfToken } = await loadProxiedHtml(cfg.port);
      if (previewMsgSub) {
        previewMsgSub.dispose();
        previewMsgSub = null;
      }
      panel.webview.html = html;
      previewMsgSub = panel.webview.onDidReceiveMessage(async (msg) => {
        if (!msg || msg.type !== "cf-api-req" || typeof msg.route !== "string" || !isAllowedRoute(msg.route)) {
          panel.webview.postMessage({ type: "cf-api-resp", id: msg && msg.id, error: "Blocked route" });
          return;
        }
        try {
          const method = msg.method === "POST" ? "POST" : "GET";
          const res = await httpRequest(cfg.port, msg.route, {
            method,
            headers: {
              "Content-Type": "application/json",
              "X-CF-Token": csrfToken,
              Origin: `http://127.0.0.1:${cfg.port}`,
            },
            body: method === "POST" && typeof msg.body === "string" ? msg.body : undefined,
          });
          const ct = String(res.headers["content-type"] || "");
          const isBase64 = ct.includes("application/zip") || ct.includes("application/octet-stream");
          panel.webview.postMessage({
            type: "cf-api-resp",
            id: msg.id,
            status: res.statusCode,
            body: isBase64 ? res.body.toString("base64") : res.body.toString("utf8"),
            isBase64,
          });
        } catch (err) {
          panel.webview.postMessage({ type: "cf-api-resp", id: msg.id, error: String(err.message || err) });
        }
      });

      const doc = activeTsxDocument();
      if (doc) {
        panel.webview.postMessage({ type: "cf-doc-sync", fileName: doc.fileName, code: doc.getText() });
      }
    } catch (err) {
      output.appendLine(`Failed to load preview: ${err.message}`);
      panel.webview.html = offlineHtml(cfg.port);
    }
  });

  const syncDoc = (doc) => {
    if (!previewPanel || !doc) return;
    const fname = doc.fileName || "";
    if (!fname.endsWith(".tsx") && doc.languageId !== "typescriptreact") return;
    previewPanel.webview.postMessage({
      type: "cf-doc-sync",
      fileName: fname,
      code: doc.getText(),
    });
  };
  const changeSub = vscode.workspace.onDidChangeTextDocument((ev) => syncDoc(ev.document));
  const saveSub = vscode.workspace.onDidSaveTextDocument((doc) => syncDoc(doc));

  context.subscriptions.push(cmd, changeSub, saveSub);
}

function deactivate() {
  stopServer();
}

module.exports = { activate, deactivate, parsePort, isServerUp, offlineHtml, isAllowedRoute };
