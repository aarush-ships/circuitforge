/**
 * Safe, deterministic JSX/TSX editor helpers (no Math.random IDs, no JSX injection,
 * no hardcoded `size={[72, 48]}` or indentation-fragile string hacks).
 */

export function escapeJsxAttr(raw) {
  return String(raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

function prefixForTag(tag) {
  switch (tag) {
    case "Resistor": return "R";
    case "Capacitor": return "C";
    case "LED": return "D";
    case "Connector": return "J";
    case "Header": return "H";
    default: return "U";
  }
}

export function tagForCategory(category) {
  const c = String(category || "").toLowerCase();
  if (c.includes("resistor")) return "Resistor";
  if (c.includes("capacitor")) return "Capacitor";
  if (c.includes("led")) return "LED";
  if (c.includes("connector")) return "Connector";
  if (c.includes("header")) return "Header";
  return "IC";
}

/** Deterministically allocate the lowest unused refdes (e.g., R1 -> R2 -> R3). */
export function nextComponentId(code, tag) {
  const prefix = prefixForTag(tag);
  const used = new Set();
  const re = new RegExp(`\\bid\\s*=\\s*["']${prefix}(\\d+)["']`, "g");
  let m;
  while ((m = re.exec(code)) !== null) {
    used.add(Number.parseInt(m[1], 10));
  }
  let n = 1;
  while (used.has(n)) n += 1;
  return `${prefix}${n}`;
}

/** Build a safe component JSX snippet. Defaults cplVerified to "false". */
export function buildPartSnippet(code, part, x = 36, y = 24) {
  const tag = tagForCategory(part.category);
  const id = nextComponentId(code, tag);
  const mpn = escapeJsxAttr(part.mpn || part.part || tag);
  const lcsc = escapeJsxAttr(part.lcsc || "UNASSIGNED");
  const pkg = escapeJsxAttr(part.package || "0805");
  return `      <${tag} id="${id}" part="${mpn}" lcsc="${lcsc}" package="${pkg}" x={${x}} y={${y}} rot={0} cplVerified="false" />`;
}

/** Insert a JSX snippet immediately before the closing </Board> tag regardless of indentation. */
export function insertInsideBoard(code, snippet) {
  const m = /^([ \t]*)<\/Board>/m.exec(code);
  if (m) {
    const idx = m.index;
    return code.slice(0, idx) + snippet + "\n" + code.slice(idx);
  }
  // Self-closing <Board ... />
  return code.replace(/<Board\b([^>]*?)\/>/, `<Board$1>\n${snippet}\n    </Board>`);
}

/** Update or insert a numeric attribute on <Enclosure ... /> without duplicating the tag. */
export function upsertEnclosureAttr(code, attr, numericVal) {
  const n = Number(numericVal);
  const val = Number.isInteger(n) ? n.toFixed(1) : String(n);
  const encRe = /<Enclosure\b([^>]*?)(\/?)>/;
  const m = encRe.exec(code);
  if (m) {
    const attrs = m[1];
    const selfClose = m[2] || "/";
    const attrRe = new RegExp(`(\\b${attr}\\s*=\\s*)(\\{[^}]*\\}|"[^"]*"|'[^']*')`);
    let nextAttrs;
    if (attrRe.test(attrs)) {
      nextAttrs = attrs.replace(attrRe, `$1{${val}}`);
    } else {
      nextAttrs = `${attrs.trimEnd()} ${attr}={${val}} `;
    }
    return code.slice(0, m.index) + `<Enclosure${nextAttrs}${selfClose}>` + code.slice(m.index + m[0].length);
  }
  const boardOpen = /<Board\b[^>]*>/;
  const bm = boardOpen.exec(code);
  if (!bm || bm[0].endsWith("/>")) return code;
  const insertPos = bm.index + bm[0].length;
  return code.slice(0, insertPos) + `\n      <Enclosure ${attr}={${val}} clearance={1.5} height={14.0} style="frosted-shell" />` + code.slice(insertPos);
}

/** Update Board size={[w, h]} safely via regex instead of literal string replacement. */
export function updateBoardSize(code, w, h) {
  const sizeRe = /(<Board\b[^>]*?\bsize\s*=\s*\{\s*\[\s*)[^,\]]+(\s*,\s*)[^\]]+(\s*\]\s*\})/;
  if (sizeRe.test(code)) {
    return code.replace(sizeRe, `$1${w}$2${h}$3`);
  }
  return code.replace(/<Board\b/, `<Board size={[${w}, ${h}]}`);
}
