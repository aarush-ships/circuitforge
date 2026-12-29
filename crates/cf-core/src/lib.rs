pub mod drc;
pub mod export;
pub mod ir;
pub mod security;

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TSX: &str = r#"
import { Board, IC, Connector, Resistor, Capacitor, LED, Trace, Via, Enclosure } from '@circuit/core';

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
      <Trace net="VBUS" x1={9.5} y1={24} x2={19} y2={24} width={0.5} layer="F.Cu" />
      <Trace net="3V3" x1={26} y1={24} x2={43} y2={24} width={0.4} layer="F.Cu" />
      <Via net="GND" x={28} y={32} drill={0.3} pad={0.6} />
    </Board>
  );
}
"#;

    #[test]
    fn parses_valid_board_and_passes_drc() {
        let doc = ir::parse_circuit_tsx(SAMPLE_TSX).expect("valid sample should parse");
        assert_eq!(doc.name, "PowerSupply");
        assert_eq!(doc.board.width_mm, 72.0);
        assert_eq!(doc.board.height_mm, 48.0);
        assert_eq!(doc.components.len(), 6);
        assert_eq!(doc.traces.len(), 2);
        assert_eq!(doc.vias.len(), 1);

        let report = drc::run_drc(&doc);
        assert_eq!(
            report.errors, 0,
            "Expected 0 DRC errors, got {:?}",
            report.issues
        );
        // U1 (C2913202) is an Extended feeder part -> jlc-lint W001 must honestly warn!
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.code == "W001" && i.target.contains("U1")),
            "Expected W001 warning for Extended ESP32-S3, got {:?}",
            report.issues
        );
    }

    #[test]
    fn catches_annular_ring_and_duplicate_id_and_bounds() {
        let broken = r#"
<Board size={[40, 30]} layers={2}>
  <Resistor id="R1" value="10k" lcsc="C17414" x={10} y={10} />
  <Resistor id="R1" value="10k" lcsc="C17414" x={45} y={10} />
  <Via net="GND" x={20} y={15} drill={0.2} pad={0.3} />
</Board>
"#;
        let doc = ir::parse_circuit_tsx(broken).expect("parses");
        let report = drc::run_drc(&doc);
        let codes: Vec<&str> = report.issues.iter().map(|i| i.code.as_str()).collect();
        assert!(codes.contains(&"DRC-DUP-ID"));
        assert!(codes.contains(&"DRC-OUT-OF-BOUNDS"));
        assert!(codes.contains(&"JLC-VIA-DRILL"));
        assert!(codes.contains(&"JLC-ANNULAR-RING"));
        assert!(report.errors >= 4);
    }

    #[test]
    fn generates_valid_jlc_gerbers_and_cpl() {
        let doc = ir::parse_circuit_tsx(SAMPLE_TSX).expect("parses");
        let bundle = export::generate_jlc_export(&doc);
        assert!(bundle.edge_cuts_gbr.contains("%FSLAX46Y46*%"));
        assert!(bundle.edge_cuts_gbr.contains("X72000000Y48000000D01*"));
        assert!(bundle.pth_drl.contains("METRIC,TZ"));
        assert!(bundle.bom_csv.contains("C2913202"));
        assert!(bundle
            .cpl_csv
            .contains("\"U1\",\"52.000mm\",\"24.000mm\",\"Top\",\"0.0\""));
    }

    #[test]
    fn blocks_ssrf_and_plaintext_http_except_local_ollama() {
        assert!(security::validate_byok_base_url("https://openrouter.ai/api/v1", false).is_ok());
        assert!(security::validate_byok_base_url("http://openrouter.ai/api/v1", false).is_err());
        assert!(security::validate_byok_base_url("file:///etc/passwd", true).is_err());
        assert!(security::validate_byok_base_url("http://169.254.169.254/latest", true).is_err());
        assert!(security::validate_byok_base_url("http://127.0.0.1:11434/v1", false).is_err());
        assert!(security::validate_byok_base_url("http://127.0.0.1:11434/v1", true).is_ok());
    }

    #[test]
    fn blocks_path_traversal_and_never_echoes_raw_key() {
        let root = std::env::temp_dir().join(format!("cf_core_proj_{}", std::process::id()));
        std::fs::create_dir_all(root.join("boards")).expect("create temp project root");
        assert!(security::sanitize_project_path(&root, "boards/main.tsx").is_ok());
        assert!(security::sanitize_project_path(&root, "../secrets.txt").is_err());
        assert!(security::sanitize_project_path(&root, "/etc/passwd").is_err());
        std::fs::remove_dir_all(&root).expect("cleanup temp project root");

        let secret = "sk-or-v1-CANARY9876543210";
        let fp = security::fingerprint_key(secret);
        assert!(fp.starts_with("sha256:"));
        assert_eq!(fp.len(), 19);
        assert!(!fp.contains("CANARY"));
    }

    #[test]
    fn parses_minified_single_line_tsx_and_catches_drc() {
        let single = r#"<Board size={[40,30]} layers={2}><Via net="GND" x={10} y={10} drill={0.2} pad={0.3} /><IC id="U1" part="ESP32" lcsc="UNASSIGNED" x={20} y={15} /></Board>"#;
        let doc = ir::parse_circuit_tsx(single).expect("single-line TSX must parse");
        assert_eq!(doc.vias.len(), 1);
        assert_eq!(doc.components.len(), 1);
        let report = drc::run_drc(&doc);
        let codes: Vec<&str> = report.issues.iter().map(|i| i.code.as_str()).collect();
        assert!(codes.contains(&"JLC-ANNULAR-RING"));
        assert!(codes.contains(&"JLC-CPL-VERIFY"));
    }
}
