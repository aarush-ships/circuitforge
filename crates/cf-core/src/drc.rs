//! Deterministic spatial, electrical, JLCDFM, and `jlc-lint` PCBA validation engine.

use crate::ir::CircuitDoc;
use cf_parts::{is_valid_lcsc_id, lint_bom, BomInputItem, LintResult};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrcIssue {
    pub code: String,
    pub severity: Severity,
    pub target: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrcReport {
    pub errors: usize,
    pub warnings: usize,
    pub issues: Vec<DrcIssue>,
    pub pcba_lint: LintResult,
}

const MIN_TRACE_WIDTH_MM: f64 = 0.127; // JLCPCB 5 mil standard minimum
const MIN_COPPER_CLEARANCE_MM: f64 = 0.127; // JLCPCB 5 mil trace-to-trace clearance
const MIN_EDGE_CLEARANCE_MM: f64 = 0.30; // Board-edge copper clearance
const MIN_VIA_DRILL_MM: f64 = 0.30; // JLCPCB 2-layer standard minimum via drill
const MIN_ANNULAR_RING_MM: f64 = 0.125; // Prevents JLCDFM annular-ring failures
const MIN_ENCLOSURE_CLEARANCE_MM: f64 = 0.50;

fn is_polarized_part(kind: &str, part: &str) -> bool {
    let upper = part.to_ascii_uppercase();
    matches!(kind, "IC" | "Connector" | "LED")
        || upper.contains("USB")
        || upper.contains("DIODE")
        || upper.contains("QFN")
        || upper.contains("SOT-23")
        || upper.contains("ESP32")
}

/// Compute rotated axis-aligned bounding box half-extents (hw, hd).
pub fn rotated_half_extents(w: f64, d: f64, rot_deg: f64) -> (f64, f64) {
    let rad = rot_deg.to_radians();
    let c = rad.cos().abs();
    let s = rad.sin().abs();
    ((w * c + d * s) / 2.0, (w * s + d * c) / 2.0)
}

fn point_to_segment_dist(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f64::EPSILON {
        return ((px - x1).powi(2) + (py - y1).powi(2)).sqrt();
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
}

fn orient(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> f64 {
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn on_segment(ax: f64, ay: f64, bx: f64, by: f64, px: f64, py: f64) -> bool {
    px >= ax.min(bx) - 1e-9
        && px <= ax.max(bx) + 1e-9
        && py >= ay.min(by) - 1e-9
        && py <= ay.max(by) + 1e-9
}

fn segments_intersect(a1: (f64, f64), a2: (f64, f64), b1: (f64, f64), b2: (f64, f64)) -> bool {
    let o1 = orient(a1.0, a1.1, a2.0, a2.1, b1.0, b1.1);
    let o2 = orient(a1.0, a1.1, a2.0, a2.1, b2.0, b2.1);
    let o3 = orient(b1.0, b1.1, b2.0, b2.1, a1.0, a1.1);
    let o4 = orient(b1.0, b1.1, b2.0, b2.1, a2.0, a2.1);
    if ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0))
        && ((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0))
    {
        return true;
    }
    (o1.abs() < 1e-9 && on_segment(a1.0, a1.1, a2.0, a2.1, b1.0, b1.1))
        || (o2.abs() < 1e-9 && on_segment(a1.0, a1.1, a2.0, a2.1, b2.0, b2.1))
        || (o3.abs() < 1e-9 && on_segment(b1.0, b1.1, b2.0, b2.1, a1.0, a1.1))
        || (o4.abs() < 1e-9 && on_segment(b1.0, b1.1, b2.0, b2.1, a2.0, a2.1))
}

fn segment_to_segment_dist(a1: (f64, f64), a2: (f64, f64), b1: (f64, f64), b2: (f64, f64)) -> f64 {
    if segments_intersect(a1, a2, b1, b2) {
        return 0.0;
    }
    point_to_segment_dist(a1.0, a1.1, b1.0, b1.1, b2.0, b2.1)
        .min(point_to_segment_dist(a2.0, a2.1, b1.0, b1.1, b2.0, b2.1))
        .min(point_to_segment_dist(b1.0, b1.1, a1.0, a1.1, a2.0, a2.1))
        .min(point_to_segment_dist(b2.0, b2.1, a1.0, a1.1, a2.0, a2.1))
}

fn layer_allowed_for_stackup(layer: &str, total_layers: u8) -> bool {
    match layer {
        "F.Cu" | "B.Cu" => true,
        "In1.Cu" | "In2.Cu" => total_layers >= 4,
        "In3.Cu" | "In4.Cu" => total_layers >= 6,
        _ => false,
    }
}

pub fn run_drc(doc: &CircuitDoc) -> DrcReport {
    let mut issues = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut net_refs: BTreeMap<String, usize> = BTreeMap::new();

    // 1. Component checks (duplicate ID, rotated AABB bounds, CPL warning, strict LCSC)
    for comp in &doc.components {
        if !seen_ids.insert(comp.id.clone()) {
            issues.push(DrcIssue {
                code: "DRC-DUP-ID".to_string(),
                severity: Severity::Error,
                target: comp.id.clone(),
                message: format!("Duplicate component designator `{}`", comp.id),
            });
        }

        let edge_allowance = if comp.kind == "Connector" { 2.5 } else { 0.0 };
        let (hw, hd) = rotated_half_extents(comp.width_mm, comp.depth_mm, comp.rot_deg);
        if comp.x_mm - hw < -edge_allowance
            || comp.x_mm + hw > doc.board.width_mm + edge_allowance
            || comp.y_mm - hd < -edge_allowance
            || comp.y_mm + hd > doc.board.height_mm + edge_allowance
        {
            issues.push(DrcIssue {
                code: "DRC-OUT-OF-BOUNDS".to_string(),
                severity: Severity::Error,
                target: comp.id.clone(),
                message: format!(
                    "Component `{}` at ({:.1}, {:.1}) mm (rot {:.1} deg) extends outside {}x{} mm board",
                    comp.id, comp.x_mm, comp.y_mm, comp.rot_deg, doc.board.width_mm, doc.board.height_mm
                ),
            });
        }

        if is_polarized_part(&comp.kind, &comp.part) && !comp.cpl_verified && !comp.dnp {
            issues.push(DrcIssue {
                code: "JLC-CPL-VERIFY".to_string(),
                severity: Severity::Warning,
                target: comp.id.clone(),
                message: format!(
                    "Polarized part `{}` ({}) — verify Pin-1 orientation in JLCPCB 3D placement preview",
                    comp.id, comp.part
                ),
            });
        }

        if !comp.dnp && !is_valid_lcsc_id(&comp.lcsc) {
            issues.push(DrcIssue {
                code: "JLC-LCSC-MISSING".to_string(),
                severity: Severity::Warning,
                target: comp.id.clone(),
                message: format!(
                    "Component `{}` has invalid or missing LCSC part number (`{}`; expected ^C\\d{{4,}}$)",
                    comp.id, comp.lcsc
                ),
            });
        }

        for net in &comp.nets {
            if !net.eq_ignore_ascii_case("NC") {
                *net_refs.entry(net.clone()).or_insert(0) += 1;
            }
        }
    }

    // 2. Same-layer component courtyard overlap check
    for i in 0..doc.components.len() {
        let a = &doc.components[i];
        let (ahw, ahd) = rotated_half_extents(a.width_mm, a.depth_mm, a.rot_deg);
        for b in &doc.components[i + 1..] {
            if a.layer != b.layer {
                continue;
            }
            let (bhw, bhd) = rotated_half_extents(b.width_mm, b.depth_mm, b.rot_deg);
            let overlap_x = (a.x_mm - b.x_mm).abs() < (ahw + bhw);
            let overlap_y = (a.y_mm - b.y_mm).abs() < (ahd + bhd);
            if overlap_x && overlap_y {
                issues.push(DrcIssue {
                    code: "DRC-OVERLAP".to_string(),
                    severity: Severity::Error,
                    target: format!("{},{}", a.id, b.id),
                    message: format!(
                        "Component courtyards `{}` and `{}` overlap on {} layer",
                        a.id, b.id, a.layer
                    ),
                });
            }
        }
    }

    // 3. Trace checks (layer count, min width, bounds, edge clearance, shorts & copper clearance)
    for (i, trace) in doc.traces.iter().enumerate() {
        let target = format!("Trace#{}({})", i + 1, trace.net);
        if !layer_allowed_for_stackup(&trace.layer, doc.board.layers) {
            issues.push(DrcIssue {
                code: "DRC-LAYER-COUNT".to_string(),
                severity: Severity::Error,
                target: target.clone(),
                message: format!(
                    "Trace uses `{}` which does not exist on a {}-layer board",
                    trace.layer, doc.board.layers
                ),
            });
        }
        if trace.width_mm < MIN_TRACE_WIDTH_MM {
            issues.push(DrcIssue {
                code: "JLC-TRACE-WIDTH".to_string(),
                severity: Severity::Error,
                target: target.clone(),
                message: format!(
                    "Trace width {:.3} mm is below JLCPCB minimum {:.3} mm",
                    trace.width_mm, MIN_TRACE_WIDTH_MM
                ),
            });
        }
        let hw = trace.width_mm / 2.0;
        let out_of_bounds = trace.x1 - hw < 0.0
            || trace.x2 - hw < 0.0
            || trace.y1 - hw < 0.0
            || trace.y2 - hw < 0.0
            || trace.x1 + hw > doc.board.width_mm
            || trace.x2 + hw > doc.board.width_mm
            || trace.y1 + hw > doc.board.height_mm
            || trace.y2 + hw > doc.board.height_mm;
        if out_of_bounds {
            issues.push(DrcIssue {
                code: "DRC-TRACE-BOUNDS".to_string(),
                severity: Severity::Error,
                target: target.clone(),
                message: "Trace lies outside board outline".to_string(),
            });
        } else {
            let min_edge = (trace.x1 - hw)
                .min(trace.x2 - hw)
                .min(trace.y1 - hw)
                .min(trace.y2 - hw)
                .min(doc.board.width_mm - (trace.x1 + hw))
                .min(doc.board.width_mm - (trace.x2 + hw))
                .min(doc.board.height_mm - (trace.y1 + hw))
                .min(doc.board.height_mm - (trace.y2 + hw));
            if min_edge < MIN_EDGE_CLEARANCE_MM {
                issues.push(DrcIssue {
                    code: "JLC-EDGE-CLEARANCE".to_string(),
                    severity: Severity::Error,
                    target: target.clone(),
                    message: format!(
                        "Trace copper is {:.2} mm from board edge (minimum {:.2} mm)",
                        min_edge, MIN_EDGE_CLEARANCE_MM
                    ),
                });
            }
        }
        *net_refs.entry(trace.net.clone()).or_insert(0) += 1;
    }

    for i in 0..doc.traces.len() {
        let a = &doc.traces[i];
        for (j, b) in doc.traces.iter().enumerate().skip(i + 1) {
            if a.layer != b.layer || a.net == b.net {
                continue;
            }
            let dist =
                segment_to_segment_dist((a.x1, a.y1), (a.x2, a.y2), (b.x1, b.y1), (b.x2, b.y2));
            let touch_thresh = (a.width_mm + b.width_mm) / 2.0;
            if dist < touch_thresh {
                issues.push(DrcIssue {
                    code: "DRC-SHORT".to_string(),
                    severity: Severity::Error,
                    target: format!("Trace#{}<->Trace#{}", i + 1, j + 1),
                    message: format!(
                        "Short circuit between nets `{}` and `{}` on {}",
                        a.net, b.net, a.layer
                    ),
                });
            } else if dist < touch_thresh + MIN_COPPER_CLEARANCE_MM {
                issues.push(DrcIssue {
                    code: "JLC-CLEARANCE".to_string(),
                    severity: Severity::Error,
                    target: format!("Trace#{}<->Trace#{}", i + 1, j + 1),
                    message: format!(
                        "Copper clearance {:.3} mm between `{}` and `{}` on {} is below {:.3} mm",
                        dist - touch_thresh,
                        a.net,
                        b.net,
                        a.layer,
                        MIN_COPPER_CLEARANCE_MM
                    ),
                });
            }
        }
    }

    // 4. Via checks (drill, annular ring, bounds, edge clearance)
    for (i, via) in doc.vias.iter().enumerate() {
        let target = format!("Via#{}({})", i + 1, via.net);
        let annular_ring = (via.pad_mm - via.drill_mm) / 2.0;
        let r = via.pad_mm / 2.0;
        if via.drill_mm < MIN_VIA_DRILL_MM {
            issues.push(DrcIssue {
                code: "JLC-VIA-DRILL".to_string(),
                severity: Severity::Error,
                target: target.clone(),
                message: format!(
                    "Via drill {:.2} mm is below standard minimum {:.2} mm",
                    via.drill_mm, MIN_VIA_DRILL_MM
                ),
            });
        }
        if annular_ring < MIN_ANNULAR_RING_MM {
            issues.push(DrcIssue {
                code: "JLC-ANNULAR-RING".to_string(),
                severity: Severity::Error,
                target: target.clone(),
                message: format!(
                    "Via annular ring {:.3} mm is below JLCDFM minimum {:.3} mm",
                    annular_ring, MIN_ANNULAR_RING_MM
                ),
            });
        }
        if via.x_mm - r < 0.0
            || via.x_mm + r > doc.board.width_mm
            || via.y_mm - r < 0.0
            || via.y_mm + r > doc.board.height_mm
        {
            issues.push(DrcIssue {
                code: "DRC-VIA-BOUNDS".to_string(),
                severity: Severity::Error,
                target: target.clone(),
                message: "Via annular ring extends outside board outline".to_string(),
            });
        } else {
            let min_edge = (via.x_mm - r)
                .min(via.y_mm - r)
                .min(doc.board.width_mm - (via.x_mm + r))
                .min(doc.board.height_mm - (via.y_mm + r));
            if min_edge < MIN_EDGE_CLEARANCE_MM {
                issues.push(DrcIssue {
                    code: "JLC-EDGE-CLEARANCE".to_string(),
                    severity: Severity::Error,
                    target: target.clone(),
                    message: format!(
                        "Via pad is {:.2} mm from board edge (minimum {:.2} mm)",
                        min_edge, MIN_EDGE_CLEARANCE_MM
                    ),
                });
            }
        }
        *net_refs.entry(via.net.clone()).or_insert(0) += 1;
    }

    // 5. Floating net warnings (declared net appearing only once across pins/traces/vias)
    for (net, count) in net_refs {
        if count == 1 && !net.eq_ignore_ascii_case("GND") && !net.eq_ignore_ascii_case("NC") {
            issues.push(DrcIssue {
                code: "DRC-FLOATING-NET".to_string(),
                severity: Severity::Warning,
                target: net.clone(),
                message: format!(
                    "Net `{net}` is connected to only one declared node (possible floating net)"
                ),
            });
        }
    }

    // 6. Enclosure clearance & top+bottom inner cavity height checks (accounting for walls)
    if doc.enclosure.enabled {
        if doc.enclosure.clearance_mm < MIN_ENCLOSURE_CLEARANCE_MM {
            issues.push(DrcIssue {
                code: "CAD-ENC-CLEARANCE".to_string(),
                severity: Severity::Error,
                target: "Enclosure".to_string(),
                message: format!(
                    "Enclosure clearance {:.2} mm is below {:.2} mm print tolerance",
                    doc.enclosure.clearance_mm, MIN_ENCLOSURE_CLEARANCE_MM
                ),
            });
        }
        let max_top_h = doc
            .components
            .iter()
            .filter(|c| c.layer != "bottom")
            .map(|c| c.height_mm)
            .fold(0.0_f64, f64::max);
        let max_bot_h = doc
            .components
            .iter()
            .filter(|c| c.layer == "bottom")
            .map(|c| c.height_mm)
            .fold(0.0_f64, f64::max);
        // Inner cavity between bottom floor (wall_mm) and top lid (wall_mm)
        let inner_cavity_h = doc.enclosure.height_mm - 2.0 * doc.enclosure.wall_mm;
        let required_inner_h = doc.board.thickness_mm + max_top_h + max_bot_h + 1.0;
        if inner_cavity_h < required_inner_h {
            issues.push(DrcIssue {
                code: "CAD-ENC-HEIGHT".to_string(),
                severity: Severity::Error,
                target: "Enclosure".to_string(),
                message: format!(
                    "Enclosure inner cavity {:.1} mm (outer {:.1} - 2*{:.1} wall) cannot fit PCB + top ({:.1}) + bottom ({:.1}) parts ({:.1} mm needed)",
                    inner_cavity_h, doc.enclosure.height_mm, doc.enclosure.wall_mm, max_top_h, max_bot_h, required_inner_h
                ),
            });
        }
    }

    // 7. Integrate `jlc-lint` PCBA rules (group active BOM rows by canonical uppercase LCSC)
    let mut bom_groups: BTreeMap<String, BomInputItem> = BTreeMap::new();
    let mut ungrouped: Vec<BomInputItem> = Vec::new();
    for c in &doc.components {
        let lcsc_norm = c.lcsc.trim().to_ascii_uppercase();
        if is_valid_lcsc_id(&lcsc_norm) {
            let entry = bom_groups
                .entry(lcsc_norm.clone())
                .or_insert_with(|| BomInputItem {
                    refs: Vec::new(),
                    lcsc: lcsc_norm,
                    value: c.part.clone(),
                    package: c.package.clone(),
                    side: c.layer.clone(),
                    dnp: c.dnp,
                });
            if !c.dnp {
                entry.dnp = false;
                if entry.side != c.layer && !entry.refs.is_empty() {
                    // Preserve double-sided placement visibility by emitting a separate item if opposite side
                    ungrouped.push(BomInputItem {
                        refs: vec![c.id.clone()],
                        lcsc: c.lcsc.trim().to_ascii_uppercase(),
                        value: c.part.clone(),
                        package: c.package.clone(),
                        side: c.layer.clone(),
                        dnp: false,
                    });
                    continue;
                }
            }
            entry.refs.push(c.id.clone());
        } else {
            ungrouped.push(BomInputItem {
                refs: vec![c.id.clone()],
                lcsc: String::new(),
                value: c.part.clone(),
                package: c.package.clone(),
                side: c.layer.clone(),
                dnp: c.dnp,
            });
        }
    }
    let mut bom_items: Vec<BomInputItem> = bom_groups.into_values().collect();
    bom_items.extend(ungrouped);

    let pcba_lint = lint_bom(&bom_items);
    for f in &pcba_lint.findings {
        // Avoid duplicating `W002` caused purely by our double-sided split above; keep `E002`!
        if f.code == "W002" {
            continue;
        }
        let sev = if f.severity == "ERROR" {
            Severity::Error
        } else {
            Severity::Warning
        };
        let target = if f.refs.is_empty() {
            f.lcsc.clone()
        } else {
            f.refs.join(",")
        };
        issues.push(DrcIssue {
            code: f.code.clone(),
            severity: sev,
            target,
            message: f.message.clone(),
        });
    }

    let errors = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .count();
    let warnings = issues
        .iter()
        .filter(|i| i.severity == Severity::Warning)
        .count();

    DrcReport {
        errors,
        warnings,
        issues,
        pcba_lint,
    }
}
