//! Shared JSON API for CircuitForge.
//!
//! `cf-server` (browser + VS Code) and the Tauri shell (Windows, macOS, Android)
//! both answer the UI through these functions, so every frontend gets exactly the
//! same response shape.

use cf_core::{drc, export, ir, security};
use cf_parts::search_parts;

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
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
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

fn serialize_compile_json(doc: &ir::CircuitDoc, report: &drc::DrcReport) -> String {
    let mut comps = String::from("[");
    for (i, c) in doc.components.iter().enumerate() {
        if i > 0 {
            comps.push(',');
        }
        comps.push_str(&format!(
            "{{\"id\":\"{}\",\"kind\":\"{}\",\"part\":\"{}\",\"lcsc\":\"{}\",\"package\":\"{}\",\"x\":{:.3},\"y\":{:.3},\"rot\":{:.1},\"layer\":\"{}\",\"w\":{:.2},\"d\":{:.2},\"h\":{:.2},\"cplVerified\":{}}}",
            json_escape(&c.id), json_escape(&c.kind), json_escape(&c.part), json_escape(&c.lcsc),
            json_escape(&c.package), c.x_mm, c.y_mm, c.rot_deg, json_escape(&c.layer),
            c.width_mm, c.depth_mm, c.height_mm, c.cpl_verified
        ));
    }
    comps.push(']');

    let mut traces = String::from("[");
    for (i, t) in doc.traces.iter().enumerate() {
        if i > 0 {
            traces.push(',');
        }
        traces.push_str(&format!(
            "{{\"net\":\"{}\",\"x1\":{:.3},\"y1\":{:.3},\"x2\":{:.3},\"y2\":{:.3},\"width\":{:.3},\"layer\":\"{}\"}}",
            json_escape(&t.net), t.x1, t.y1, t.x2, t.y2, t.width_mm, json_escape(&t.layer)
        ));
    }
    traces.push(']');

    let mut vias = String::from("[");
    for (i, v) in doc.vias.iter().enumerate() {
        if i > 0 {
            vias.push(',');
        }
        vias.push_str(&format!(
            "{{\"net\":\"{}\",\"x\":{:.3},\"y\":{:.3},\"drill\":{:.3},\"pad\":{:.3}}}",
            json_escape(&v.net),
            v.x_mm,
            v.y_mm,
            v.drill_mm,
            v.pad_mm
        ));
    }
    vias.push(']');

    let mut issues = String::from("[");
    for (i, iss) in report.issues.iter().enumerate() {
        if i > 0 {
            issues.push(',');
        }
        let sev = match iss.severity {
            drc::Severity::Error => "error",
            drc::Severity::Warning => "warning",
        };
        issues.push_str(&format!(
            "{{\"code\":\"{}\",\"severity\":\"{}\",\"target\":\"{}\",\"message\":\"{}\"}}",
            json_escape(&iss.code),
            sev,
            json_escape(&iss.target),
            json_escape(&iss.message)
        ));
    }
    issues.push(']');

    format!(
        "{{\"ok\":true,\"name\":\"{}\",\"board\":{{\"w\":{:.2},\"h\":{:.2},\"thickness\":{:.2},\"layers\":{},\"mask\":\"{}\"}},\"enclosure\":{{\"enabled\":{},\"wall\":{:.2},\"clearance\":{:.2},\"height\":{:.2},\"style\":\"{}\"}},\"components\":{},\"traces\":{},\"vias\":{},\"drc\":{{\"errors\":{},\"warnings\":{},\"issues\":{}}}}}",
        json_escape(&doc.name),
        doc.board.width_mm, doc.board.height_mm, doc.board.thickness_mm, doc.board.layers,
        json_escape(&doc.board.mask_color),
        doc.enclosure.enabled, doc.enclosure.wall_mm, doc.enclosure.clearance_mm, doc.enclosure.height_mm,
        json_escape(&doc.enclosure.style),
        comps, traces, vias, report.errors, report.warnings, issues
    )
}

/// Parse a circuit and run DRC. Mirrors `POST /api/compile`.
pub fn compile(code: &str) -> ApiResponse {
    match ir::parse_circuit_tsx(code) {
        Ok(doc) => {
            let report = drc::run_drc(&doc);
            ApiResponse::ok(serialize_compile_json(&doc, &report))
        }
        Err(err) => ApiResponse::err(
            422,
            format!(
                "{{\"ok\":false,\"line\":{},\"error\":\"{}\"}}",
                err.line,
                json_escape(&err.message)
            ),
        ),
    }
}

/// Generate Gerber, drill, BOM and CPL files. Mirrors `POST /api/export-jlc`.
pub fn export_jlc(code: &str) -> ApiResponse {
    match ir::parse_circuit_tsx(code) {
        Ok(doc) => {
            let report = drc::run_drc(&doc);
            let bundle = export::generate_jlc_export(&doc);
            ApiResponse::ok(format!(
                "{{\"ok\":true,\"drcErrors\":{},\"files\":{{\"Edge.Cuts.gbr\":\"{}\",\"F.Cu.gbr\":\"{}\",\"B.Cu.gbr\":\"{}\",\"drill.drl\":\"{}\",\"BOM.csv\":\"{}\",\"CPL.csv\":\"{}\"}}}}",
                report.errors,
                json_escape(&bundle.edge_cuts_gbr),
                json_escape(&bundle.f_cu_gbr),
                json_escape(&bundle.b_cu_gbr),
                json_escape(&bundle.drill_drl),
                json_escape(&bundle.bom_csv),
                json_escape(&bundle.cpl_csv)
            ))
        }
        Err(err) => ApiResponse::err(
            422,
            format!(
                "{{\"ok\":false,\"error\":\"{}\"}}",
                json_escape(&err.message)
            ),
        ),
    }
}

/// Search the offline JLCPCB/LCSC catalog. Mirrors `GET /api/parts`.
/// `query` must already be decoded.
pub fn parts(query: &str, basic_only: bool) -> ApiResponse {
    let hits = search_parts(query, basic_only);
    let mut out = String::from("{\"parts\":[");
    for (i, p) in hits.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"lcsc\":\"{}\",\"mpn\":\"{}\",\"category\":\"{}\",\"package\":\"{}\",\"feeder\":\"{}\",\"jlcStock\":{},\"lcscStock\":{},\"priceUsd\":{:.4},\"cplOffset\":{:.1}}}",
            json_escape(p.lcsc), json_escape(p.mpn), json_escape(p.category), json_escape(p.package),
            json_escape(p.feeder_type), p.jlc_smt_stock, p.lcsc_retail_stock, p.unit_price_usd,
            p.cpl_offset_deg
        ));
    }
    out.push_str("]}");
    ApiResponse::ok(out)
}

/// Check a BYOK provider URL and key and return the key fingerprint.
/// Returns `Err(response)` with the JSON error body when the input is rejected.
pub fn validate_key(
    base_url: &str,
    api_key: &str,
    allow_local_ollama: bool,
) -> Result<String, ApiResponse> {
    if let Err(err) = security::validate_byok_base_url(base_url, allow_local_ollama) {
        return Err(ApiResponse::err(
            400,
            format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&err.0)),
        ));
    }
    if api_key.trim().is_empty() && !allow_local_ollama {
        return Err(ApiResponse::err(
            400,
            "{\"ok\":false,\"error\":\"API key cannot be empty\"}".to_string(),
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
    format!(
        "{{\"ok\":true,\"fingerprint\":\"{}\"}}",
        json_escape(fingerprint)
    )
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
    fn compile_returns_full_scene() {
        let r = compile(SAMPLE);
        assert!(r.is_ok(), "{}", r.body);
        for key in [
            "\"board\"",
            "\"components\"",
            "\"traces\"",
            "\"vias\"",
            "\"drc\"",
        ] {
            assert!(r.body.contains(key), "missing {key} in {}", r.body);
        }
    }

    #[test]
    fn compile_error_is_422() {
        let r = compile("not a circuit");
        assert_eq!(r.status, 422);
        assert!(r.body.starts_with("{\"ok\":false"));
    }

    #[test]
    fn export_lists_all_six_files() {
        let r = export_jlc(SAMPLE);
        assert!(r.is_ok(), "{}", r.body);
        for f in [
            "Edge.Cuts.gbr",
            "F.Cu.gbr",
            "B.Cu.gbr",
            "drill.drl",
            "BOM.csv",
            "CPL.csv",
        ] {
            assert!(r.body.contains(f));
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
