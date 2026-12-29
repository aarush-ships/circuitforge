const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");
const Module = require("node:module");

const extDir = __dirname;
const pkg = JSON.parse(fs.readFileSync(path.join(extDir, "package.json"), "utf8"));

function loadExtensionWithMockVscode(mockVscode) {
  const extPath = path.join(extDir, "extension.js");
  delete require.cache[require.resolve(extPath)];
  const origLoad = Module._load;
  Module._load = function (request, parent, isMain) {
    if (request === "vscode") return mockVscode;
    return origLoad.call(this, request, parent, isMain);
  };
  try {
    return require(extPath);
  } finally {
    Module._load = origLoad;
  }
}

test("package.json enforces machine scope, untrusted workspaces disabled, and valid port schema", () => {
  const props = pkg.contributes.configuration.properties;
  assert.equal(props["circuitforge.serverPath"].scope, "machine");
  assert.equal(props["circuitforge.autoStartServer"].scope, "machine");
  assert.equal(pkg.capabilities?.untrustedWorkspaces?.supported, false);
  assert.equal(props["circuitforge.port"].type, "integer");
  assert.equal(props["circuitforge.port"].minimum, 1);
  assert.equal(props["circuitforge.port"].maximum, 65535);
});

test(".vscodeignore exists and excludes tests, dev files, and plans", () => {
  const ignorePath = path.join(extDir, ".vscodeignore");
  assert.equal(fs.existsSync(ignorePath), true, ".vscodeignore must exist");
  const content = fs.readFileSync(ignorePath, "utf8");
  assert.match(content, /\.test\.js/);
  assert.match(content, /pl\.md/);
});

test("parsePort strictly accepts integers 1..=65535 and rejects invalid values", () => {
  const ext = loadExtensionWithMockVscode({ window: {}, workspace: {}, commands: {}, ViewColumn: { Beside: 2 } });
  assert.equal(typeof ext.parsePort, "function");
  assert.equal(ext.parsePort("47821", 1234), 47821);
  assert.equal(ext.parsePort(undefined, 8080), 8080);
  assert.throws(() => ext.parsePort("0", 47821));
  assert.throws(() => ext.parsePort("65536", 47821));
  assert.throws(() => ext.parsePort("-5", 47821));
  assert.throws(() => ext.parsePort("47821;rm -rf /", 47821));
  assert.throws(() => ext.parsePort("47821.5", 47821));
  assert.throws(() => ext.parsePort("", 47821));
});

test("isServerUp parses JSON and confirms status === 'ok'", async () => {
  const ext = loadExtensionWithMockVscode({ window: {}, workspace: {}, commands: {}, ViewColumn: { Beside: 2 } });
  assert.equal(typeof ext.isServerUp, "function");

  let mode = "html";
  const server = http.createServer((req, res) => {
    if (req.url === "/api/health") {
      if (mode === "html") {
        res.writeHead(200, { "Content-Type": "text/html" });
        res.end("<h1>not circuitforge</h1>");
      } else if (mode === "bad-status") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ status: "degraded" }));
      } else {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ status: "ok", bind: "127.0.0.1" }));
      }
      return;
    }
    res.writeHead(404);
    res.end();
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  try {
    mode = "html";
    assert.equal(await ext.isServerUp(port), false);
    mode = "bad-status";
    assert.equal(await ext.isServerUp(port), false);
    mode = "ok";
    assert.equal(await ext.isServerUp(port), true);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});

test("openPreview reuses a single webview panel and recreates after dispose", async () => {
  let commandHandler = null;
  const createdPanels = [];
  const server = http.createServer((req, res) => {
    if (req.url === "/api/health") {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ status: "ok", bind: "127.0.0.1" }));
      return;
    }
    if (req.url === "/") {
      res.writeHead(200, { "Content-Type": "text/html" });
      res.end("<!doctype html><html><head><meta name=\"cf-csrf-token\" content=\"tok123\"></head><body>ok</body></html>");
      return;
    }
    res.writeHead(404);
    res.end();
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;

  const mockVscode = {
    ViewColumn: { Beside: 2 },
    commands: {
      registerCommand(name, fn) {
        if (name === "circuitforge.openPreview") commandHandler = fn;
        return { dispose() {} };
      },
    },
    workspace: {
      getConfiguration() {
        return {
          get(k, d) {
            if (k === "port") return port;
            if (k === "autoStartServer") return false;
            return d;
          },
        };
      },
      onDidChangeTextDocument() { return { dispose() {} }; },
      onDidSaveTextDocument() { return { dispose() {} }; },
    },
    window: {
      activeTextEditor: null,
      createOutputChannel() {
        return { append() {}, appendLine() {}, show() {}, dispose() {} };
      },
      showErrorMessage() { return Promise.resolve(undefined); },
      createWebviewPanel() {
        let disposeCb = null;
        let revealed = 0;
        const panel = {
          revealed: () => revealed,
          webview: {
            html: "",
            cspSource: "vscode-webview:",
            postMessage() { return Promise.resolve(true); },
            onDidReceiveMessage() { return { dispose() {} }; },
          },
          reveal() { revealed += 1; },
          onDidDispose(cb) { disposeCb = cb; return { dispose() {} }; },
          dispose() { if (disposeCb) disposeCb(); },
        };
        createdPanels.push(panel);
        return panel;
      },
    },
  };

  const ext = loadExtensionWithMockVscode(mockVscode);
  const context = { subscriptions: [] };
  ext.activate(context);

  try {
    await commandHandler();
    await commandHandler();
    assert.equal(createdPanels.length, 1, "Must reuse single panel");
    assert.equal(createdPanels[0].revealed(), 1, "Second open must reveal existing panel");

    createdPanels[0].dispose();
    await commandHandler();
    assert.equal(createdPanels.length, 2, "Must recreate panel after dispose");
  } finally {
    ext.deactivate();
    await new Promise((resolve) => server.close(resolve));
  }
});
