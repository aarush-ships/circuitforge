/**
 * Real RS-274X Gerber AST parser (powered by `@tracespace/parser`, MIT)
 * plus strict Excellon drill parser (`;FILE_FORMAT=3:3` / `METRIC,TZ` / `INCH`).
 * Upgraded v2.1:
 * - LRU memoization cache for parsed RS-274X / Excellon layers (instant toggle & zoom)
 * - Optional interactive view transform `{ zoom, panX, panY }` for 2D & Gerber pan/pinch-zoom
 * - Bottom-left `(0, 0)` origin axis indicator consistent across 2D, 3D, Gerber, and STEP
 */
import { createParser } from "@tracespace/parser";

const PARSE_CACHE_MAX = 32;
const gerberCache = new Map();
const excellonCache = new Map();

function cacheGetSet(map, key, compute) {
  if (map.has(key)) return map.get(key);
  const val = compute();
  if (map.size >= PARSE_CACHE_MAX) {
    const oldest = map.keys().next().value;
    map.delete(oldest);
  }
  map.set(key, val);
  return val;
}

function decodeCoord(rawStr, format, zeroSuppression) {
  if (rawStr === undefined || rawStr === null) return null;
  const s = String(rawStr);
  if (s.includes(".")) return Number.parseFloat(s);
  const [intDigits, decDigits] = format || [4, 6];
  const sign = s.startsWith("-") ? -1 : 1;
  const digits = s.replace(/^[+-]/, "");
  const totalLen = intDigits + decDigits;
  const padded = zeroSuppression === "trailing" ? digits.padEnd(totalLen, "0") : digits.padStart(totalLen, "0");
  return sign * (Number.parseInt(padded, 10) / Math.pow(10, decDigits));
}

export function parseGerberLayer(text) {
  const src = String(text || "");
  return cacheGetSet(gerberCache, src, () => {
    const parser = createParser();
    parser.feed(src);
    const tree = parser.results();

    let format = [4, 6];
    let zeroSuppression = "leading";
    let units = "mm";
    let currentTool = null;
    let curX = 0;
    let curY = 0;
    const tools = new Map();
    const segments = [];
    const flashes = [];

    for (const node of tree.children || []) {
      if (node.type === "coordinateFormat") {
        if (node.format) format = node.format;
        if (node.zeroSuppression) zeroSuppression = node.zeroSuppression;
      } else if (node.type === "units") {
        if (node.units) units = node.units;
      } else if (node.type === "toolDefinition") {
        tools.set(node.code, node.shape);
      } else if (node.type === "toolChange") {
        currentTool = tools.get(node.code) || null;
      } else if (node.type === "graphic") {
        const scale = units === "in" ? 25.4 : 1.0;
        const nx = node.coordinates && node.coordinates.x !== undefined
          ? decodeCoord(node.coordinates.x, format, zeroSuppression) * scale
          : curX;
        const ny = node.coordinates && node.coordinates.y !== undefined
          ? decodeCoord(node.coordinates.y, format, zeroSuppression) * scale
          : curY;
        if (node.graphic === "move") {
          curX = nx;
          curY = ny;
        } else if (node.graphic === "segment") {
          segments.push({ x1: curX, y1: curY, x2: nx, y2: ny, shape: currentTool });
          curX = nx;
          curY = ny;
        } else if (node.graphic === "shape") {
          flashes.push({ x: nx, y: ny, shape: currentTool });
          curX = nx;
          curY = ny;
        }
      }
    }

    return { units, segments, flashes, toolCount: tools.size };
  });
}

export function parseExcellonDrill(text) {
  const src = String(text || "");
  return cacheGetSet(excellonCache, src, () => {
    const lines = src.split(/\r?\n/);
    let decDigits = 3;
    let intDigits = 3;
    let scale = 1.0;
    let inHeader = true;
    let activeDiam = null;
    const tools = new Map();
    const hits = [];

    for (const raw of lines) {
      const line = raw.trim();
      if (!line) continue;
      if (line.startsWith(";")) {
        const fm = /FILE_FORMAT=(\d+):(\d+)/i.exec(line);
        if (fm) {
          intDigits = Number.parseInt(fm[1], 10);
          decDigits = Number.parseInt(fm[2], 10);
        }
        continue;
      }
      if (line === "%") {
        inHeader = false;
        continue;
      }
      if (line.startsWith("INCH")) {
        scale = 25.4;
        continue;
      }
      if (line.startsWith("METRIC")) {
        scale = 1.0;
        continue;
      }
      const tDef = /^T(\d+)C([0-9.]+)/i.exec(line);
      if (tDef) {
        tools.set(tDef[1], Number.parseFloat(tDef[2]) * scale);
        continue;
      }
      if (inHeader) continue;
      const tSel = /^T(\d+)$/i.exec(line);
      if (tSel) {
        activeDiam = tools.get(tSel[1]) ?? null;
        continue;
      }
      const coord = /^X([+-]?[0-9.]+)Y([+-]?[0-9.]+)$/i.exec(line);
      if (coord && activeDiam !== null) {
        const x = decodeCoord(coord[1], [intDigits, decDigits], "leading") * scale;
        const y = decodeCoord(coord[2], [intDigits, decDigits], "leading") * scale;
        hits.push({ x, y, diameter: activeDiam });
      }
    }
    return hits;
  });
}

export const GERBER_LAYER_META = [
  { key: "Edge.Cuts.gbr", label: "Edge", color: "#ecebe6", alpha: 1.0 },
  { key: "F.Cu.gbr", label: "F.Cu", color: "#d6b66f", alpha: 0.92 },
  { key: "B.Cu.gbr", label: "B.Cu", color: "#6ea88b", alpha: 0.85 },
  { key: "F.Mask.gbr", label: "F.Mask", color: "#84a98c", alpha: 0.35 },
  { key: "B.Mask.gbr", label: "B.Mask", color: "#52796f", alpha: 0.30 },
  { key: "F.Paste.gbr", label: "F.Paste", color: "#c2c5aa", alpha: 0.60 },
  { key: "B.Paste.gbr", label: "B.Paste", color: "#a4ac86", alpha: 0.50 },
  { key: "F.Silkscreen.gbr", label: "F.Silk", color: "#f5f3ee", alpha: 0.85 },
  { key: "B.Silkscreen.gbr", label: "B.Silk", color: "#b7b7a4", alpha: 0.65 },
  { key: "PTH.drl", label: "PTH", color: "#111214", alpha: 1.0, drill: true },
  { key: "NPTH.drl", label: "NPTH", color: "#111214", alpha: 1.0, drill: true },
];

function drawOriginAxes(ctx, x0, y0) {
  ctx.save();
  ctx.strokeStyle = "rgba(214, 182, 111, 0.72)";
  ctx.fillStyle = "rgba(214, 182, 111, 0.85)";
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  ctx.moveTo(x0, y0);
  ctx.lineTo(x0 + 22, y0);
  ctx.moveTo(x0, y0);
  ctx.lineTo(x0, y0 - 22);
  ctx.stroke();
  ctx.font = "10px monospace";
  ctx.fillText("(0,0)", x0 - 2, y0 + 13);
  ctx.restore();
}

export function renderGerberCanvas(ctx, width, height, board, files, visibleLayers, isLight, view) {
  const vt = view || { zoom: 1, panX: 0, panY: 0 };
  ctx.fillStyle = isLight ? "#f5f3ee" : "#111214";
  ctx.fillRect(0, 0, width, height);

  ctx.strokeStyle = isLight ? "rgba(26,27,25,0.06)" : "rgba(236,235,230,0.05)";
  ctx.lineWidth = 1;
  const gridStep = Math.max(14, 28 * vt.zoom);
  const gxStart = ((vt.panX % gridStep) + gridStep) % gridStep;
  const gyStart = ((vt.panY % gridStep) + gridStep) % gridStep;
  for (let gx = gxStart; gx < width; gx += gridStep) {
    ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, height); ctx.stroke();
  }
  for (let gy = gyStart; gy < height; gy += gridStep) {
    ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(width, gy); ctx.stroke();
  }

  if (!board || !files) return;
  const pad = Math.min(48, Math.min(width, height) * 0.12);
  const baseScale = Math.min((width - pad * 2) / board.w, (height - pad * 2) / board.h);
  const scale = Math.max(0.5, baseScale * vt.zoom);
  const ox = (width - board.w * scale) / 2 + vt.panX;
  const oy = (height - board.h * scale) / 2 + vt.panY;
  const toSx = (x) => ox + x * scale;
  const toSy = (y) => oy + (board.h - y) * scale;

  ctx.fillStyle = isLight ? "#1b241f" : "#141618";
  ctx.fillRect(ox, oy, board.w * scale, board.h * scale);

  for (const meta of GERBER_LAYER_META) {
    if (!visibleLayers[meta.key]) continue;
    const raw = files[meta.key];
    if (!raw) continue;
    ctx.save();
    ctx.globalAlpha = meta.alpha;
    if (meta.drill) {
      const holes = parseExcellonDrill(raw);
      for (const h of holes) {
        ctx.beginPath();
        ctx.arc(toSx(h.x), toSy(h.y), Math.max(1.5, (h.diameter / 2) * scale), 0, Math.PI * 2);
        ctx.fillStyle = isLight ? "#f5f3ee" : "#111214";
        ctx.fill();
        ctx.strokeStyle = meta.key === "PTH.drl" ? "#d6b66f" : "#f06e5e";
        ctx.lineWidth = 1;
        ctx.stroke();
      }
      ctx.restore();
      continue;
    }

    const parsed = parseGerberLayer(raw);
    ctx.strokeStyle = meta.color;
    ctx.fillStyle = meta.color;
    ctx.lineCap = "round";
    for (const seg of parsed.segments) {
      const lw = seg.shape && seg.shape.type === "circle" ? seg.shape.diameter * scale : 1.5;
      ctx.lineWidth = Math.max(1, lw);
      ctx.beginPath();
      ctx.moveTo(toSx(seg.x1), toSy(seg.y1));
      ctx.lineTo(toSx(seg.x2), toSy(seg.y2));
      ctx.stroke();
    }
    for (const fl of parsed.flashes) {
      const sx = toSx(fl.x);
      const sy = toSy(fl.y);
      if (fl.shape && fl.shape.type === "rectangle") {
        const w = fl.shape.xSize * scale;
        const h = fl.shape.ySize * scale;
        ctx.fillRect(sx - w / 2, sy - h / 2, w, h);
      } else {
        const r = ((fl.shape && fl.shape.diameter) || 0.4) * scale / 2;
        ctx.beginPath();
        ctx.arc(sx, sy, Math.max(1, r), 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.restore();
  }
  drawOriginAxes(ctx, ox, oy + board.h * scale);
}

export function render2DPcbCanvas(ctx, width, height, scene, layers, isLight, view) {
  const vt = view || { zoom: 1, panX: 0, panY: 0 };
  ctx.fillStyle = isLight ? "#f5f3ee" : "#111214";
  ctx.fillRect(0, 0, width, height);

  ctx.strokeStyle = isLight ? "rgba(26,27,25,0.06)" : "rgba(236,235,230,0.05)";
  ctx.lineWidth = 1;
  const gridStep = Math.max(14, 28 * vt.zoom);
  const gxStart = ((vt.panX % gridStep) + gridStep) % gridStep;
  const gyStart = ((vt.panY % gridStep) + gridStep) % gridStep;
  for (let gx = gxStart; gx < width; gx += gridStep) {
    ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, height); ctx.stroke();
  }
  for (let gy = gyStart; gy < height; gy += gridStep) {
    ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(width, gy); ctx.stroke();
  }

  if (!scene || !scene.board) return;
  const b = scene.board;
  const pad = Math.min(48, Math.min(width, height) * 0.12);
  const baseScale = Math.min((width - pad * 2) / b.w, (height - pad * 2) / b.h);
  const scale = Math.max(0.5, baseScale * vt.zoom);
  const ox = (width - b.w * scale) / 2 + vt.panX;
  const oy = (height - b.h * scale) / 2 + vt.panY;
  const toSx = (x) => ox + x * scale;
  const toSy = (y) => oy + (b.h - y) * scale;

  ctx.fillStyle = "#1e2d24";
  ctx.strokeStyle = "#d6b66f";
  ctx.lineWidth = 1.5;
  ctx.fillRect(ox, oy, b.w * scale, b.h * scale);
  ctx.strokeRect(ox, oy, b.w * scale, b.h * scale);

  (scene.traces || []).forEach((t) => {
    if (t.layer === "F.Cu" && !layers.front) return;
    if (t.layer === "B.Cu" && !layers.back) return;
    ctx.strokeStyle = t.layer === "F.Cu" ? "#d6b66f" : "#6ea88b";
    ctx.lineWidth = Math.max(2, t.width * scale);
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(toSx(t.x1), toSy(t.y1));
    ctx.lineTo(toSx(t.x2), toSy(t.y2));
    ctx.stroke();
  });

  (scene.mountingHoles || []).forEach((m) => {
    ctx.beginPath();
    ctx.arc(toSx(m.x), toSy(m.y), Math.max(2.5, (m.drill / 2) * scale), 0, Math.PI * 2);
    ctx.fillStyle = isLight ? "#f5f3ee" : "#111214";
    ctx.fill();
    ctx.strokeStyle = "#d6b66f";
    ctx.lineWidth = 1.2;
    ctx.stroke();
  });

  (scene.vias || []).forEach((v) => {
    ctx.beginPath();
    ctx.arc(toSx(v.x), toSy(v.y), Math.max(2, (v.pad / 2) * scale), 0, Math.PI * 2);
    ctx.fillStyle = "#d6b66f";
    ctx.fill();
    ctx.beginPath();
    ctx.arc(toSx(v.x), toSy(v.y), Math.max(1, (v.drill / 2) * scale), 0, Math.PI * 2);
    ctx.fillStyle = "#111214";
    ctx.fill();
  });

  (scene.components || []).forEach((c) => {
    if (c.layer === "top" && !layers.front) return;
    if (c.layer === "bottom" && !layers.back) return;
    (c.pads || []).forEach((p) => {
      ctx.fillStyle = c.layer === "bottom" ? "#6ea88b" : "#d6b66f";
      ctx.fillRect(toSx(p.x) - (p.w * scale) / 2, toSy(p.y) - (p.h * scale) / 2, p.w * scale, p.h * scale);
    });
    ctx.save();
    ctx.translate(toSx(c.x), toSy(c.y));
    ctx.rotate(-(c.rot * Math.PI) / 180);
    ctx.fillStyle = c.layer === "bottom" ? "rgba(38,52,48,0.85)" : "rgba(38,42,49,0.88)";
    ctx.strokeStyle = c.layer === "bottom" ? "#6ea88b" : "#d6b66f";
    ctx.lineWidth = 1;
    ctx.fillRect((-c.w * scale) / 2, (-c.d * scale) / 2, c.w * scale, c.d * scale);
    ctx.strokeRect((-c.w * scale) / 2, (-c.d * scale) / 2, c.w * scale, c.d * scale);
    ctx.restore();

    ctx.fillStyle = "#ecebe6";
    ctx.font = `${Math.max(10, Math.min(13, Math.round(scale * 1.4)))}px monospace`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(c.id, toSx(c.x), toSy(c.y));
  });
  drawOriginAxes(ctx, ox, oy + b.h * scale);
}
