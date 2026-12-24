const vscode = require("vscode");
const http = require("http");
const { spawn } = require("child_process");

/** cf-server process started by this extension, if any. */
let serverProc = null;

function config() {
  const c = vscode.workspace.getConfiguration("circuitforge");
  return {
    port: Number(process.env.CF_PORT || c.get("port", 47821)),
    serverPath: c.get("serverPath", "cf-server"),
    autoStart: c.get("autoStartServer", true),
  };
}

/** Resolves true when cf-server answers /api/health on the given port. */
function isServerUp(port) {
  return new Promise((resolve) => {
    const req = http.get({ host: "127.0.0.1", port: port, path: "/api/health", timeout: 1000 }, (res) => {
      res.resume();
      resolve(res.statusCode === 200);
    });
    req.on("timeout", () => {
      req.destroy();
      resolve(false);
    });
    req.on("error", () => resolve(false));
  });
}

async function waitForServer(port, ms) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    if (await isServerUp(port)) return true;
    await new Promise((r) => setTimeout(r, 250));
  }
  return false;
}

function startServer(cfg, output) {
  if (serverProc) return;
  output.appendLine(`Starting ${cfg.serverPath} on 127.0.0.1:${cfg.port}`);
  serverProc = spawn(cfg.serverPath, [], {
    env: Object.assign({}, process.env, { CF_PORT: String(cfg.port) }),
    windowsHide: true,
  });
  serverProc.stdout.on("data", (d) => output.append(d.toString()));
  serverProc.stderr.on("data", (d) => output.append(d.toString()));
  serverProc.on("error", (err) => {
    output.appendLine(`Could not start cf-server: ${err.message}`);
    serverProc = null;
  });
  serverProc.on("exit", (code) => {
    output.appendLine(`cf-server exited with code ${code}`);
    serverProc = null;
  });
}

function previewHtml(port) {
  const safeUrl = `http://127.0.0.1:${port}/?mode=vscode`;
  return [
    "<!doctype html>",
    '<html lang="en"><head><meta charset="utf-8">',
    `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src http://127.0.0.1:${port}; style-src 'unsafe-inline';">`,
    "<style>html,body,iframe{margin:0;padding:0;width:100%;height:100vh;border:0;background:#111214;}</style>",
    `</head><body><iframe src="${safeUrl}" title="CircuitForge 3D Viewport"></iframe></body></html>`,
  ].join("");
}

function offlineHtml(port) {
  return [
    "<!doctype html>",
    '<html lang="en"><head><meta charset="utf-8">',
    "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline';\">",
    "<style>body{font-family:system-ui,sans-serif;background:#111214;color:#e6e1d6;padding:24px;line-height:1.5}code{background:#1d1f22;padding:2px 6px;border-radius:4px}</style>",
    "</head><body>",
    "<h2>CircuitForge server is not running</h2>",
    `<p>The preview needs <code>cf-server</code> listening on <code>127.0.0.1:${port}</code>.</p>`,
    "<p>Start it from the CircuitForge repo with <code>cargo run --release --bin cf-server</code>, ",
    "or set <code>circuitforge.serverPath</code> to the cf-server binary so the extension can start it for you. ",
    "Then run <b>CircuitForge: Open Live 3D Circuit Preview</b> again.</p>",
    "</body></html>",
  ].join("");
}

/**
 * Mounts CircuitForge inside a VS Code Webview Panel in split-pane mode
 * (hides the left code pane so VS Code's native editor handles .tsx files & git diffs).
 */
function activate(context) {
  const output = vscode.window.createOutputChannel("CircuitForge");
  context.subscriptions.push(output);

  const cmd = vscode.commands.registerCommand("circuitforge.openPreview", async () => {
    const cfg = config();
    const panel = vscode.window.createWebviewPanel(
      "circuitforgePreview",
      "CircuitForge 3D",
      vscode.ViewColumn.Beside,
      { enableScripts: true, retainContextWhenHidden: true }
    );

    let up = await isServerUp(cfg.port);
    if (!up && cfg.autoStart) {
      startServer(cfg, output);
      up = await waitForServer(cfg.port, 6000);
    }
    if (up) {
      panel.webview.html = previewHtml(cfg.port);
    } else {
      panel.webview.html = offlineHtml(cfg.port);
      vscode.window
        .showErrorMessage(`CircuitForge: cf-server is not reachable on 127.0.0.1:${cfg.port}.`, "Show log")
        .then((choice) => {
          if (choice === "Show log") output.show();
        });
    }
  });

  context.subscriptions.push(cmd);
}

function deactivate() {
  if (serverProc) {
    serverProc.kill();
    serverProc = null;
  }
}

module.exports = { activate, deactivate };
