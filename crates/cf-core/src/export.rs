//! JLCPCB Manufacturing Exporter: RS-274X Gerbers (via `gerber-types`), Excellon
//! PTH/NPTH drill files, RFC-4180 formula-safe BOM.csv & CPL.csv, and ZIP archive.

use crate::ir::{footprint_pads, CircuitDoc};
use gerber_types::{
    Aperture, ApertureDefinition, Circle, Command, CoordinateFormat, CoordinateMode,
    CoordinateNumber, Coordinates, DCode, ExtendedCode, FunctionCode, GCode, GerberCode,
    InterpolationMode, Operation, Polarity, Rectangular, Unit, ZeroOmission,
};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MASK_EXPANSION_MM: f64 = 0.10; // +0.05 mm per side solder mask expansion
const SILK_LINE_MM: f64 = 0.12;
const OUTLINE_LINE_MM: f64 = 0.15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JlcExportBundle {
    pub edge_cuts_gbr: String,
    pub f_cu_gbr: String,
    pub b_cu_gbr: String,
    pub inner_cu_gbr: BTreeMap<String, String>,
    pub f_mask_gbr: String,
    pub b_mask_gbr: String,
    pub f_paste_gbr: String,
    pub b_paste_gbr: String,
    pub f_silk_gbr: String,
    pub b_silk_gbr: String,
    pub pth_drl: String,
    pub npth_drl: String,
    pub bom_csv: String,
    pub cpl_csv: String,
}

impl JlcExportBundle {
    pub fn all_files(&self) -> BTreeMap<String, &str> {
        let mut out = BTreeMap::new();
        out.insert("Edge.Cuts.gbr".to_string(), self.edge_cuts_gbr.as_str());
        out.insert("F.Cu.gbr".to_string(), self.f_cu_gbr.as_str());
        out.insert("B.Cu.gbr".to_string(), self.b_cu_gbr.as_str());
        for (name, body) in &self.inner_cu_gbr {
            out.insert(name.clone(), body.as_str());
        }
        out.insert("F.Mask.gbr".to_string(), self.f_mask_gbr.as_str());
        out.insert("B.Mask.gbr".to_string(), self.b_mask_gbr.as_str());
        out.insert("F.Paste.gbr".to_string(), self.f_paste_gbr.as_str());
        out.insert("B.Paste.gbr".to_string(), self.b_paste_gbr.as_str());
        out.insert("F.Silkscreen.gbr".to_string(), self.f_silk_gbr.as_str());
        out.insert("B.Silkscreen.gbr".to_string(), self.b_silk_gbr.as_str());
        out.insert("PTH.drl".to_string(), self.pth_drl.as_str());
        out.insert("NPTH.drl".to_string(), self.npth_drl.as_str());
        out.insert("BOM.csv".to_string(), self.bom_csv.as_str());
        out.insert("CPL.csv".to_string(), self.cpl_csv.as_str());
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ApertureKey {
    Circle(i64),    // diameter in nm (mm * 1_000_000)
    Rect(i64, i64), // (w, h) in nm
}

struct GerberLayerBuilder {
    layer_name: String,
    apertures: BTreeMap<ApertureKey, i32>,
    next_dcode: i32,
    ops: Vec<Command>,
    active_dcode: Option<i32>,
}

impl GerberLayerBuilder {
    fn new(layer_name: &str) -> Self {
        Self {
            layer_name: layer_name.to_string(),
            apertures: BTreeMap::new(),
            next_dcode: 10,
            ops: Vec::new(),
            active_dcode: None,
        }
    }

    fn ensure_circle(&mut self, diameter_mm: f64) -> i32 {
        let d_nm = (diameter_mm.max(0.01) * 1_000_000.0).round() as i64;
        let key = ApertureKey::Circle(d_nm);
        if let Some(&code) = self.apertures.get(&key) {
            return code;
        }
        let code = self.next_dcode;
        self.next_dcode += 1;
        self.apertures.insert(key, code);
        code
    }

    fn ensure_rect(&mut self, w_mm: f64, h_mm: f64) -> i32 {
        let w_nm = (w_mm.max(0.01) * 1_000_000.0).round() as i64;
        let h_nm = (h_mm.max(0.01) * 1_000_000.0).round() as i64;
        let key = ApertureKey::Rect(w_nm, h_nm);
        if let Some(&code) = self.apertures.get(&key) {
            return code;
        }
        let code = self.next_dcode;
        self.next_dcode += 1;
        self.apertures.insert(key, code);
        code
    }

    fn select(&mut self, dcode: i32) {
        if self.active_dcode != Some(dcode) {
            self.ops.push(Command::FunctionCode(FunctionCode::DCode(
                DCode::SelectAperture(dcode),
            )));
            self.active_dcode = Some(dcode);
        }
    }

    fn coords(x_mm: f64, y_mm: f64) -> Coordinates {
        let x = CoordinateNumber::new((x_mm * 1_000_000.0).round() as i64);
        let y = CoordinateNumber::new((y_mm * 1_000_000.0).round() as i64);
        Coordinates::new(
            Some(x),
            Some(y),
            CoordinateFormat::new(ZeroOmission::Leading, CoordinateMode::Absolute, 4, 6),
        )
    }

    fn draw_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, width_mm: f64) {
        let dc = self.ensure_circle(width_mm);
        self.select(dc);
        self.ops.push(Command::FunctionCode(FunctionCode::DCode(
            DCode::Operation(Operation::Move(Some(Self::coords(x1, y1)))),
        )));
        self.ops.push(Command::FunctionCode(FunctionCode::DCode(
            DCode::Operation(Operation::Interpolate(Some(Self::coords(x2, y2)), None)),
        )));
    }

    fn flash_circle(&mut self, x_mm: f64, y_mm: f64, diameter_mm: f64) {
        let dc = self.ensure_circle(diameter_mm);
        self.select(dc);
        self.ops.push(Command::FunctionCode(FunctionCode::DCode(
            DCode::Operation(Operation::Flash(Some(Self::coords(x_mm, y_mm)))),
        )));
    }

    fn flash_rect(&mut self, x_mm: f64, y_mm: f64, w_mm: f64, h_mm: f64) {
        let dc = self.ensure_rect(w_mm, h_mm);
        self.select(dc);
        self.ops.push(Command::FunctionCode(FunctionCode::DCode(
            DCode::Operation(Operation::Flash(Some(Self::coords(x_mm, y_mm)))),
        )));
    }

    fn finish(self) -> String {
        let format = CoordinateFormat::new(ZeroOmission::Leading, CoordinateMode::Absolute, 4, 6);
        let mut cmds: Vec<Command> = vec![
            Command::FunctionCode(FunctionCode::GCode(GCode::Comment(
                gerber_types::CommentContent::String(format!(
                    "CircuitForge v2.0 RS-274X Layer: {}",
                    self.layer_name
                )),
            ))),
            Command::ExtendedCode(ExtendedCode::CoordinateFormat(format)),
            Command::ExtendedCode(ExtendedCode::Unit(Unit::Millimeters)),
            Command::ExtendedCode(ExtendedCode::LoadPolarity(Polarity::Dark)),
            Command::FunctionCode(FunctionCode::GCode(GCode::InterpolationMode(
                InterpolationMode::Linear,
            ))),
        ];

        // Emit aperture definitions sorted by D-code (`D10..`).
        let mut defs: Vec<(i32, ApertureKey)> =
            self.apertures.into_iter().map(|(k, v)| (v, k)).collect();
        defs.sort_by_key(|(code, _)| *code);
        for (code, key) in defs {
            let ap = match key {
                ApertureKey::Circle(d_nm) => {
                    Aperture::Circle(Circle::new(d_nm as f64 / 1_000_000.0))
                }
                ApertureKey::Rect(w_nm, h_nm) => Aperture::Rectangle(Rectangular::new(
                    w_nm as f64 / 1_000_000.0,
                    h_nm as f64 / 1_000_000.0,
                )),
            };
            cmds.push(Command::ExtendedCode(ExtendedCode::ApertureDefinition(
                ApertureDefinition::new(code, ap),
            )));
        }

        cmds.extend(self.ops);
        cmds.push(Command::FunctionCode(FunctionCode::MCode(
            gerber_types::MCode::EndOfFile,
        )));

        let mut buf: Vec<u8> = Vec::with_capacity(1024);
        for cmd in cmds {
            if let Err(e) = cmd.serialize(&mut buf) {
                return format!("G04 SERIALIZATION ERROR: {e}*\nM02*\n");
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }
}

fn rotate_pt(x: f64, y: f64, rot_deg: f64) -> (f64, f64) {
    let rad = rot_deg.to_radians();
    let (s, c) = rad.sin_cos();
    (x * c - y * s, x * s + y * c)
}

fn pad_dims_after_rot(w: f64, h: f64, rot_deg: f64) -> (f64, f64) {
    let norm = rot_deg.rem_euclid(180.0);
    if (norm - 90.0).abs() <= 45.0 {
        (h, w)
    } else {
        (w, h)
    }
}

fn build_excellon(header_comment: &str, holes: &[(f64, f64, f64)]) -> String {
    // Group holes by drill diameter in tenths of micron (0.0001 mm) for stable tool IDs `T1..Tn`.
    let mut by_diam: BTreeMap<i64, Vec<(f64, f64)>> = BTreeMap::new();
    for &(x, y, drill_mm) in holes {
        let key = (drill_mm.max(0.05) * 10_000.0).round() as i64;
        by_diam.entry(key).or_default().push((x, y));
    }

    let mut out = String::new();
    out.push_str("M48\n");
    out.push_str(&format!("; {header_comment}\n"));
    out.push_str(";FILE_FORMAT=3:3\n");
    out.push_str("FMAT,2\n");
    out.push_str("METRIC,TZ\n");

    for (idx, (d_key, _)) in by_diam.iter().enumerate() {
        let tool = idx + 1;
        let diam_mm = *d_key as f64 / 10_000.0;
        out.push_str(&format!("T{tool}C{diam_mm:.4}\n"));
    }
    out.push_str("%\n");
    out.push_str("G90\n");
    out.push_str("G05\n");

    for (idx, (_, pts)) in by_diam.into_iter().enumerate() {
        let tool = idx + 1;
        out.push_str(&format!("T{tool}\n"));
        for (x, y) in pts {
            // Fixed 3:3 integer coordinates matching METRIC,TZ (mm * 1000).
            let xi = (x * 1000.0).round() as i64;
            let yi = (y * 1000.0).round() as i64;
            out.push_str(&format!("X{xi:06}Y{yi:06}\n"));
        }
    }
    out.push_str("M30\n");
    out
}

/// RFC-4180 CSV quote with spreadsheet formula injection neutralization.
pub fn csv_field(raw: &str) -> String {
    let trimmed_start = raw.trim_start_matches(' ');
    let neutralized = if trimmed_start.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    let escaped = neutralized.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

pub fn generate_jlc_export(doc: &CircuitDoc) -> JlcExportBundle {
    // 1. Edge.Cuts.gbr
    let mut edge = GerberLayerBuilder::new("Edge.Cuts");
    let w = doc.board.width_mm;
    let h = doc.board.height_mm;
    edge.draw_line(0.0, 0.0, w, 0.0, OUTLINE_LINE_MM);
    edge.draw_line(w, 0.0, w, h, OUTLINE_LINE_MM);
    edge.draw_line(w, h, 0.0, h, OUTLINE_LINE_MM);
    edge.draw_line(0.0, h, 0.0, 0.0, OUTLINE_LINE_MM);

    // 2. Copper, mask, paste, and silkscreen builders
    let mut f_cu = GerberLayerBuilder::new("F.Cu");
    let mut b_cu = GerberLayerBuilder::new("B.Cu");
    let mut inner_builders: BTreeMap<String, GerberLayerBuilder> = BTreeMap::new();
    if doc.board.layers >= 4 {
        inner_builders.insert("In1.Cu".to_string(), GerberLayerBuilder::new("In1.Cu"));
        inner_builders.insert("In2.Cu".to_string(), GerberLayerBuilder::new("In2.Cu"));
    }
    if doc.board.layers >= 6 {
        inner_builders.insert("In3.Cu".to_string(), GerberLayerBuilder::new("In3.Cu"));
        inner_builders.insert("In4.Cu".to_string(), GerberLayerBuilder::new("In4.Cu"));
    }
    let mut f_mask = GerberLayerBuilder::new("F.Mask");
    let mut b_mask = GerberLayerBuilder::new("B.Mask");
    let mut f_paste = GerberLayerBuilder::new("F.Paste");
    let mut b_paste = GerberLayerBuilder::new("B.Paste");
    let mut f_silk = GerberLayerBuilder::new("F.Silkscreen");
    let mut b_silk = GerberLayerBuilder::new("B.Silkscreen");

    // 3. Emit traces on their normalized copper layers
    for tr in &doc.traces {
        if tr.layer == "B.Cu" {
            b_cu.draw_line(tr.x1, tr.y1, tr.x2, tr.y2, tr.width_mm);
        } else if tr.layer == "F.Cu" {
            f_cu.draw_line(tr.x1, tr.y1, tr.x2, tr.y2, tr.width_mm);
        } else if let Some(inner) = inner_builders.get_mut(&tr.layer) {
            inner.draw_line(tr.x1, tr.y1, tr.x2, tr.y2, tr.width_mm);
        }
    }

    // 4. Emit real component footprint pads on copper, mask, paste, and silkscreen outlines
    let mut pth_holes: Vec<(f64, f64, f64)> = Vec::new();
    for comp in &doc.components {
        let is_bot = comp.layer == "bottom";
        let pads = footprint_pads(comp);
        for (pidx, pad) in pads.iter().enumerate() {
            let (rx, ry) = rotate_pt(pad.rel_x, pad.rel_y, comp.rot_deg);
            let px = comp.x_mm + rx;
            let py = comp.y_mm + ry;
            let (pw, ph) = pad_dims_after_rot(pad.w, pad.h, comp.rot_deg);
            if pad.is_tht {
                f_cu.flash_rect(px, py, pw, ph);
                b_cu.flash_rect(px, py, pw, ph);
                for inner in inner_builders.values_mut() {
                    inner.flash_rect(px, py, pw, ph);
                }
                f_mask.flash_rect(px, py, pw + MASK_EXPANSION_MM, ph + MASK_EXPANSION_MM);
                b_mask.flash_rect(px, py, pw + MASK_EXPANSION_MM, ph + MASK_EXPANSION_MM);
                if pad.drill_mm > 0.0 {
                    pth_holes.push((px, py, pad.drill_mm));
                }
            } else if is_bot {
                b_cu.flash_rect(px, py, pw, ph);
                b_mask.flash_rect(px, py, pw + MASK_EXPANSION_MM, ph + MASK_EXPANSION_MM);
                b_paste.flash_rect(px, py, pw, ph);
            } else {
                f_cu.flash_rect(px, py, pw, ph);
                f_mask.flash_rect(px, py, pw + MASK_EXPANSION_MM, ph + MASK_EXPANSION_MM);
                f_paste.flash_rect(px, py, pw, ph);
            }
            if pidx == 0 {
                // Pin-1 silkscreen dot near first pad
                let (ox, oy) = rotate_pt(pad.rel_x - 0.6, pad.rel_y - 0.6, comp.rot_deg);
                if is_bot {
                    b_silk.flash_circle(comp.x_mm + ox, comp.y_mm + oy, 0.35);
                } else {
                    f_silk.flash_circle(comp.x_mm + ox, comp.y_mm + oy, 0.35);
                }
            }
        }

        // Component courtyard outline on matching silkscreen layer
        let hw = comp.width_mm / 2.0;
        let hd = comp.depth_mm / 2.0;
        let corners = [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)];
        let world: Vec<(f64, f64)> = corners
            .iter()
            .map(|&(cx, cy)| {
                let (rx, ry) = rotate_pt(cx, cy, comp.rot_deg);
                (comp.x_mm + rx, comp.y_mm + ry)
            })
            .collect();
        let silk = if is_bot { &mut b_silk } else { &mut f_silk };
        for i in 0..4 {
            let a = world[i];
            let b = world[(i + 1) % 4];
            silk.draw_line(a.0, a.1, b.0, b.1, SILK_LINE_MM);
        }
    }

    // 5. Emit vias on all copper layers + PTH drill table
    for via in &doc.vias {
        f_cu.flash_circle(via.x_mm, via.y_mm, via.pad_mm);
        b_cu.flash_circle(via.x_mm, via.y_mm, via.pad_mm);
        for inner in inner_builders.values_mut() {
            inner.flash_circle(via.x_mm, via.y_mm, via.pad_mm);
        }
        pth_holes.push((via.x_mm, via.y_mm, via.drill_mm));
    }

    // 6. NPTH mounting holes
    let npth_holes: Vec<(f64, f64, f64)> = doc
        .mounting_holes
        .iter()
        .map(|m| (m.x_mm, m.y_mm, m.drill_mm))
        .collect();

    let pth_drl = build_excellon("CircuitForge PTH Drill (Vias + THT)", &pth_holes);
    let npth_drl = build_excellon("CircuitForge NPTH Drill (Mounting Holes)", &npth_holes);

    let mut inner_cu_gbr = BTreeMap::new();
    for (name, builder) in inner_builders {
        inner_cu_gbr.insert(format!("{name}.gbr"), builder.finish());
    }

    // 7. BOM.csv — grouped STRICTLY by canonical uppercase LCSC (prevents jlc-lint W002)
    // DNP components excluded; Quantity column included; RFC-4180 + formula-safe quoting.
    struct BomAgg {
        comment: String,
        footprint: String,
        ids: Vec<String>,
    }
    let mut bom_by_lcsc: BTreeMap<String, BomAgg> = BTreeMap::new();
    let mut unassigned: Vec<(String, String, String, String)> = Vec::new();
    for c in doc.components.iter().filter(|c| !c.dnp) {
        let lcsc_norm = c.lcsc.trim().to_ascii_uppercase();
        if cf_parts::is_valid_lcsc_id(&lcsc_norm) {
            let entry = bom_by_lcsc.entry(lcsc_norm).or_insert_with(|| BomAgg {
                comment: c.part.clone(),
                footprint: c.package.clone(),
                ids: Vec::new(),
            });
            entry.ids.push(c.id.clone());
        } else {
            unassigned.push((c.part.clone(), c.id.clone(), c.package.clone(), lcsc_norm));
        }
    }

    let mut bom_csv =
        String::from("\"Comment\",\"Designator\",\"Footprint\",\"Quantity\",\"LCSC Part #\"\r\n");
    for (lcsc, agg) in bom_by_lcsc {
        bom_csv.push_str(&format!(
            "{},{},{},{},{}\r\n",
            csv_field(&agg.comment),
            csv_field(&agg.ids.join(",")),
            csv_field(&agg.footprint),
            csv_field(&agg.ids.len().to_string()),
            csv_field(&lcsc),
        ));
    }
    for (part, id, pkg, lcsc) in unassigned {
        bom_csv.push_str(&format!(
            "{},{},{},{},{}\r\n",
            csv_field(&part),
            csv_field(&id),
            csv_field(&pkg),
            csv_field("1"),
            csv_field(&lcsc),
        ));
    }

    // 8. CPL.csv — apply catalog cpl_offset_deg and bottom-side mirroring
    let mut cpl_csv = String::from("\"Designator\",\"Mid X\",\"Mid Y\",\"Layer\",\"Rotation\"\r\n");
    for c in doc.components.iter().filter(|c| !c.dnp) {
        let offset = cf_parts::lookup_part(&c.lcsc)
            .map(|p| p.cpl_offset_deg)
            .unwrap_or(0.0);
        let mut rot = (c.rot_deg + offset).rem_euclid(360.0);
        let is_bot = c.layer == "bottom";
        let layer_str = if is_bot {
            // JLCPCB bottom-side mirroring convention
            rot = (180.0 - rot).rem_euclid(360.0);
            "Bottom"
        } else {
            "Top"
        };
        cpl_csv.push_str(&format!(
            "{},{},{},{},{}\r\n",
            csv_field(&c.id),
            csv_field(&format!("{:.3}mm", c.x_mm)),
            csv_field(&format!("{:.3}mm", c.y_mm)),
            csv_field(layer_str),
            csv_field(&format!("{rot:.1}")),
        ));
    }

    JlcExportBundle {
        edge_cuts_gbr: edge.finish(),
        f_cu_gbr: f_cu.finish(),
        b_cu_gbr: b_cu.finish(),
        inner_cu_gbr,
        f_mask_gbr: f_mask.finish(),
        b_mask_gbr: b_mask.finish(),
        f_paste_gbr: f_paste.finish(),
        b_paste_gbr: b_paste.finish(),
        f_silk_gbr: f_silk.finish(),
        b_silk_gbr: b_silk.finish(),
        pth_drl,
        npth_drl,
        bom_csv,
        cpl_csv,
    }
}

/// Package the complete JLCPCB manufacturing bundle into a downloadable ZIP archive.
pub fn generate_jlc_zip(doc: &CircuitDoc) -> Result<Vec<u8>, String> {
    let bundle = generate_jlc_export(doc);
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in bundle.all_files() {
            zip.start_file(name, opts)
                .map_err(|e| format!("ZIP start_file failed: {e}"))?;
            zip.write_all(body.as_bytes())
                .map_err(|e| format!("ZIP write_all failed: {e}"))?;
        }
        zip.finish()
            .map_err(|e| format!("ZIP finish failed: {e}"))?;
    }
    Ok(cursor.into_inner())
}
