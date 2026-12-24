//! JLCPCB Manufacturing Exporter: RS-274X Gerbers, Excellon Drill, BOM.csv, CPL.csv.

use crate::ir::CircuitDoc;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct JlcExportBundle {
    pub edge_cuts_gbr: String,
    pub f_cu_gbr: String,
    pub b_cu_gbr: String,
    pub drill_drl: String,
    pub bom_csv: String,
    pub cpl_csv: String,
}

fn mm_to_gerber_coord(mm: f64) -> i64 {
    (mm * 1_000_000.0).round() as i64
}

fn gerber_header(layer: &str) -> String {
    format!(
        "G04 CircuitForge RS-274X Layer: {}*\n%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.250000*%\n%ADD11C,0.600000*%\n",
        layer
    )
}

pub fn generate_jlc_export(doc: &CircuitDoc) -> JlcExportBundle {
    // 1. Edge.Cuts.gbr
    let w = mm_to_gerber_coord(doc.board.width_mm);
    let h = mm_to_gerber_coord(doc.board.height_mm);
    let edge_cuts_gbr = format!(
        "{}D10*\nX0Y0D02*\nX{}Y0D01*\nX{}Y{}D01*\nX0Y{}D01*\nX0Y0D01*\nM02*\n",
        gerber_header("Edge.Cuts"),
        w,
        w,
        h,
        h
    );

    // 2. F.Cu.gbr & B.Cu.gbr
    let mut f_cu = gerber_header("F.Cu");
    let mut b_cu = gerber_header("B.Cu");
    f_cu.push_str("D10*\n");
    b_cu.push_str("D10*\n");

    for tr in &doc.traces {
        let cmd = format!(
            "X{}Y{}D02*\nX{}Y{}D01*\n",
            mm_to_gerber_coord(tr.x1),
            mm_to_gerber_coord(tr.y1),
            mm_to_gerber_coord(tr.x2),
            mm_to_gerber_coord(tr.y2),
        );
        if tr.layer.eq_ignore_ascii_case("B.Cu") {
            b_cu.push_str(&cmd);
        } else {
            f_cu.push_str(&cmd);
        }
    }
    f_cu.push_str("D11*\n");
    b_cu.push_str("D11*\n");
    for via in &doc.vias {
        let flash = format!(
            "X{}Y{}D03*\n",
            mm_to_gerber_coord(via.x_mm),
            mm_to_gerber_coord(via.y_mm)
        );
        f_cu.push_str(&flash);
        b_cu.push_str(&flash);
    }
    f_cu.push_str("M02*\n");
    b_cu.push_str("M02*\n");

    // 3. Excellon drill.drl (explicit metric header so tracespace/fab parsers never guess)
    let mut drill_drl = String::from("M48\nMETRIC,TZ\nT1C0.3000\n%\nT1\n");
    for via in &doc.vias {
        drill_drl.push_str(&format!("X{:.3}Y{:.3}\n", via.x_mm, via.y_mm));
    }
    drill_drl.push_str("M30\n");

    // 4. BOM.csv (grouped by LCSC + Part + Package)
    let mut bom_groups: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    for c in &doc.components {
        bom_groups
            .entry((c.part.clone(), c.package.clone(), c.lcsc.clone()))
            .or_default()
            .push(c.id.clone());
    }
    let mut bom_csv = String::from("Comment,Designator,Footprint,LCSC Part #\n");
    for ((part, pkg, lcsc), ids) in bom_groups {
        bom_csv.push_str(&format!(
            "\"{}\",\"{}\",\"{}\",\"{}\"\n",
            part.replace('"', "'"),
            ids.join(","),
            pkg.replace('"', "'"),
            lcsc.replace('"', "'")
        ));
    }

    // 5. CPL.csv (JLCPCB Pick & Place format)
    let mut cpl_csv = String::from("Designator,Mid X,Mid Y,Layer,Rotation\n");
    for c in &doc.components {
        let layer_str = if c.layer.eq_ignore_ascii_case("bottom") {
            "Bottom"
        } else {
            "Top"
        };
        let norm_rot = ((c.rot_deg % 360.0) + 360.0) % 360.0;
        cpl_csv.push_str(&format!(
            "{},{:.3}mm,{:.3}mm,{},{:.1}\n",
            c.id, c.x_mm, c.y_mm, layer_str, norm_rot
        ));
    }

    JlcExportBundle {
        edge_cuts_gbr,
        f_cu_gbr: f_cu,
        b_cu_gbr: b_cu,
        drill_drl,
        bom_csv,
        cpl_csv,
    }
}
