(function () {
  "use strict";

  const csrfMeta = document.querySelector('meta[name="cf-csrf-token"]');
  const CSRF_TOKEN = csrfMeta ? csrfMeta.getAttribute("content") || "" : "";

  const INITIAL_CODE = `import { Board, IC, Connector, Resistor, Capacitor, LED, Trace, Via, Enclosure } from '@circuit/core';

export default function PowerSupply() {
  return (
    <Board size={[72, 48]} layers={2} enclosure="frosted-shell">
      <Enclosure wall={2.0} clearance={1.5} height={14.0} style="frosted-shell" />
      <Connector id="J1" type="USB-C" lcsc="C2765186" package="USB-C-16P" x={5} y={24} rot={90} cplVerified="true" />
      <IC id="U1" part="ESP32-S3-WROOM-1" lcsc="C2913202" package="ESP32-S3" x={52} y={24} rot={0} cplVerified="true" />
      <IC id="U2" part="AMS1117-3.3" lcsc="C6186" package="SOT-223" x={22} y={24} rot={0} cplVerified="true" />
      <Capacitor id="C1" value="10uF" lcsc="C15850" package="0805" x={15} y={18} rot={0} />
      <Resistor id="R1" value="5.1k" lcsc="C27834" package="0805" x={15} y={30} rot={90} />
      <LED id="D1" value="Green" lcsc="C2297" package="0805" x={30} y={14} rot={0} cplVerified="true" />
      <Trace net="VBUS" x1={5} y1={24} x2={22} y2={24} width={0.5} layer="F.Cu" />
      <Trace net="3V3" x1={22} y1={24} x2={52} y2={24} width={0.4} layer="F.Cu" />
      <Trace net="LED" x1={22} y1={24} x2={30} y2={14} width={0.25} layer="B.Cu" />
      <Via net="GND" x={28} y={32} drill={0.3} pad={0.6} />
    </Board>
  );
}`;

  const state = {
    view: "view3d",
    scene: null,
    history: [],
    pendingCode: null,
    layers: { front: true, back: true, enclosure: true },
    enclosureOverride: { wall: 2.0, clearance: 1.5, explode: 10 },
    camera: { yaw: -0.62, pitch: 0.68, zoom: 5.2, panX: 0, panY: 0 },
    dragging: false,
    dragButton: 0,
    lastMouse: { x: 0, y: 0 },
  };

  // Detect VS Code mode via query string
  const params = new URLSearchParams(window.location.search);
  if (params.get("mode") === "vscode") {
    document.getElementById("workspace").setAttribute("data-mode", "vscode");
  }

  const editor = document.getElementById("code-editor");
  const canvas = document.getElementById("cf-canvas");
  const ctx = canvas.getContext("2d");

  editor.value = INITIAL_CODE;

  // Transport: inside the Tauri app (Windows, macOS, Android) call the Rust
  // commands directly; in a browser or VS Code, talk to cf-server over HTTP.
  // Both return the same JSON shape (see crates/cf-api).
  const TAURI = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core : null;

  const VSCODE_FETCH = typeof window.__CF_VSCODE_FETCH__ === "function" ? window.__CF_VSCODE_FETCH__ : null;

  async function httpJson(url, options) {
    if (VSCODE_FETCH) {
      const r = await VSCODE_FETCH(url, options && options.method, options && options.body);
      return JSON.parse(r.body);
    }
    const res = await fetch(url, options);
    return res.json();
  }

  const api = {
    compile: async function (code) {
      if (TAURI) return JSON.parse(await TAURI.invoke("compile_circuit", { code: code }));
      return httpJson("/api/compile", { method: "POST", headers: apiHeaders(), body: JSON.stringify({ code: code }) });
    },
    exportJlc: async function (code) {
      if (TAURI) return JSON.parse(await TAURI.invoke("export_jlc", { code: code }));
      return httpJson("/api/export-jlc", { method: "POST", headers: apiHeaders(), body: JSON.stringify({ code: code }) });
    },
    parts: async function (query, basicOnly) {
      if (TAURI) return JSON.parse(await TAURI.invoke("search_parts", { query: query, basicOnly: basicOnly }));
      return httpJson("/api/parts?q=" + encodeURIComponent(query) + "&basic=" + (basicOnly ? "1" : "0"));
    },
    saveKey: async function (baseUrl, apiKey, allowLocalOllama) {
      if (TAURI) {
        return JSON.parse(await TAURI.invoke("save_byok_key", {
          baseUrl: baseUrl, apiKey: apiKey, allowLocalOllama: allowLocalOllama,
        }));
      }
      return httpJson("/api/ai/verify-key", {
        method: "POST",
        headers: apiHeaders(),
        body: JSON.stringify({ baseUrl: baseUrl, apiKey: apiKey, allowLocalOllama: allowLocalOllama }),
      });
    },
    clearKey: async function (baseUrl, allowLocalOllama) {
      if (TAURI) {
        return JSON.parse(await TAURI.invoke("delete_byok_key", {
          baseUrl: baseUrl, allowLocalOllama: allowLocalOllama,
        }));
      }
      return httpJson("/api/ai/clear-key", {
        method: "POST",
        headers: apiHeaders(),
        body: JSON.stringify({}),
      });
    },
    proposeDiff: async function (baseUrl, code, prompt, drcSummary, allowLocalOllama) {
      if (TAURI) {
        return JSON.parse(await TAURI.invoke("ai_propose_diff", {
          baseUrl: baseUrl, model: null, code: code, prompt: prompt, drcSummary: drcSummary, allowLocalOllama: allowLocalOllama,
        }));
      }
      return httpJson("/api/ai/propose-diff", {
        method: "POST",
        headers: apiHeaders(),
        body: JSON.stringify({ baseUrl: baseUrl, code: code, prompt: prompt, drcSummary: drcSummary, allowLocalOllama: allowLocalOllama }),
      });
    },
  };

  function apiHeaders() {
    return {
      "Content-Type": "application/json",
      "X-CF-Token": CSRF_TOKEN,
    };
  }

  function clearNode(el) {
    while (el.firstChild) el.removeChild(el.firstChild);
  }

  async function compileCode() {
    try {
      const data = await api.compile(editor.value);
      if (!data.ok) {
        updateDrcUi({ errors: 1, warnings: 0, issues: [{ code: "PARSE", severity: "error", target: "Line " + data.line, message: data.error }] });
        return;
      }
      state.scene = data;
      document.getElementById("project-name").textContent = data.name + ".tsx";
      document.getElementById("board-dims").textContent = data.board.w.toFixed(0) + " x " + data.board.h.toFixed(0) + " mm";
      document.getElementById("status-layers").textContent = data.board.layers + " Layers";
      document.getElementById("status-parts").textContent = data.components.length + " Parts";
      updateDrcUi(data.drc);
      renderFrame();
    } catch (err) {
      updateDrcUi({ errors: 1, warnings: 0, issues: [{ code: "NET", severity: "error", target: TAURI ? "App" : "Server", message: String(err) }] });
    }
  }

  function updateDrcUi(drc) {
    const dot = document.getElementById("drc-dot");
    const label = document.getElementById("status-drc");
    const list = document.getElementById("drc-list");
    dot.setAttribute("data-state", drc.errors > 0 ? "error" : "ok");
    label.textContent = "DRC: " + drc.errors + " errors" + (drc.warnings > 0 ? " / " + drc.warnings + " warn" : "");

    clearNode(list);
    if (!drc.issues || drc.issues.length === 0) {
      const ok = document.createElement("div");
      ok.textContent = "All JLCDFM, annular-ring, clearance, and boundary checks passed.";
      list.appendChild(ok);
      return;
    }
    drc.issues.forEach(function (iss) {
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

  async function loadParts() {
    const q = document.getElementById("part-search").value;
    const basic = document.getElementById("chk-basic").checked;
    const list = document.getElementById("part-list");
    let data;
    try {
      data = await api.parts(q, basic);
    } catch (err) {
      clearNode(list);
      const row = document.createElement("div");
      row.className = "cf-part-sub";
      row.textContent = "Parts catalog unavailable: " + String(err);
      list.appendChild(row);
      return;
    }
    clearNode(list);
    data.parts.slice(0, 6).forEach(function (p) {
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
      addBtn.title = "Insert into board";
      addBtn.addEventListener("click", function () {
        insertPartSnippet(p);
      });

      row.appendChild(info);
      row.appendChild(addBtn);
      list.appendChild(row);
    });
  }

  function insertPartSnippet(part) {
    const tag = part.category === "Resistor" ? "Resistor"
      : part.category === "Capacitor" ? "Capacitor"
      : part.category === "LED" ? "LED"
      : part.category === "Connector" ? "Connector" : "IC";
    const nextId = tag.charAt(0) + (Math.floor(Math.random() * 80) + 10);
    const line = `      <${tag} id="${nextId}" part="${part.mpn}" lcsc="${part.lcsc}" package="${part.package}" x={36} y={24} rot={0} cplVerified="true" />`;
    proposeDiff("Insert " + part.lcsc + " (" + part.mpn + ") onto board", editor.value.replace("    </Board>", line + "\n    </Board>"));
  }

  function proposeDiff(summary, nextCode) {
    state.pendingCode = nextCode;
    const card = document.getElementById("ai-proposal");
    document.getElementById("ai-proposal-text").textContent = summary;
    card.hidden = false;

    const diffEl = document.getElementById("diff-panel");
    clearNode(diffEl);
    const oldLines = editor.value.split("\n");
    const newLines = nextCode.split("\n");
    const maxLen = Math.max(oldLines.length, newLines.length);
    for (let i = 0; i < maxLen; i++) {
      if (oldLines[i] !== newLines[i]) {
        if (oldLines[i] !== undefined) {
          const d = document.createElement("div");
          d.className = "cf-diff-line-del";
          d.textContent = "- " + oldLines[i];
          diffEl.appendChild(d);
        }
        if (newLines[i] !== undefined) {
          const a = document.createElement("div");
          a.className = "cf-diff-line-add";
          a.textContent = "+ " + newLines[i];
          diffEl.appendChild(a);
        }
      }
    }
    diffEl.hidden = false;
  }

  function applyPendingDiff() {
    if (!state.pendingCode) return;
    state.history.push(editor.value);
    document.getElementById("btn-undo").disabled = false;
    editor.value = state.pendingCode;
    discardPendingDiff();
    compileCode();
  }

  function discardPendingDiff() {
    state.pendingCode = null;
    document.getElementById("ai-proposal").hidden = true;
    document.getElementById("diff-panel").hidden = true;
  }

  // Deterministic 3D projection engine (zero WebGPU failures on WKWebView/Android WebView)
  function project3D(x, y, z, cx, cy) {
    const yaw = state.camera.yaw;
    const pitch = state.camera.pitch;
    const rx = x * Math.cos(yaw) - y * Math.sin(yaw);
    const ry = x * Math.sin(yaw) + y * Math.cos(yaw);
    const rz = z;
    const py = ry * Math.cos(pitch) - rz * Math.sin(pitch);
    const pz = ry * Math.sin(pitch) + rz * Math.cos(pitch);
    const scale = state.camera.zoom * (400 / (400 - pz * 0.6));
    return {
      sx: cx + state.camera.panX + rx * scale,
      sy: cy + state.camera.panY - py * scale,
      depth: pz,
    };
  }

  function drawBox3D(x0, y0, z0, w, d, h, cx, cy, colors) {
    const pts = [
      [x0, y0, z0], [x0 + w, y0, z0], [x0 + w, y0 + d, z0], [x0, y0 + d, z0],
      [x0, y0, z0 + h], [x0 + w, y0, z0 + h], [x0 + w, y0 + d, z0 + h], [x0, y0 + d, z0 + h],
    ].map(function (p) { return project3D(p[0], p[1], p[2], cx, cy); });

    const faces = [
      { idx: [0, 1, 5, 4], color: colors.side1 },
      { idx: [1, 2, 6, 5], color: colors.side2 },
      { idx: [2, 3, 7, 6], color: colors.side1 },
      { idx: [3, 0, 4, 7], color: colors.side2 },
      { idx: [4, 5, 6, 7], color: colors.top },
    ];

    faces.sort(function (a, b) {
      const da = a.idx.reduce(function (s, i) { return s + pts[i].depth; }, 0);
      const db = b.idx.reduce(function (s, i) { return s + pts[i].depth; }, 0);
      return da - db;
    });

    faces.forEach(function (f) {
      ctx.beginPath();
      f.idx.forEach(function (vi, k) {
        if (k === 0) ctx.moveTo(pts[vi].sx, pts[vi].sy);
        else ctx.lineTo(pts[vi].sx, pts[vi].sy);
      });
      ctx.closePath();
      ctx.fillStyle = f.color;
      ctx.fill();
      if (colors.stroke) {
        ctx.strokeStyle = colors.stroke;
        ctx.lineWidth = 0.8;
        ctx.stroke();
      }
    });
  }

  function renderFrame() {
    const rect = canvas.parentElement.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== Math.floor(rect.width * dpr) || canvas.height !== Math.floor(rect.height * dpr)) {
      canvas.width = Math.floor(rect.width * dpr);
      canvas.height = Math.floor(rect.height * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const W = rect.width;
    const H = rect.height;
    const isLight = document.documentElement.getAttribute("data-theme") === "light";
    ctx.fillStyle = isLight ? "#f5f3ee" : "#111214";
    ctx.fillRect(0, 0, W, H);

    // Subtle CAD grid
    ctx.strokeStyle = isLight ? "rgba(26,27,25,0.06)" : "rgba(236,235,230,0.05)";
    ctx.lineWidth = 1;
    for (let gx = 0; gx < W; gx += 28) {
      ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, H); ctx.stroke();
    }
    for (let gy = 0; gy < H; gy += 28) {
      ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(W, gy); ctx.stroke();
    }

    if (!state.scene) return;
    const b = state.scene.board;
    const cx = W / 2;
    const cy = H / 2;

    if (state.view === "pcb2d" || state.view === "gerber") {
      const scale = Math.min((W - 80) / b.w, (H - 80) / b.h);
      const ox = cx - (b.w * scale) / 2;
      const oy = cy - (b.h * scale) / 2;
      ctx.fillStyle = state.view === "gerber" ? "#141618" : "#1e2d24";
      ctx.strokeStyle = "#c8a96e";
      ctx.lineWidth = 1.5;
      ctx.fillRect(ox, oy, b.w * scale, b.h * scale);
      ctx.strokeRect(ox, oy, b.w * scale, b.h * scale);

      state.scene.traces.forEach(function (t) {
        if (t.layer === "F.Cu" && !state.layers.front) return;
        if (t.layer === "B.Cu" && !state.layers.back) return;
        ctx.strokeStyle = t.layer === "F.Cu" ? "#c8a96e" : "#5c7c5c";
        ctx.lineWidth = Math.max(2, t.width * scale);
        ctx.beginPath();
        ctx.moveTo(ox + t.x1 * scale, oy + t.y1 * scale);
        ctx.lineTo(ox + t.x2 * scale, oy + t.y2 * scale);
        ctx.stroke();
      });

      state.scene.components.forEach(function (c) {
        const x = ox + (c.x - c.w / 2) * scale;
        const y = oy + (c.y - c.d / 2) * scale;
        ctx.fillStyle = state.view === "gerber" ? "rgba(200,169,110,0.35)" : "#262a31";
        ctx.strokeStyle = "#c8a96e";
        ctx.lineWidth = 1;
        ctx.fillRect(x, y, c.w * scale, c.d * scale);
        ctx.strokeRect(x, y, c.w * scale, c.d * scale);
        ctx.fillStyle = "#ecebe6";
        ctx.font = "11px monospace";
        ctx.fillText(c.id, x + 3, y + 12);
      });
      return;
    }

    // 3D Mode: Translucent Parametric Enclosure Shell below PCB
    const hw = b.w / 2;
    const hh = b.h / 2;
    if (state.layers.enclosure && state.scene.enclosure.enabled) {
      const cl = state.enclosureOverride.clearance;
      const wall = state.enclosureOverride.wall;
      const drop = -state.enclosureOverride.explode - 6;
      drawBox3D(
        -hw - cl - wall, -hh - cl - wall, drop,
        b.w + (cl + wall) * 2, b.h + (cl + wall) * 2, 7.5,
        cx, cy,
        {
          top: isLight ? "rgba(63,94,64,0.12)" : "rgba(217,218,214,0.12)",
          side1: isLight ? "rgba(63,94,64,0.18)" : "rgba(217,218,214,0.17)",
          side2: isLight ? "rgba(63,94,64,0.22)" : "rgba(217,218,214,0.22)",
          stroke: isLight ? "rgba(26,27,25,0.28)" : "rgba(236,235,230,0.28)",
        }
      );
    }

    // Main PCB Substrate
    drawBox3D(-hw, -hh, 0, b.w, b.h, b.thickness, cx, cy, {
      top: "#1e2d24",
      side1: "#142019",
      side2: "#283a2f",
      stroke: "#c8a96e",
    });

    // Mounting Holes (ENIG gold rings)
    [[-hw + 4, -hh + 4], [hw - 4, -hh + 4], [hw - 4, hh - 4], [-hw + 4, hh - 4]].forEach(function (m) {
      const p = project3D(m[0], m[1], b.thickness + 0.05, cx, cy);
      ctx.beginPath();
      ctx.arc(p.sx, p.sy, 5.5, 0, Math.PI * 2);
      ctx.fillStyle = "#c8a96e";
      ctx.fill();
      ctx.beginPath();
      ctx.arc(p.sx, p.sy, 2.8, 0, Math.PI * 2);
      ctx.fillStyle = isLight ? "#f5f3ee" : "#111214";
      ctx.fill();
    });

    // Copper Traces
    state.scene.traces.forEach(function (t) {
      if (t.layer === "F.Cu" && !state.layers.front) return;
      if (t.layer === "B.Cu" && !state.layers.back) return;
      const z = t.layer === "F.Cu" ? b.thickness + 0.06 : -0.05;
      const p1 = project3D(t.x1 - hw, t.y1 - hh, z, cx, cy);
      const p2 = project3D(t.x2 - hw, t.y2 - hh, z, cx, cy);
      ctx.strokeStyle = t.layer === "F.Cu" ? "#c8a96e" : "#5c7c5c";
      ctx.lineWidth = Math.max(1.8, t.width * 4);
      ctx.beginPath();
      ctx.moveTo(p1.sx, p1.sy);
      ctx.lineTo(p2.sx, p2.sy);
      ctx.stroke();
    });

    // 3D Components
    state.scene.components.forEach(function (c) {
      const isMetal = c.kind === "Connector" || c.part.toUpperCase().indexOf("ESP32") !== -1;
      const isLed = c.kind === "LED";
      const colors = isLed
        ? { top: "#5c7c5c", side1: "#3f5e40", side2: "#6f966e", stroke: "#c8a96e" }
        : isMetal
        ? { top: "#70747a", side1: "#4a4e54", side2: "#5c6066", stroke: "#9a9ea4" }
        : { top: "#24272c", side1: "#181a1e", side2: "#2e3238", stroke: "#8c6d4e" };
      drawBox3D(
        c.x - hw - c.w / 2,
        c.y - hh - c.d / 2,
        b.thickness,
        c.w,
        c.d,
        c.h,
        cx,
        cy,
        colors
      );
    });
  }

  // Mouse Orbit / Pan / Zoom
  canvas.addEventListener("mousedown", function (e) {
    state.dragging = true;
    state.dragButton = e.button;
    state.lastMouse = { x: e.clientX, y: e.clientY };
  });
  window.addEventListener("mouseup", function () { state.dragging = false; });
  window.addEventListener("mousemove", function (e) {
    if (!state.dragging) return;
    const dx = e.clientX - state.lastMouse.x;
    const dy = e.clientY - state.lastMouse.y;
    state.lastMouse = { x: e.clientX, y: e.clientY };
    if (state.dragButton === 2 || e.shiftKey) {
      state.camera.panX += dx;
      state.camera.panY += dy;
    } else {
      state.camera.yaw += dx * 0.008;
      state.camera.pitch = Math.max(-1.4, Math.min(1.4, state.camera.pitch + dy * 0.008));
    }
    renderFrame();
  });
  canvas.addEventListener("contextmenu", function (e) { e.preventDefault(); });
  canvas.addEventListener("wheel", function (e) {
    e.preventDefault();
    state.camera.zoom = Math.max(2.0, Math.min(12.0, state.camera.zoom - e.deltaY * 0.004));
    renderFrame();
  }, { passive: false });

  // View Tabs
  document.querySelectorAll(".cf-tab").forEach(function (tab) {
    tab.addEventListener("click", function () {
      document.querySelectorAll(".cf-tab").forEach(function (t) { t.setAttribute("aria-selected", "false"); });
      tab.setAttribute("aria-selected", "true");
      state.view = tab.getAttribute("data-view");
      const titleMap = {
        code: "Code Focus — Declarative TSX",
        pcb2d: "2D PCB Layout — Copper & Silkscreen",
        view3d: "3D Viewport — Live PCB & Enclosure",
        gerber: "Gerber Preview — RS-274X Factory Layers",
      };
      document.getElementById("viewport-title").textContent = titleMap[state.view];
      renderFrame();
    });
  });

  // Layer Toggles
  function bindToggle(id, key) {
    const el = document.getElementById(id);
    el.addEventListener("click", function () {
      state.layers[key] = !state.layers[key];
      el.setAttribute("aria-pressed", String(state.layers[key]));
      renderFrame();
    });
  }
  bindToggle("tog-front", "front");
  bindToggle("tog-back", "back");
  bindToggle("tog-enclosure", "enclosure");
  document.getElementById("tog-reset").addEventListener("click", function () {
    state.camera = { yaw: -0.62, pitch: 0.68, zoom: 5.2, panX: 0, panY: 0 };
    renderFrame();
  });

  // Parametric Sliders (60fps local update, zero LLM calls)
  function bindSlider(id, valId, key, suffix) {
    const sl = document.getElementById(id);
    sl.addEventListener("input", function () {
      state.enclosureOverride[key] = parseFloat(sl.value);
      document.getElementById(valId).textContent = sl.value + suffix;
      renderFrame();
    });
  }
  bindSlider("sl-wall", "val-wall", "wall", " mm");
  bindSlider("sl-clear", "val-clear", "clearance", " mm");
  bindSlider("sl-explode", "val-explode", "explode", " mm");

  // Theme Toggle
  document.getElementById("btn-theme").addEventListener("click", function (e) {
    const root = document.documentElement;
    const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
    root.setAttribute("data-theme", next);
    e.target.textContent = next === "dark" ? "Light" : "Dark";
    renderFrame();
  });

  // Editor Live Debounce + Undo
  let debounceTimer = null;
  editor.addEventListener("input", function () {
    clearTimeout(debounceTimer);
    debounceTimer = setTimeout(compileCode, 180);
  });
  document.getElementById("btn-undo").addEventListener("click", function () {
    if (state.history.length === 0) return;
    editor.value = state.history.pop();
    document.getElementById("btn-undo").disabled = state.history.length === 0;
    compileCode();
  });

  // Real BYOK AI Prompt Handler (zero hardcoded fallback diffs)
  document.getElementById("prompt-form").addEventListener("submit", async function (e) {
    e.preventDefault();
    const input = document.getElementById("prompt-input");
    const prompt = input.value.trim();
    if (!prompt) return;

    const baseUrl = document.getElementById("provider-select").value;
    const allowLocalOllama = baseUrl.indexOf("127.0.0.1") !== -1;
    const drcIssues = state.scene && state.scene.drc ? state.scene.drc.issues : [];
    const drcSummary = drcIssues.map(function (i) { return "[" + i.code + "] " + i.message; }).join("\n") || "0 errors";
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

  // Parts Search
  document.getElementById("part-search").addEventListener("input", loadParts);
  document.getElementById("chk-basic").addEventListener("change", loadParts);

  // Modals: Guide, Vault, Export JLC
  document.getElementById("btn-guide").addEventListener("click", function () {
    document.getElementById("modal-guide").hidden = false;
  });
  document.getElementById("btn-close-guide").addEventListener("click", function () {
    document.getElementById("modal-guide").hidden = true;
  });

  document.getElementById("btn-vault").addEventListener("click", function () {
    document.getElementById("modal-vault").hidden = false;
  });
  document.getElementById("btn-close-vault").addEventListener("click", function () {
    document.getElementById("modal-vault").hidden = true;
  });
  document.getElementById("btn-clear-vault").addEventListener("click", async function () {
    const baseUrl = document.getElementById("provider-select").value;
    const allowLocalOllama = baseUrl.indexOf("127.0.0.1") !== -1;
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
  document.getElementById("btn-save-vault").addEventListener("click", async function () {
    const baseUrl = document.getElementById("provider-select").value;
    const apiKey = document.getElementById("vault-key-input").value;
    const allowLocalOllama = baseUrl.indexOf("127.0.0.1") !== -1;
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
    document.getElementById("modal-vault").hidden = true;
  });

  document.getElementById("btn-export").addEventListener("click", async function () {
    let data;
    try {
      data = await api.exportJlc(editor.value);
    } catch (err) {
      data = { ok: false, error: String(err) };
    }
    if (!data.ok) {
      document.getElementById("export-summary").textContent = "Export failed: " + (data.error || "unknown error");
      document.getElementById("export-preview").textContent = "";
      document.getElementById("modal-export").hidden = false;
      return;
    }
    document.getElementById("export-summary").textContent =
      "DRC Errors: " + data.drcErrors + " — Ready files: Edge.Cuts.gbr, F.Cu.gbr, B.Cu.gbr, drill.drl, BOM.csv, CPL.csv";
    document.getElementById("export-preview").textContent =
      "=== BOM.csv ===\n" + data.files["BOM.csv"] + "\n=== CPL.csv ===\n" + data.files["CPL.csv"];
    document.getElementById("modal-export").hidden = false;
  });
  document.getElementById("btn-close-export").addEventListener("click", function () {
    document.getElementById("modal-export").hidden = true;
  });

  window.addEventListener("resize", renderFrame);

  // Boot
  compileCode();
  loadParts();
})();
