import { computeLineDiff } from "./diff.js";
import { buildPartSnippet, insertInsideBoard, upsertEnclosureAttr } from "./tsxEdit.js";
import { GERBER_LAYER_META, render2DPcbCanvas, renderGerberCanvas } from "./gerberRenderer.js";
import { CircuitViewer3D } from "./viewer3d.js";

(function () {
  "use strict";

  const csrfMeta = document.querySelector('meta[name="cf-csrf-token"]');
  const CSRF_TOKEN = csrfMeta ? csrfMeta.getAttribute("content") || "" : "";

  // Honest starter board: zero VBUS/3V3 short, real NPTH mounting holes, and cplVerified="false" by default!
  const INITIAL_CODE = `import { Board, IC, Connector, Resistor, Capacitor, LED, Trace, Via, MountingHole, Enclosure } from '@circuit/core';

export default function PowerSupply() {
  return (
    <Board size={[72, 48]} layers={2} enclosure="frosted-shell">
      <Enclosure wall={2.0} clearance={1.5} height={14.0} style="frosted-shell" />
      <MountingHole x={4} y={4} drill={3.2} />
      <MountingHole x={68} y={4} drill={3.2} />
      <MountingHole x={68} y={44} drill={3.2} />
      <MountingHole x={4} y={44} drill={3.2} />
      <Connector id="J1" type="USB-C" lcsc="C2765186" package="USB-C-16P" x={5} y={24} rot={90} cplVerified="false" nets="VBUS,GND" />
      <IC id="U1" part="ESP32-S3-WROOM-1" lcsc="C2913202" package="ESP32-S3" x={52} y={24} rot={0} cplVerified="false" nets="3V3,GND" />
      <IC id="U2" part="AMS1117-3.3" lcsc="C6186" package="SOT-223" x={22} y={24} rot={0} cplVerified="false" nets="VBUS,3V3,GND" />
      <Capacitor id="C1" value="10uF" lcsc="C15850" package="0805" x={15} y={18} rot={0} nets="VBUS,GND" />
      <Resistor id="R1" value="5.1k" lcsc="C27834" package="0805" x={15} y={30} rot={90} nets="GND" />
      <LED id="D1" value="Green" lcsc="C2297" package="0805" x={30} y={14} rot={0} cplVerified="false" nets="3V3,GND" />
      <Trace net="VBUS" x1={9.5} y1={24} x2={18.5} y2={24} width={0.5} layer="F.Cu" />
      <Trace net="3V3" x1={26.0} y1={24} x2={42.5} y2={24} width={0.4} layer="F.Cu" />
      <Trace net="LED" x1={22} y1={20} x2={30} y2={14} width={0.25} layer="B.Cu" />
      <Via net="GND" x={28} y={32} drill={0.3} pad={0.6} />
    </Board>
  );
}`;

  const BLANK_BOARD = `export default function NewBoard() {
  return (
    <Board size={[50, 40]} layers={2} enclosure="frosted-shell">
      <Enclosure wall={2.0} clearance={1.5} height={14.0} style="frosted-shell" />
      <MountingHole x={4} y={4} drill={3.2} />
      <MountingHole x={46} y={36} drill={3.2} />
    </Board>
  );
}`;

  const PARTS_PER_PAGE = 10;

  const state = {
    view: "view3d",
    scene: null,
    gerberFiles: null,
    gerberVisible: Object.fromEntries(GERBER_LAYER_META.map((m) => [m.key, true])),
    compileSeq: 0,
    undoStack: [],
    redoStack: [],
    lastSavedText: INITIAL_CODE,
    dirty: false,
    pendingCode: null,
    layers: { front: true, back: true, enclosure: true },
    encOverride: { wall: 2.0, clearance: 1.5, height: 14.0, explode: 10 },
    partsCache: [],
    partsPage: 0,
    fileName: "PowerSupply.tsx",
    lastFocusedBeforeModal: null,
  };

  const TAURI = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core : null;
  const VSCODE_FETCH = typeof window.__CF_VSCODE_FETCH__ === "function" ? window.__CF_VSCODE_FETCH__ : null;

  const workspace = document.getElementById("workspace");
  const editor = document.getElementById("code-editor");
  const canvas3d = document.getElementById("cf-canvas-3d");
  const canvas2d = document.getElementById("cf-canvas-2d");
  const ctx2d = canvas2d.getContext("2d");
  const viewportError = document.getElementById("viewport-error");
  const bar3d = document.getElementById("bar-3d");
  const barGerber = document.getElementById("bar-gerber");
  const enclosureSliders = document.getElementById("enclosure-sliders");

  // Detect VS Code mode
  const params = new URLSearchParams(window.location.search);
  if (params.get("mode") === "vscode" || window.__CF_VSCODE__) {
    workspace.setAttribute("data-mode", "vscode");
  }

  // Dynamic endpoint indicator (hidden in Tauri desktop/Android app)
  const endpointEl = document.getElementById("status-endpoint");
  endpointEl.textContent = TAURI ? "Native Rust IPC" : VSCODE_FETCH ? "VS Code Bridge" : window.location.host;

  editor.value = INITIAL_CODE;

  // Real WebGL2 3D Viewer (no fake 2D painter fallback!)
  const viewer3d = new CircuitViewer3D(canvas3d, (fps) => {
    if (state.view === "view3d") {
      document.getElementById("status-fps").textContent = fps + " FPS";
    }
  });
  if (!viewer3d.supported) {
    document.getElementById("status-renderer").textContent = "3D: WebGL2 Unavailable";
  }

  function apiHeaders() {
    return {
      "Content-Type": "application/json",
      "X-CF-Token": CSRF_TOKEN,
    };
  }

  async function httpJson(url, options) {
    if (VSCODE_FETCH) {
      const r = await VSCODE_FETCH(url, options && options.method, options && options.body);
      return JSON.parse(r.body);
    }
    const res = await fetch(url, options);
    return res.json();
  }

  function base64ToBlob(b64, mime) {
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
    return new Blob([bytes], { type: mime });
  }

  function triggerBlobDownload(blob, filename) {
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  const api = {
    compile: async (code) => {
      if (TAURI) return JSON.parse(await TAURI.invoke("compile_circuit", { code }));
      return httpJson("/api/compile", { method: "POST", headers: apiHeaders(), body: JSON.stringify({ code }) });
    },
    exportJlc: async (code) => {
      if (TAURI) return JSON.parse(await TAURI.invoke("export_jlc", { code }));
      return httpJson("/api/export-jlc", { method: "POST", headers: apiHeaders(), body: JSON.stringify({ code }) });
    },
    downloadJlcZip: async (code) => {
      if (TAURI) {
        const res = JSON.parse(await TAURI.invoke("export_jlc_zip", { code }));
        if (!res.ok) throw new Error(res.error || "ZIP export failed");
        triggerBlobDownload(base64ToBlob(res.zipBase64, "application/zip"), res.filename);
        return res.filename;
      }
      if (VSCODE_FETCH) {
        const res = await VSCODE_FETCH("/api/export-jlc-zip", "POST", JSON.stringify({ code }));
        if (res.status !== 200) throw new Error(res.body || "ZIP export failed");
        const fn = (state.fileName.replace(/\.tsx$/i, "") || "circuit") + "-jlc.zip";
        triggerBlobDownload(base64ToBlob(res.body, "application/zip"), fn);
        return fn;
      }
      const res = await fetch("/api/export-jlc-zip", { method: "POST", headers: apiHeaders(), body: JSON.stringify({ code }) });
      if (!res.ok) throw new Error(await res.text());
      const blob = await res.blob();
      const fn = (state.fileName.replace(/\.tsx$/i, "") || "circuit") + "-jlc.zip";
      triggerBlobDownload(blob, fn);
      return fn;
    },
    downloadStep: async (code) => {
      if (TAURI) {
        const res = JSON.parse(await TAURI.invoke("export_step", { code }));
        if (!res.ok) throw new Error(res.error || "STEP export failed");
        triggerBlobDownload(new Blob([res.step], { type: "application/step" }), res.filename);
        return res.filename;
      }
      if (VSCODE_FETCH) {
        const res = await VSCODE_FETCH("/api/export-step", "POST", JSON.stringify({ code }));
        if (res.status !== 200) throw new Error(res.body || "STEP export failed");
        const fn = (state.fileName.replace(/\.tsx$/i, "") || "circuit") + ".step";
        triggerBlobDownload(new Blob([res.body], { type: "application/step" }), fn);
        return fn;
      }
      const res = await fetch("/api/export-step", { method: "POST", headers: apiHeaders(), body: JSON.stringify({ code }) });
      if (!res.ok) throw new Error(await res.text());
      const stepText = await res.text();
      const fn = (state.fileName.replace(/\.tsx$/i, "") || "circuit") + ".step";
      triggerBlobDownload(new Blob([stepText], { type: "application/step" }), fn);
      return fn;
    },
    parts: async (query, basicOnly) => {
      if (TAURI) return JSON.parse(await TAURI.invoke("search_parts", { query, basicOnly }));
      return httpJson("/api/parts?q=" + encodeURIComponent(query) + "&basic=" + (basicOnly ? "1" : "0"));
    },
    saveKey: async (baseUrl, apiKey, allowLocalOllama) => {
      if (TAURI) {
        return JSON.parse(await TAURI.invoke("save_byok_key", { baseUrl, apiKey, allowLocalOllama }));
      }
      return httpJson("/api/ai/verify-key", {
        method: "POST",
        headers: apiHeaders(),
        body: JSON.stringify({ baseUrl, apiKey, allowLocalOllama }),
      });
    },
    clearKey: async (baseUrl, allowLocalOllama) => {
      if (TAURI) {
        return JSON.parse(await TAURI.invoke("delete_byok_key", { baseUrl, allowLocalOllama }));
      }
      return httpJson("/api/ai/clear-key", { method: "POST", headers: apiHeaders(), body: "{}" });
    },
    proposeDiff: async (baseUrl, code, prompt, drcSummary, allowLocalOllama) => {
      if (TAURI) {
        return JSON.parse(
          await TAURI.invoke("ai_propose_diff", {
            baseUrl, model: null, code, prompt, drcSummary, allowLocalOllama,
          })
        );
      }
      return httpJson("/api/ai/propose-diff", {
        method: "POST",
        headers: apiHeaders(),
        body: JSON.stringify({ baseUrl, code, prompt, drcSummary, allowLocalOllama }),
      });
    },
  };

  function clearNode(el) {
    while (el.firstChild) el.removeChild(el.firstChild);
  }

  function updateTitleLabels() {
    const suffix = state.dirty ? " *" : "";
    document.getElementById("project-name").textContent = state.fileName + suffix;
    document.getElementById("code-pane-title").textContent = state.fileName + suffix;
  }

  function pushUndoSnapshot(prevText) {
    if (state.undoStack.length === 0 || state.undoStack[state.undoStack.length - 1] !== prevText) {
      state.undoStack.push(prevText);
      if (state.undoStack.length > 100) state.undoStack.shift();
    }
    state.redoStack = [];
    document.getElementById("btn-undo").disabled = state.undoStack.length === 0;
    document.getElementById("btn-redo").disabled = true;
  }

  function updateViewportError(msg) {
    if (msg) {
      viewportError.textContent = msg;
      viewportError.hidden = false;
    } else {
      viewportError.textContent = "";
      viewportError.hidden = true;
    }
  }

  function render2DOrGerber() {
    const rect = canvas2d.parentElement.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const targetW = Math.floor(rect.width * dpr);
    const targetH = Math.floor(rect.height * dpr);
    if (canvas2d.width !== targetW || canvas2d.height !== targetH) {
      canvas2d.width = targetW;
      canvas2d.height = targetH;
    }
    ctx2d.setTransform(dpr, 0, 0, dpr, 0, 0);
    const isLight = document.documentElement.getAttribute("data-theme") === "light";
    if (state.view === "gerber") {
      renderGerberCanvas(ctx2d, rect.width, rect.height, state.scene && state.scene.board, state.gerberFiles, state.gerberVisible, isLight);
    } else {
      render2DPcbCanvas(ctx2d, rect.width, rect.height, state.scene, state.layers, isLight);
    }
  }

  function syncCanvasVisibility() {
    const is3d = state.view === "view3d";
    const isGerber = state.view === "gerber";
    const is2d = state.view === "pcb2d";
    workspace.setAttribute("data-view", state.view);

    canvas3d.hidden = !is3d;
    canvas2d.hidden = !(is2d || isGerber);
    bar3d.hidden = !(is3d || is2d);
    barGerber.hidden = !isGerber;
    enclosureSliders.hidden = !is3d;

    const titleMap = {
      code: "Code Focus — Declarative TSX",
      pcb2d: "2D PCB Layout — Bottom-Left Origin",
      view3d: "3D Viewport — WebGL2 PCB & Enclosure",
      gerber: "Gerber Preview — Parsed RS-274X & Excellon",
    };
    document.getElementById("viewport-title").textContent = titleMap[state.view];

    if (is3d) {
      if (!viewer3d.supported) {
        updateViewportError("WebGL2 unavailable on this browser/GPU (" + viewer3d.error + "). Switch to 2D PCB or Gerber view.");
      } else {
        updateViewportError(null);
        const rect = canvas3d.parentElement.getBoundingClientRect();
        viewer3d.resize(rect.width, rect.height);
      }
    } else if (is2d || isGerber) {
      document.getElementById("status-fps").textContent = "On-demand";
      updateViewportError(null);
      render2DOrGerber();
    }
  }

  function buildGerberLayerToggles() {
    clearNode(barGerber);
    GERBER_LAYER_META.forEach((meta) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "cf-toggle";
      btn.textContent = meta.label;
      btn.setAttribute("aria-pressed", String(Boolean(state.gerberVisible[meta.key])));
      btn.addEventListener("click", () => {
        state.gerberVisible[meta.key] = !state.gerberVisible[meta.key];
        btn.setAttribute("aria-pressed", String(state.gerberVisible[meta.key]));
        render2DOrGerber();
      });
      barGerber.appendChild(btn);
    });
  }

  function updateDrcUi(drc) {
    const dot = document.getElementById("drc-dot");
    const label = document.getElementById("status-drc");
    const list = document.getElementById("drc-list");
    const pcbaEl = document.getElementById("pcba-summary");

    dot.setAttribute("data-state", drc.errors > 0 ? "error" : "ok");
    label.textContent = "DRC: " + drc.errors + " errors" + (drc.warnings > 0 ? " / " + drc.warnings + " warn" : "");

    if (drc.pcba) {
      const tier = drc.pcba.economicEligible ? "Economic PCBA" : "Standard PCBA";
      pcbaEl.textContent =
        tier + " · Setup $" + drc.pcba.estimatedSetupFee.toFixed(2) +
        " + " + drc.pcba.extendedCount + " Ext ($" + drc.pcba.extendedFees.toFixed(2) + ")";
    } else {
      pcbaEl.textContent = "";
    }

    clearNode(list);
    if (!drc.issues || drc.issues.length === 0) {
      const ok = document.createElement("div");
      ok.textContent = "All DRC, JLCDFM, and jlc-lint checks passed.";
      list.appendChild(ok);
      return;
    }
    drc.issues.forEach((iss) => {
      const row = document.createElement("div");
      row.className = "cf-part-row";
      const left = document.createElement("div");
      left.textContent = "[" + iss.code + "] " + iss.message;
      if (iss.severity === "error") left.className = "cf-text-error";
      else if (iss.severity === "warning") left.className = "cf-text-warn";
      row.appendChild(left);
      list.appendChild(row);
    });
  }

  async function refreshGerberFiles(seq) {
    try {
      const exp = await api.exportJlc(editor.value);
      if (seq !== state.compileSeq) return;
      if (exp.ok) {
        state.gerberFiles = exp.files;
        if (state.view === "gerber") render2DOrGerber();
      } else {
        state.gerberFiles = null;
        if (state.view === "gerber") updateViewportError("Gerber generation failed: " + exp.error);
      }
    } catch (err) {
      if (seq === state.compileSeq && state.view === "gerber") {
        updateViewportError("Gerber fetch error: " + String(err));
      }
    }
  }

  async function compileCode() {
    const seq = ++state.compileSeq;
    try {
      const data = await api.compile(editor.value);
      if (seq !== state.compileSeq) return; // Drop stale out-of-order responses
      if (!data.ok) {
        state.scene = null;
        state.gerberFiles = null;
        viewer3d.setSceneData(null);
        render2DOrGerber();
        updateViewportError("Parse error (Line " + data.line + "): " + data.error);
        updateDrcUi({
          errors: 1,
          warnings: 0,
          issues: [{ code: "PARSE", severity: "error", target: "Line " + data.line, message: data.error }],
        });
        return;
      }
      state.scene = data;
      state.fileName = data.name + ".tsx";
      updateTitleLabels();
      document.getElementById("board-dims").textContent = data.board.w.toFixed(0) + " x " + data.board.h.toFixed(0) + " mm";
      document.getElementById("status-layers").textContent = data.board.layers + " Layers";
      document.getElementById("status-parts").textContent = data.components.length + " Parts";

      state.encOverride.wall = data.enclosure.wall;
      state.encOverride.clearance = data.enclosure.clearance;
      state.encOverride.height = data.enclosure.height;
      document.getElementById("sl-wall").value = String(data.enclosure.wall);
      document.getElementById("val-wall").textContent = data.enclosure.wall.toFixed(1) + " mm";
      document.getElementById("sl-clear").value = String(data.enclosure.clearance);
      document.getElementById("val-clear").textContent = data.enclosure.clearance.toFixed(1) + " mm";
      document.getElementById("sl-height").value = String(data.enclosure.height);
      document.getElementById("val-height").textContent = data.enclosure.height.toFixed(1) + " mm";

      updateDrcUi(data.drc);
      if (viewer3d.supported) {
        updateViewportError(null);
        viewer3d.setEnclosure(state.encOverride);
        viewer3d.setSceneData(data);
      } else if (state.view === "view3d") {
        updateViewportError("WebGL2 unavailable (" + viewer3d.error + "). Switch to 2D PCB or Gerber view.");
      }
      if (state.view === "pcb2d") render2DOrGerber();
      if (state.view === "gerber") refreshGerberFiles(seq);
    } catch (err) {
      if (seq !== state.compileSeq) return;
      state.scene = null;
      viewer3d.setSceneData(null);
      updateViewportError("Compile error: " + String(err));
      updateDrcUi({
        errors: 1,
        warnings: 0,
        issues: [{ code: "NET", severity: "error", target: TAURI ? "App" : "Server", message: String(err) }],
      });
    }
  }

  function renderPartsPage() {
    const list = document.getElementById("part-list");
    clearNode(list);
    const total = state.partsCache.length;
    const totalPages = Math.max(1, Math.ceil(total / PARTS_PER_PAGE));
    if (state.partsPage >= totalPages) state.partsPage = totalPages - 1;
    const start = state.partsPage * PARTS_PER_PAGE;
    const slice = state.partsCache.slice(start, start + PARTS_PER_PAGE);

    if (slice.length === 0) {
      const empty = document.createElement("div");
      empty.className = "cf-part-sub";
      empty.textContent = "No matching parts.";
      list.appendChild(empty);
    } else {
      slice.forEach((p) => {
        const row = document.createElement("div");
        row.className = "cf-part-row";
        const info = document.createElement("div");
        const title = document.createElement("div");
        title.className = "cf-part-name";
        title.textContent = p.lcsc + "  " + p.mpn;
        const sub = document.createElement("div");
        sub.className = "cf-part-sub";
        sub.textContent = p.feeder + " | JLC SMT: " + p.jlcStock.toLocaleString() + " | LCSC: " + p.lcscStock.toLocaleString();
        info.appendChild(title);
        info.appendChild(sub);

        const addBtn = document.createElement("button");
        addBtn.type = "button";
        addBtn.className = "cf-btn";
        addBtn.textContent = "+";
        addBtn.title = "Propose inserting part into board";
        addBtn.addEventListener("click", () => {
          const snippet = buildPartSnippet(editor.value, p, 36, 24);
          const next = insertInsideBoard(editor.value, snippet);
          proposeDiff("Insert " + p.lcsc + " (" + p.mpn + ") [cplVerified=false]", next);
        });

        row.appendChild(info);
        row.appendChild(addBtn);
        list.appendChild(row);
      });
    }

    document.getElementById("part-page-info").textContent = "Page " + (state.partsPage + 1) + "/" + totalPages + " (" + total + ")";
    document.getElementById("btn-parts-prev").disabled = state.partsPage <= 0;
    document.getElementById("btn-parts-next").disabled = state.partsPage + 1 >= totalPages;
  }

  async function loadParts() {
    const q = document.getElementById("part-search").value;
    const basic = document.getElementById("chk-basic").checked;
    try {
      const data = await api.parts(q, basic);
      state.partsCache = data.parts || [];
      state.partsPage = 0;
      renderPartsPage();
    } catch (err) {
      const list = document.getElementById("part-list");
      clearNode(list);
      const row = document.createElement("div");
      row.className = "cf-part-sub cf-text-error";
      row.textContent = "Parts catalog unavailable: " + String(err);
      list.appendChild(row);
    }
  }

  function proposeDiff(summary, nextCode) {
    state.pendingCode = nextCode;
    document.getElementById("ai-proposal-text").textContent = summary;
    document.getElementById("ai-proposal").hidden = false;

    const diffEl = document.getElementById("diff-panel");
    clearNode(diffEl);
    const ops = computeLineDiff(editor.value, nextCode);
    const changed = ops.filter((o) => o.type !== "ctx");
    if (changed.length === 0) {
      const same = document.createElement("div");
      same.className = "cf-diff-line-ctx";
      same.textContent = "(No textual changes proposed)";
      diffEl.appendChild(same);
    } else {
      ops.forEach((op) => {
        if (op.type === "ctx") return;
        const d = document.createElement("div");
        d.className = op.type === "add" ? "cf-diff-line-add" : "cf-diff-line-del";
        d.textContent = (op.type === "add" ? "+ " : "- ") + op.text;
        diffEl.appendChild(d);
      });
    }
    diffEl.hidden = false;
  }

  function applyPendingDiff() {
    if (!state.pendingCode) return;
    pushUndoSnapshot(editor.value);
    editor.value = state.pendingCode;
    state.dirty = editor.value !== state.lastSavedText;
    updateTitleLabels();
    discardPendingDiff();
    compileCode();
  }

  function discardPendingDiff() {
    state.pendingCode = null;
    document.getElementById("ai-proposal").hidden = true;
    document.getElementById("diff-panel").hidden = true;
  }

  // Modal helpers (Escape, backdrop click, Tab focus trap)
  let activeModal = null;
  function openModal(id) {
    const el = document.getElementById(id);
    if (!el) return;
    state.lastFocusedBeforeModal = document.activeElement;
    el.hidden = false;
    activeModal = el;
    const focusable = el.querySelectorAll('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])');
    if (focusable.length > 0) focusable[0].focus();
  }
  function closeModal(id) {
    const el = document.getElementById(id);
    if (!el) return;
    el.hidden = true;
    if (activeModal === el) activeModal = null;
    if (state.lastFocusedBeforeModal && typeof state.lastFocusedBeforeModal.focus === "function") {
      state.lastFocusedBeforeModal.focus();
    }
  }
  document.querySelectorAll(".cf-modal-backdrop").forEach((backdrop) => {
    backdrop.addEventListener("click", (e) => {
      if (e.target === backdrop) closeModal(backdrop.id);
    });
  });
  window.addEventListener("keydown", (e) => {
    if (!activeModal) return;
    if (e.key === "Escape") {
      closeModal(activeModal.id);
      return;
    }
    if (e.key === "Tab") {
      const focusable = Array.from(
        activeModal.querySelectorAll('button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled])')
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  });

  // Unsaved-changes guard
  window.addEventListener("beforeunload", (e) => {
    if (state.dirty) {
      e.preventDefault();
      e.returnValue = "";
    }
  });

  // VS Code live document sync hook
  window.__CF_ON_DOC_SYNC__ = (code, fileName) => {
    if (typeof code !== "string") return;
    if (fileName) {
      const parts = fileName.split(/[\\/]/);
      state.fileName = parts[parts.length - 1] || state.fileName;
    }
    editor.value = code;
    state.lastSavedText = code;
    state.dirty = false;
    updateTitleLabels();
    compileCode();
  };

  // Tabs
  document.querySelectorAll(".cf-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      document.querySelectorAll(".cf-tab").forEach((t) => t.setAttribute("aria-selected", "false"));
      tab.setAttribute("aria-selected", "true");
      state.view = tab.getAttribute("data-view");
      syncCanvasVisibility();
      if (state.view === "gerber" && !state.gerberFiles) {
        refreshGerberFiles(state.compileSeq);
      }
    });
  });

  // Layer toggles
  function bindToggle(id, key) {
    const el = document.getElementById(id);
    el.addEventListener("click", () => {
      state.layers[key] = !state.layers[key];
      el.setAttribute("aria-pressed", String(state.layers[key]));
      viewer3d.setLayers(state.layers);
      if (state.view === "pcb2d") render2DOrGerber();
    });
  }
  bindToggle("tog-front", "front");
  bindToggle("tog-back", "back");
  bindToggle("tog-enclosure", "enclosure");
  document.getElementById("tog-reset").addEventListener("click", () => viewer3d.resetCamera());

  // Parametric Sliders: update 3D at 60fps AND sync TSX + DRC (debounced)
  let sliderSyncTimer = null;
  function bindSlider(id, valId, key, tsxAttr, suffix) {
    const sl = document.getElementById(id);
    sl.addEventListener("input", () => {
      const v = Number.parseFloat(sl.value);
      state.encOverride[key] = v;
      document.getElementById(valId).textContent = v.toFixed(key === "explode" ? 0 : 1) + suffix;
      viewer3d.setEnclosure(state.encOverride);
      if (tsxAttr) {
        clearTimeout(sliderSyncTimer);
        sliderSyncTimer = setTimeout(() => {
          pushUndoSnapshot(editor.value);
          editor.value = upsertEnclosureAttr(editor.value, tsxAttr, v);
          state.dirty = editor.value !== state.lastSavedText;
          updateTitleLabels();
          compileCode();
        }, 200);
      }
    });
  }
  bindSlider("sl-wall", "val-wall", "wall", "wall", " mm");
  bindSlider("sl-clear", "val-clear", "clearance", "clearance", " mm");
  bindSlider("sl-height", "val-height", "height", "height", " mm");
  bindSlider("sl-explode", "val-explode", "explode", null, " mm");

  // Theme Toggle
  document.getElementById("btn-theme").addEventListener("click", (e) => {
    const root = document.documentElement;
    const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
    root.setAttribute("data-theme", next);
    e.target.textContent = next === "dark" ? "Light" : "Dark";
    viewer3d.setTheme(next === "light");
    if (state.view === "pcb2d" || state.view === "gerber") render2DOrGerber();
  });

  // Editor live compile + Undo / Redo snapshots
  let debounceTimer = null;
  let lastSnapshot = editor.value;
  editor.addEventListener("input", () => {
    clearTimeout(debounceTimer);
    state.dirty = editor.value !== state.lastSavedText;
    updateTitleLabels();
    debounceTimer = setTimeout(() => {
      pushUndoSnapshot(lastSnapshot);
      lastSnapshot = editor.value;
      compileCode();
    }, 220);
  });
  document.getElementById("btn-undo").addEventListener("click", () => {
    if (state.undoStack.length === 0) return;
    state.redoStack.push(editor.value);
    editor.value = state.undoStack.pop();
    lastSnapshot = editor.value;
    state.dirty = editor.value !== state.lastSavedText;
    document.getElementById("btn-undo").disabled = state.undoStack.length === 0;
    document.getElementById("btn-redo").disabled = state.redoStack.length === 0;
    updateTitleLabels();
    compileCode();
  });
  document.getElementById("btn-redo").addEventListener("click", () => {
    if (state.redoStack.length === 0) return;
    state.undoStack.push(editor.value);
    editor.value = state.redoStack.pop();
    lastSnapshot = editor.value;
    state.dirty = editor.value !== state.lastSavedText;
    document.getElementById("btn-undo").disabled = state.undoStack.length === 0;
    document.getElementById("btn-redo").disabled = state.redoStack.length === 0;
    updateTitleLabels();
    compileCode();
  });

  // Real File I/O: New / Open / Save .tsx
  document.getElementById("btn-new").addEventListener("click", () => {
    pushUndoSnapshot(editor.value);
    editor.value = BLANK_BOARD;
    lastSnapshot = editor.value;
    state.fileName = "NewBoard.tsx";
    state.dirty = true;
    updateTitleLabels();
    compileCode();
  });
  document.getElementById("btn-open").addEventListener("click", () => {
    document.getElementById("file-open-input").click();
  });
  document.getElementById("file-open-input").addEventListener("change", async (e) => {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    pushUndoSnapshot(editor.value);
    const text = await file.text();
    editor.value = text;
    lastSnapshot = text;
    state.lastSavedText = text;
    state.fileName = file.name;
    state.dirty = false;
    e.target.value = "";
    updateTitleLabels();
    compileCode();
  });
  document.getElementById("btn-save").addEventListener("click", () => {
    triggerBlobDownload(new Blob([editor.value], { type: "text/plain;charset=utf-8" }), state.fileName);
    state.lastSavedText = editor.value;
    state.dirty = false;
    updateTitleLabels();
  });

  // Real BYOK AI Prompt Handler
  document.getElementById("prompt-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const input = document.getElementById("prompt-input");
    const prompt = input.value.trim();
    if (!prompt) return;
    const baseUrl = document.getElementById("provider-select").value;
    const allowLocalOllama = baseUrl.includes("127.0.0.1");
    const drcIssues = state.scene && state.scene.drc ? state.scene.drc.issues : [];
    const drcSummary = drcIssues.map((i) => "[" + i.code + "] " + i.message).join("\n") || "0 errors";
    const statusEl = document.getElementById("key-status");
    statusEl.textContent = "Calling live provider...";
    statusEl.className = "cf-key-meta";

    let data;
    try {
      data = await api.proposeDiff(baseUrl, editor.value, prompt, drcSummary, allowLocalOllama);
    } catch (err) {
      data = { ok: false, error: String(err) };
    }
    if (!data.ok) {
      statusEl.textContent = "AI error: " + (data.detail || data.error || "request failed");
      statusEl.className = "cf-key-meta cf-text-error";
      return;
    }
    input.value = "";
    statusEl.textContent = "Proposal received from " + data.provider + " (" + data.model + ")";
    statusEl.className = "cf-key-meta cf-text-ok";
    proposeDiff(data.summary, data.code);
  });

  document.getElementById("btn-apply-diff").addEventListener("click", applyPendingDiff);
  document.getElementById("btn-discard-diff").addEventListener("click", discardPendingDiff);

  // Parts search + pagination
  document.getElementById("part-search").addEventListener("input", loadParts);
  document.getElementById("chk-basic").addEventListener("change", loadParts);
  document.getElementById("btn-parts-prev").addEventListener("click", () => {
    if (state.partsPage > 0) {
      state.partsPage -= 1;
      renderPartsPage();
    }
  });
  document.getElementById("btn-parts-next").addEventListener("click", () => {
    state.partsPage += 1;
    renderPartsPage();
  });

  // Modals
  document.getElementById("btn-guide").addEventListener("click", () => openModal("modal-guide"));
  document.getElementById("btn-close-guide").addEventListener("click", () => closeModal("modal-guide"));
  document.getElementById("btn-vault").addEventListener("click", () => openModal("modal-vault"));
  document.getElementById("btn-close-vault").addEventListener("click", () => closeModal("modal-vault"));
  document.getElementById("btn-close-export").addEventListener("click", () => closeModal("modal-export"));

  document.getElementById("btn-clear-vault").addEventListener("click", async () => {
    const baseUrl = document.getElementById("provider-select").value;
    const allowLocalOllama = baseUrl.includes("127.0.0.1");
    const msg = document.getElementById("vault-msg");
    let data;
    try {
      data = await api.clearKey(baseUrl, allowLocalOllama);
    } catch (err) {
      data = { ok: false, error: String(err) };
    }
    if (!data.ok) {
      msg.textContent = "Clear failed: " + (data.error || "unknown");
      msg.className = "cf-key-meta cf-text-error";
      return;
    }
    document.getElementById("vault-key-input").value = "";
    document.getElementById("key-status").textContent = "No AI key set (no LLM calls made)";
    document.getElementById("key-status").className = "cf-key-meta";
    msg.textContent = "Cleared stored key.";
    msg.className = "cf-key-meta cf-text-ok";
  });

  document.getElementById("btn-save-vault").addEventListener("click", async () => {
    const baseUrl = document.getElementById("provider-select").value;
    const apiKey = document.getElementById("vault-key-input").value;
    const allowLocalOllama = baseUrl.includes("127.0.0.1");
    const msg = document.getElementById("vault-msg");
    msg.textContent = "Verifying against provider...";
    msg.className = "cf-key-meta";
    let data;
    try {
      data = await api.saveKey(baseUrl, apiKey, allowLocalOllama);
    } catch (err) {
      data = { ok: false, error: String(err) };
    }
    if (!data.ok) {
      msg.textContent = "Verification failed: " + (data.detail || data.error || "unknown");
      msg.className = "cf-key-meta cf-text-error";
      return;
    }
    document.getElementById("vault-key-input").value = "";
    const storageNote = TAURI ? "OS keyring" : "session memory";
    document.getElementById("key-status").textContent = "Verified (" + storageNote + "): " + data.fingerprint;
    document.getElementById("key-status").className = "cf-key-meta cf-text-ok";
    msg.textContent = "";
    closeModal("modal-vault");
  });

  // Export JLC modal + ZIP download
  document.getElementById("btn-export").addEventListener("click", async () => {
    const titleEl = document.getElementById("export-title");
    const summaryEl = document.getElementById("export-summary");
    const preEl = document.getElementById("export-preview");
    const zipBtn = document.getElementById("btn-download-zip");
    let data;
    try {
      data = await api.exportJlc(editor.value);
    } catch (err) {
      data = { ok: false, error: String(err) };
    }
    if (!data.ok) {
      titleEl.textContent = "Export Failed";
      titleEl.className = "cf-text-error";
      summaryEl.textContent = "Export failed: " + (data.error || "unknown error");
      preEl.textContent = "";
      zipBtn.disabled = true;
      openModal("modal-export");
      return;
    }
    const fileNames = Object.keys(data.files || {}).sort();
    titleEl.textContent = "JLCPCB Manufacturing Bundle Ready";
    titleEl.className = "";
    summaryEl.textContent =
      "DRC Errors: " + data.drcErrors + " · Warnings: " + (data.drcWarnings || 0) +
      " · Files (" + fileNames.length + "): " + fileNames.join(", ");
    preEl.textContent =
      "=== BOM.csv ===\n" + (data.files["BOM.csv"] || "") + "\n=== CPL.csv ===\n" + (data.files["CPL.csv"] || "");
    zipBtn.disabled = false;
    openModal("modal-export");
  });

  document.getElementById("btn-download-zip").addEventListener("click", async () => {
    const summaryEl = document.getElementById("export-summary");
    try {
      const fn = await api.downloadJlcZip(editor.value);
      summaryEl.textContent = "Downloaded " + fn;
    } catch (err) {
      document.getElementById("export-title").textContent = "ZIP Download Failed";
      document.getElementById("export-title").className = "cf-text-error";
      summaryEl.textContent = String(err);
    }
  });

  document.getElementById("btn-export-step").addEventListener("click", async () => {
    const titleEl = document.getElementById("export-title");
    const summaryEl = document.getElementById("export-summary");
    const preEl = document.getElementById("export-preview");
    const zipBtn = document.getElementById("btn-download-zip");
    try {
      const fn = await api.downloadStep(editor.value);
      titleEl.textContent = "STEP CAD Exported";
      titleEl.className = "";
      summaryEl.textContent = "Downloaded ISO-10303-21 B-Rep solid: " + fn;
      preEl.textContent = "";
      zipBtn.disabled = true;
      openModal("modal-export");
    } catch (err) {
      titleEl.textContent = "STEP Export Failed";
      titleEl.className = "cf-text-error";
      summaryEl.textContent = String(err);
      preEl.textContent = "";
      zipBtn.disabled = true;
      openModal("modal-export");
    }
  });

  window.addEventListener("resize", () => {
    if (state.view === "view3d") {
      const rect = canvas3d.parentElement.getBoundingClientRect();
      viewer3d.resize(rect.width, rect.height);
    } else if (state.view === "pcb2d" || state.view === "gerber") {
      render2DOrGerber();
    }
  });

  // Boot
  viewer3d.setTheme(false);
  buildGerberLayerToggles();
  syncCanvasVisibility();
  updateTitleLabels();
  compileCode();
  loadParts();
})();
