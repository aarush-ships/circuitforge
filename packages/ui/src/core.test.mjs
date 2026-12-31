import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const srcDir = path.dirname(fileURLToPath(import.meta.url));
const tokensPath = path.join(srcDir, "..", "..", "tokens", "tokens.css");

function parseHex(hex) {
  const clean = hex.replace("#", "");
  const n = parseInt(clean, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
function relLum([r, g, b]) {
  const f = (c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}
function contrast(hexA, hexB) {
  const l1 = relLum(parseHex(hexA));
  const l2 = relLum(parseHex(hexB));
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

test("LCS diff emits minimal hunks without shifting subsequent matching lines", async () => {
  const { computeLineDiff } = await import("./diff.js");
  const oldText = "a\nb\nc\nd";
  const newText = "a\nx\nb\nc\nd";
  const ops = computeLineDiff(oldText, newText);
  const dels = ops.filter((o) => o.type === "del");
  const adds = ops.filter((o) => o.type === "add");
  assert.equal(dels.length, 0, "Inserting one line must not produce deletions");
  assert.equal(adds.length, 1);
  assert.equal(adds[0].text, "x");
});

test("tsxEdit escapes JSX attributes, allocates deterministic unique IDs, and updates Enclosure/Board safely", async () => {
  const { escapeJsxAttr, nextComponentId, buildPartSnippet, insertInsideBoard, upsertEnclosureAttr, updateBoardSize } =
    await import("./tsxEdit.js");

  assert.equal(escapeJsxAttr('A"B<C>D&E'), "A&quot;B&lt;C&gt;D&amp;E");
  const code = `<Board size={[72, 48]} layers={2}>\n  <Resistor id="R1" x={10} y={10} />\n  <Resistor id="R2" x={15} y={10} />\n</Board>`;
  assert.equal(nextComponentId(code, "Resistor"), "R3");
  const snippet = buildPartSnippet(code, {
    category: "LED",
    mpn: 'Green"<Evil>',
    lcsc: "C2297",
    package: "0805",
  });
  assert.match(snippet, /cplVerified="false"/);
  assert.doesNotMatch(snippet, /cplVerified="true"/);
  assert.match(snippet, /&lt;Evil&gt;/);

  const inserted = insertInsideBoard(code, snippet);
  assert.match(inserted, /id="D1"/);
  assert.match(inserted, /<\/Board>/);

  const encUpdated = upsertEnclosureAttr(code, "wall", "2.6");
  assert.match(encUpdated, /<Enclosure wall=\{2\.6\}/);
  const encUpdated2 = upsertEnclosureAttr(encUpdated, "wall", "3.0");
  assert.match(encUpdated2, /wall=\{3\.0\}/);
  assert.equal((encUpdated2.match(/<Enclosure/g) || []).length, 1);

  const resized = updateBoardSize(code, 84, 56);
  assert.match(resized, /size=\{\[84, 56\]\}/);
});

test("circuitJson converts compiled scene into circuit-json entities", async () => {
  const { sceneToCircuitJson } = await import("./circuitJson.js");
  const scene = {
    board: { w: 72, h: 48, thickness: 1.6, layers: 2 },
    components: [
      { id: "R1", kind: "Resistor", part: "10k", lcsc: "C17414", package: "0805", x: 10, y: 12, rot: 0, layer: "top", w: 2, d: 1.25, h: 0.8, pads: [{ x: 9, y: 12, w: 1, h: 1.35, isTht: false, drill: 0 }] },
    ],
    traces: [{ net: "3V3", x1: 9, y1: 12, x2: 20, y2: 12, width: 0.25, layer: "F.Cu" }],
    vias: [{ net: "GND", x: 25, y: 20, drill: 0.3, pad: 0.6 }],
    mountingHoles: [{ x: 4, y: 4, drill: 3.2, pad: 5.2 }],
  };
  const soup = sceneToCircuitJson(scene);
  assert.ok(soup.some((e) => e.type === "pcb_board"));
  assert.ok(soup.some((e) => e.type === "pcb_component"));
  assert.ok(soup.some((e) => e.type === "pcb_smtpad"));
  assert.ok(soup.some((e) => e.type === "pcb_trace"));
  assert.ok(soup.some((e) => e.type === "pcb_via"));
  assert.ok(soup.some((e) => e.type === "pcb_hole"));
});

test("gerberRenderer parses real RS-274X via @tracespace/parser and Excellon drill files", async () => {
  const { parseGerberLayer, parseExcellonDrill } = await import("./gerberRenderer.js");
  const gbr = "G04 test*\n%FSLAX46Y46*%\n%MOMM*%\n%LPD*%\nG01*\n%ADD10C,0.5*%\n%ADD11R,1.0X1.35*%\nD10*\nX6000000Y24000000D02*\nX22000000Y24000000D01*\nD11*\nX15000000Y30000000D03*\nM02*\n";
  const parsed = parseGerberLayer(gbr);
  assert.equal(parsed.segments.length, 1);
  assert.equal(parsed.segments[0].x1, 6);
  assert.equal(parsed.segments[0].y1, 24);
  assert.equal(parsed.flashes.length, 1);
  assert.equal(parsed.flashes[0].shape.type, "rectangle");

  const drl = "M48\n;FILE_FORMAT=3:3\nFMAT,2\nMETRIC,TZ\nT1C0.3500\n%\nG90\nG05\nT1\nX028000Y032000\nM30\n";
  const drills = parseExcellonDrill(drl);
  assert.equal(drills.length, 1);
  assert.equal(drills[0].x, 28);
  assert.equal(drills[0].y, 32);
  assert.equal(drills[0].diameter, 0.35);
});

test("tokens.css meets WCAG AA >= 4.5:1 contrast for dark and light themes", () => {
  const css = fs.readFileSync(tokensPath, "utf8");
  const darkBlock = css.match(/:root\s*\{([\s\S]*?)\}/)[1];
  const lightBlock = css.match(/\[data-theme="light"\]\s*\{([\s\S]*?)\}/)[1];
  const grab = (blk, name) => {
    const m = blk.match(new RegExp(`${name}:\\s*(#[0-9a-fA-F]{6})`));
    assert.ok(m, `Missing token ${name}`);
    return m[1];
  };

  // Dark theme
  const dPanel = grab(darkBlock, "--cf-bg-panel");
  const dCanvas = grab(darkBlock, "--cf-bg-canvas");
  const dMoss = grab(darkBlock, "--cf-accent-moss");
  const dBtnInk = grab(darkBlock, "--cf-btn-primary-ink");
  const dRed = grab(darkBlock, "--cf-alert-red");
  const dMuted = grab(darkBlock, "--cf-ink-muted");
  const dPad = grab(darkBlock, "--cf-pcb-pad");

  assert.ok(contrast(dBtnInk, dMoss) >= 4.5, `Dark CTA contrast ${contrast(dBtnInk, dMoss).toFixed(2)} < 4.5`);
  assert.ok(contrast(dRed, dPanel) >= 4.5, `Dark alert-red contrast ${contrast(dRed, dPanel).toFixed(2)} < 4.5`);
  assert.ok(contrast(dMuted, dPanel) >= 4.5, `Dark muted contrast ${contrast(dMuted, dPanel).toFixed(2)} < 4.5`);
  assert.ok(contrast(dMuted, dCanvas) >= 4.5, `Dark muted on canvas contrast < 4.5`);
  assert.ok(contrast(dPad, "#1e2d24") >= 4.5, `F.Cu trace contrast on mask ${contrast(dPad, "#1e2d24").toFixed(2)} < 4.5`);

  // Light theme
  const lPanel = grab(lightBlock, "--cf-bg-panel");
  const lCanvas = grab(lightBlock, "--cf-bg-canvas");
  const lMuted = grab(lightBlock, "--cf-ink-muted");
  const lMoss = grab(lightBlock, "--cf-accent-moss");
  const lBtnInk = grab(lightBlock, "--cf-btn-primary-ink");

  assert.ok(contrast(lMuted, lPanel) >= 4.5, `Light muted on panel ${contrast(lMuted, lPanel).toFixed(2)} < 4.5`);
  assert.ok(contrast(lMuted, lCanvas) >= 4.5, `Light muted on canvas < 4.5`);
  assert.ok(contrast(lBtnInk, lMoss) >= 4.5, `Light CTA contrast ${contrast(lBtnInk, lMoss).toFixed(2)} < 4.5`);
});

test("gerberRenderer memoizes parsed ASTs and tokens.css guards against Android header overflow", async () => {
  const { parseGerberLayer, parseExcellonDrill } = await import("./gerberRenderer.js");
  const gbr = "G04 cache*\n%FSLAX46Y46*%\n%MOMM*%\n%LPD*%\nG01*\n%ADD10C,0.4*%\nD10*\nX1000000Y2000000D02*\nX5000000Y2000000D01*\nM02*\n";
  const a = parseGerberLayer(gbr);
  const b = parseGerberLayer(gbr);
  assert.equal(a, b, "repeat parseGerberLayer calls must hit LRU cache");

  const drl = "M48\n;FILE_FORMAT=3:3\nFMAT,2\nMETRIC,TZ\nT1C0.3000\n%\nG90\nG05\nT1\nX010000Y010000\nM30\n";
  assert.equal(parseExcellonDrill(drl), parseExcellonDrill(drl), "repeat parseExcellonDrill calls must hit LRU cache");

  const css = fs.readFileSync(tokensPath, "utf8");
  assert.match(css, /@media\s*\(max-width:\s*480px\)/, "must include ultra-narrow phone header breakpoint");
  assert.match(css, /@media\s*\(max-height:\s*520px\)/, "must include phone landscape layout");
  assert.match(css, /grid-template-columns:\s*repeat\(4,\s*minmax\(0,\s*1fr\)\)/, "mobile tabs must fit 4 equal columns");
  assert.match(css, /overscroll-behavior:\s*none/, "must disable pull-to-refresh overscroll in WebViews");
});

