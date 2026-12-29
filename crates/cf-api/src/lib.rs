//! Shared JSON API for CircuitForge.
//!
//! `cf-server` (browser + VS Code) and the Tauri shell (Windows, macOS, Android)
//! both answer the UI through these functions, so every frontend gets identical responses.

use cf_core::ir::footprint_pads;
use cf_core::{drc, export, ir, security};
use cf_parts::search_parts;
use serde::Serialize;
use std::collections::BTreeMap;

/// A JSON body plus the HTTP status `cf-server` should send with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiResponse {
    pub status: u16,
    pub body: String,
}

impl ApiResponse {
    fn ok(body: String) -> Self {
        Self { status: 200, body }
    }
    fn err(status: u16, body: String) -> Self {
        Self { status, body }
    }
    pub fn is_ok(&self) -> bool {
        self.status == 200
    }
}

/// Escape a string for inclusion inside a JSON string literal.
pub fn json_escape(s: &str) -> String {
    let encoded = serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string());
    encoded[1..encoded.len() - 1].to_string()
}

/// Decode an `application/x-www-form-urlencoded` / `encodeURIComponent` value.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Serialize)]
struct PadJson {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    #[serde(rename = "isTht")]
    is_tht: bool,
    drill: f64,
}

#[derive(Serialize)]
struct ComponentJson<'a> {
    id: &'a str,
    kind: &'a str,
    part: &'a str,
    lcsc: &'a str,
    package: &'a str,
    x: f64,
    y: f64,
    rot: f64,
    layer: &'a str,
    w: f64,
    d: f64,
    h: f64,
    #[serde(rename = "cplVerified")]
    cpl_verified: bool,
    dnp: bool,
    nets: &'a [String],
    pads: Vec<PadJson>,
}

fn rotate_pt(x: f64, y: f64, rot_deg: f64) -> (f64, f64) {
    let rad = rot_deg.to_radians();
    let (s, c) = rad.sin_cos();
    (x * c - y * s, x * s + y * c)
}

fn serialize_compile_json(doc: &ir::CircuitDoc, report: &drc::DrcReport) -> String {
    let comps: Vec<ComponentJson<'_>> = doc
        .components
        .iter()
        .map(|c| {
            let pads = footprint_pads(c)
                .into_iter()
                .map(|p| {
                    let (rx, ry) = rotate_pt(p.rel_x, p.rel_y, c.rot_deg);
                    let norm = c.rot_deg.rem_euclid(180.0);
                    let (pw, ph) = if (norm - 90.0).abs() <= 45.0 {
                        (p.h, p.w)
                    } else {
                        (p.w, p.h)
                    };
                    PadJson {
                        x: c.x_mm + rx,
                        y: c.y_mm + ry,
                        w: pw,
                        h: ph,
                        is_tht: p.is_tht,
                        drill: p.drill_mm,
                    }
                })
                .collect();
            ComponentJson {
                id: &c.id,
                kind: &c.kind,
                part: &c.part,
                lcsc: &c.lcsc,
                package: &c.package,
                x: c.x_mm,
                y: c.y_mm,
                rot: c.rot_deg,
                layer: &c.layer,
                w: c.width_mm,
                d: c.depth_mm,
                h: c.height_mm,
                cpl_verified: c.cpl_verified,
                dnp: c.dnp,
                nets: &c.nets,
                pads,
            }
        })
        .collect();

    let traces: Vec<serde_json::Value> = doc
        .traces
        .iter()
        .map(|t| {
            serde_json::json!({
                "net": t.net,
                "x1": t.x1,
                "y1": t.y1,
                "x2": t.x2,
                "y2": t.y2,
                "width": t.width_mm,
                "layer": t.layer,
            })
        })
        .collect();

    let vias: Vec<serde_json::Value> = doc
        .vias
        .iter()
        .map(|v| {
            serde_json::json!({
                "net": v.net,
                "x": v.x_mm,
                "y": v.y_mm,
                "drill": v.drill_mm,
                "pad": v.pad_mm,
            })
        })
        .collect();

    let mounting_holes: Vec<serde_json::Value> = doc
        .mounting_holes
        .iter()
        .map(|m| {
            serde_json::json!({
                "x": m.x_mm,
                "y": m.y_mm,
                "drill": m.drill_mm,
                "pad": m.pad_mm,
            })
        })
        .collect();

    let issues: Vec<serde_json::Value> = report
        .issues
        .iter()
        .map(|iss| {
            let sev = match iss.severity {
                drc::Severity::Error => "error",
                drc::Severity::Warning => "warning",
            };
            serde_json::json!({
                "code": iss.code,
                "severity": sev,
                "target": iss.target,
                "message": iss.message,
            })
        })
        .collect();

    let swaps: Vec<serde_json::Value> = report
        .pcba_lint
        .swaps
        .iter()
        .map(|s| {
            serde_json::json!({
                "refs": s.refs,
                "currentLcsc": s.current_lcsc,
                "value": s.value,
                "package": s.package,
                "swapLcsc": s.swap_lcsc,
                "swapTier": s.swap_tier,
                "swapStock": s.swap_stock,
                "savings": s.savings,
            })
        })
        .collect();

    serde_json::json!({
        "ok": true,
        "name": doc.name,
        "board": {
            "w": doc.board.width_mm,
            "h": doc.board.height_mm,
            "thickness": doc.board.thickness_mm,
            "layers": doc.board.layers,
            "mask": doc.board.mask_color,
        },
        "enclosure": {
            "enabled": doc.enclosure.enabled,
            "wall": doc.enclosure.wall_mm,
            "clearance": doc.enclosure.clearance_mm,
            "height": doc.enclosure.height_mm,
            "style": doc.enclosure.style,
        },
        "components": comps,
        "traces": traces,
        "vias": vias,
        "mountingHoles": mounting_holes,
        "drc": {
            "errors": report.errors,
            "warnings": report.warnings,
            "issues": issues,
            "pcba": {
                "economicEligible": report.pcba_lint.economic_eligible,
                "activeLines": report.pcba_lint.active_lines,
                "estimatedSetupFee": report.pcba_lint.estimated_setup_fee,
                "extendedCount": report.pcba_lint.extended_count,
                "extendedFees": report.pcba_lint.extended_fees,
                "potentialSavings": report.pcba_lint.potential_savings,
                "swaps": swaps,
            }
        }
    })
    .to_string()
}

/// Parse a circuit and run DRC + `jlc-lint`. Mirrors `POST /api/compile`.
pub fn compile(code: &str) -> ApiResponse {
    match ir::parse_circuit_tsx(code) {
        Ok(doc) => {
            let report = drc::run_drc(&doc);
            ApiResponse::ok(serialize_compile_json(&doc, &report))
        }
        Err(err) => ApiResponse::err(
            422,
            serde_json::json!({
                "ok": false,
                "line": err.line,
                "error": err.message,
            })
            .to_string(),
        ),
    }
}

/// Generate full JLCPCB Gerber, Excellon PTH/NPTH, BOM and CPL files. Mirrors `POST /api/export-jlc`.
pub fn export_jlc(code: &str) -> ApiResponse {
    match ir::parse_circuit_tsx(code) {
        Ok(doc) => {
            let report = drc::run_drc(&doc);
            let bundle = export::generate_jlc_export(&doc);
            let files: BTreeMap<String, &str> = bundle.all_files();
            ApiResponse::ok(
                serde_json::json!({
                    "ok": true,
                    "name": doc.name,
                    "drcErrors": report.errors,
                    "drcWarnings": report.warnings,
                    "files": files,
                })
                .to_string(),
            )
        }
        Err(err) => ApiResponse::err(
            422,
            serde_json::json!({
                "ok": false,
                "line": err.line,
                "error": err.message,
            })
            .to_string(),
        ),
    }
}

/// Generate a downloadable JLCPCB ZIP archive. Mirrors `POST /api/export-jlc-zip`.
pub fn export_jlc_zip(code: &str) -> Result<(Vec<u8>, String), ApiResponse> {
    let doc = ir::parse_circuit_tsx(code).map_err(|err| {
        ApiResponse::err(
            422,
            serde_json::json!({ "ok": false, "line": err.line, "error": err.message }).to_string(),
        )
    })?;
    let bytes = export::generate_jlc_zip(&doc).map_err(|e| {
        ApiResponse::err(
            500,
            serde_json::json!({ "ok": false, "error": e }).to_string(),
        )
    })?;
    let safe_name: String = doc
        .name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let filename = format!(
        "{}-jlc.zip",
        if safe_name.is_empty() {
            "circuit"
        } else {
            &safe_name
        }
    );
    Ok((bytes, filename))
}

/// Generate a real ISO-10303-21 STEP solid model. Mirrors `POST /api/export-step`.
pub fn export_step(code: &str) -> Result<(String, String), ApiResponse> {
    let doc = ir::parse_circuit_tsx(code).map_err(|err| {
        ApiResponse::err(
            422,
            serde_json::json!({ "ok": false, "line": err.line, "error": err.message }).to_string(),
        )
    })?;
    let step = cf_cad::export_step(&doc).map_err(|e| {
        ApiResponse::err(
            422,
            serde_json::json!({ "ok": false, "error": e }).to_string(),
        )
    })?;
    let safe_name: String = doc
        .name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let filename = format!(
        "{}.step",
        if safe_name.is_empty() {
            "circuit"
        } else {
            &safe_name
        }
    );
    Ok((step, filename))
}

/// Search the offline JLCPCB/LCSC catalog. Mirrors `GET /api/parts`.
pub fn parts(query: &str, basic_only: bool) -> ApiResponse {
    let hits = search_parts(query, basic_only);
    let list: Vec<serde_json::Value> = hits
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "lcsc": p.lcsc,
                "mpn": p.mpn,
                "category": p.category,
                "package": p.package,
                "value": p.value,
                "feeder": p.feeder_type,
                "jlcStock": p.jlc_smt_stock,
                "lcscStock": p.lcsc_retail_stock,
                "priceUsd": p.unit_price_usd,
                "cplOffset": p.cpl_offset_deg,
            })
        })
        .collect();
    ApiResponse::ok(serde_json::json!({ "parts": list }).to_string())
}

/// Check a BYOK provider URL and key and return the key fingerprint.
pub fn validate_key(
    base_url: &str,
    api_key: &str,
    allow_local_ollama: bool,
) -> Result<String, ApiResponse> {
    if let Err(err) = security::validate_byok_base_url(base_url, allow_local_ollama) {
        return Err(ApiResponse::err(
            400,
            serde_json::json!({ "ok": false, "error": err.0 }).to_string(),
        ));
    }
    if api_key.trim().is_empty() && !allow_local_ollama {
        return Err(ApiResponse::err(
            400,
            serde_json::json!({ "ok": false, "error": "API key cannot be empty" }).to_string(),
        ));
    }
    Ok(if api_key.trim().is_empty() {
        "local-ollama".to_string()
    } else {
        security::fingerprint_key(api_key)
    })
}

/// JSON body for a successful key validation.
pub fn key_ok_json(fingerprint: &str) -> String {
    serde_json::json!({ "ok": true, "fingerprint": fingerprint }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<Board size={[40, 30]} layers={2}>
      <Resistor id="R1" value="1k" lcsc="C21190" package="0603" x={10} y={10} rot={0} />
    </Board>"#;

    #[test]
    fn percent_decode_handles_utf8_and_plus() {
        assert_eq!(percent_decode("ESP32%2DS3+WROOM"), "ESP32-S3 WROOM");
        assert_eq!(percent_decode("%C2%B5F"), "\u{b5}F");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn json_escape_escapes_quotes() {
        assert_eq!(json_escape("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }

    #[test]
    fn compile_returns_full_scene_with_pads_and_pcba_lint() {
        let r = compile(SAMPLE);
        assert!(r.is_ok(), "{}", r.body);
        for key in [
            "\"board\"",
            "\"components\"",
            "\"pads\"",
            "\"traces\"",
            "\"vias\"",
            "\"mountingHoles\"",
            "\"drc\"",
            "\"pcba\"",
        ] {
            assert!(r.body.contains(key), "missing {key} in {}", r.body);
        }
    }

    #[test]
    fn compile_error_is_422() {
        let r = compile("not a circuit");
        assert_eq!(r.status, 422);
        assert!(r.body.starts_with("{\""));
        assert!(r.body.contains("\"ok\":false"));
    }

    #[test]
    fn export_lists_all_jlc_layers_and_drills() {
        let r = export_jlc(SAMPLE);
        assert!(r.is_ok(), "{}", r.body);
        for f in [
            "Edge.Cuts.gbr",
            "F.Cu.gbr",
            "B.Cu.gbr",
            "F.Mask.gbr",
            "B.Mask.gbr",
            "F.Paste.gbr",
            "B.Paste.gbr",
            "F.Silkscreen.gbr",
            "B.Silkscreen.gbr",
            "PTH.drl",
            "NPTH.drl",
            "BOM.csv",
            "CPL.csv",
        ] {
            assert!(r.body.contains(f), "missing {f}");
        }
    }

    #[test]
    fn parts_returns_json_array() {
        let r = parts("ESP32", false);
        assert!(r.body.starts_with("{\"parts\":["));
    }

    #[test]
    fn empty_key_is_rejected_for_cloud_providers() {
        assert!(validate_key("https://openrouter.ai/api/v1", "  ", false).is_err());
    }
}
