//! Deterministic DRC & JLCDFM validation engine.

use crate::ir::CircuitDoc;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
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
}

const MIN_TRACE_WIDTH_MM: f64 = 0.127; // JLCPCB 5 mil standard minimum
const MIN_VIA_DRILL_MM: f64 = 0.30; // JLCPCB 2-layer standard free via drill
const MIN_ANNULAR_RING_MM: f64 = 0.125; // Prevents the 0.05 mm JLCDFM annular-ring failure
const MIN_ENCLOSURE_CLEARANCE_MM: f64 = 0.5;

fn is_polarized_part(kind: &str, part: &str) -> bool {
    let upper = part.to_uppercase();
    matches!(kind, "IC" | "Connector" | "LED")
        || upper.contains("USB")
        || upper.contains("DIODE")
        || upper.contains("QFN")
        || upper.contains("SOT-23")
        || upper.contains("ESP32")
}

pub fn run_drc(doc: &CircuitDoc) -> DrcReport {
    let mut issues = Vec::new();
    let mut seen_ids = HashSet::new();

    for comp in &doc.components {
        // 1. Duplicate RefDes check
        if !seen_ids.insert(comp.id.clone()) {
            issues.push(DrcIssue {
                code: "DRC-DUP-ID".to_string(),
                severity: Severity::Error,
                target: comp.id.clone(),
                message: format!("Duplicate component designator `{}`", comp.id),
            });
        }

        // 2. Board boundary check (allow USB-C / edge connectors to overhang by 2.5 mm)
        let edge_allowance = if comp.kind == "Connector" { 2.5 } else { 0.0 };
        let half_w = comp.width_mm / 2.0;
        let half_d = comp.depth_mm / 2.0;
        if comp.x_mm - half_w < -edge_allowance
            || comp.x_mm + half_w > doc.board.width_mm + edge_allowance
            || comp.y_mm - half_d < -edge_allowance
            || comp.y_mm + half_d > doc.board.height_mm + edge_allowance
        {
            issues.push(DrcIssue {
                code: "DRC-OUT-OF-BOUNDS".to_string(),
                severity: Severity::Error,
                target: comp.id.clone(),
                message: format!(
                    "Component `{}` at ({:.1}, {:.1}) mm extends outside {}x{} mm board",
                    comp.id, comp.x_mm, comp.y_mm, doc.board.width_mm, doc.board.height_mm
                ),
            });
        }

        // 3. Polarized CPL rotation verification warning (prevents 90/180 deg JLCPCB flips)
        if is_polarized_part(&comp.kind, &comp.part) && !comp.cpl_verified {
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

        // 4. Missing LCSC assignment warning
        if comp.lcsc == "UNASSIGNED" || !comp.lcsc.starts_with('C') {
            issues.push(DrcIssue {
                code: "JLC-LCSC-MISSING".to_string(),
                severity: Severity::Warning,
                target: comp.id.clone(),
                message: format!(
                    "Component `{}` has no valid LCSC part number (Cxxxxx)",
                    comp.id
                ),
            });
        }
    }

    // 5. Trace width & bounds check
    for (i, trace) in doc.traces.iter().enumerate() {
        if trace.width_mm < MIN_TRACE_WIDTH_MM {
            issues.push(DrcIssue {
                code: "JLC-TRACE-WIDTH".to_string(),
                severity: Severity::Error,
                target: format!("Trace#{}({})", i + 1, trace.net),
                message: format!(
                    "Trace width {:.3} mm is below JLCPCB minimum {:.3} mm",
                    trace.width_mm, MIN_TRACE_WIDTH_MM
                ),
            });
        }
        if trace.x1 < 0.0
            || trace.x2 < 0.0
            || trace.y1 < 0.0
            || trace.y2 < 0.0
            || trace.x1 > doc.board.width_mm
            || trace.x2 > doc.board.width_mm
            || trace.y1 > doc.board.height_mm
            || trace.y2 > doc.board.height_mm
        {
            issues.push(DrcIssue {
                code: "DRC-TRACE-BOUNDS".to_string(),
                severity: Severity::Error,
                target: format!("Trace#{}({})", i + 1, trace.net),
                message: "Trace endpoint lies outside board outline".to_string(),
            });
        }
    }

    // 6. Via drill & annular ring check (catches the 0.05 mm annular ring JLCDFM bug)
    for (i, via) in doc.vias.iter().enumerate() {
        let annular_ring = (via.pad_mm - via.drill_mm) / 2.0;
        if via.drill_mm < MIN_VIA_DRILL_MM {
            issues.push(DrcIssue {
                code: "JLC-VIA-DRILL".to_string(),
                severity: Severity::Error,
                target: format!("Via#{}({})", i + 1, via.net),
                message: format!(
                    "Via drill {:.2} mm is below standard 2-layer minimum {:.2} mm",
                    via.drill_mm, MIN_VIA_DRILL_MM
                ),
            });
        }
        if annular_ring < MIN_ANNULAR_RING_MM {
            issues.push(DrcIssue {
                code: "JLC-ANNULAR-RING".to_string(),
                severity: Severity::Error,
                target: format!("Via#{}({})", i + 1, via.net),
                message: format!(
                    "Via annular ring {:.3} mm is below JLCDFM minimum {:.3} mm",
                    annular_ring, MIN_ANNULAR_RING_MM
                ),
            });
        }
    }

    // 7. Enclosure clearance check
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
        let max_comp_h = doc
            .components
            .iter()
            .map(|c| c.height_mm)
            .fold(0.0_f64, f64::max);
        let required_h = doc.board.thickness_mm + max_comp_h + 2.0;
        if doc.enclosure.height_mm < required_h {
            issues.push(DrcIssue {
                code: "CAD-ENC-HEIGHT".to_string(),
                severity: Severity::Error,
                target: "Enclosure".to_string(),
                message: format!(
                    "Enclosure height {:.1} mm cannot fit PCB + tallest part ({:.1} mm needed)",
                    doc.enclosure.height_mm, required_h
                ),
            });
        }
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
    }
}
