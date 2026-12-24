const vscode = require("vscode");

/**
 * Mounts CircuitForge inside a VS Code Webview Panel in split-pane mode
 * (hides the left code pane so VS Code's native editor handles .tsx files & git diffs).
 */
function activate(context) {
  const cmd = vscode.commands.registerCommand("circuitforge.openPreview", () => {
    const panel = vscode.window.createWebviewPanel(
      "circuitforgePreview",
      "CircuitForge 3D",
      vscode.ViewColumn.Beside,
      {
        enableScripts: true,
        retainContextWhenHidden: true,
      }
    );

    const port = Number(process.env.CF_PORT || 47821);
    const safeUrl = `http://127.0.0.1:${port}/?mode=vscode`;
    panel.webview.html = [
      "<!doctype html>",
      '<html lang="en"><head><meta charset="utf-8">',
      `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src http://127.0.0.1:${port}; style-src 'unsafe-inline';">`,
      "<style>html,body,iframe{margin:0;padding:0;width:100%;height:100vh;border:0;background:#111214;}</style>",
      `</head><body><iframe src="${safeUrl}" title="CircuitForge 3D Viewport"></iframe></body></html>`,
    ].join("");
  });

  context.subscriptions.push(cmd);
}

function deactivate() {}

module.exports = { activate, deactivate };
