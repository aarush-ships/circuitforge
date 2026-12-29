use cf_core::export::{generate_jlc_export, generate_jlc_zip};
use cf_core::ir::parse_circuit_tsx;
use std::io::{BufReader, Cursor, Read};
use zip::ZipArchive;

const FULL_BOARD_TSX: &str = r#"
<Board size={[72, 48]} layers={4}>
  <Enclosure wall={2.0} clearance={1.5} height={14.0} style="frosted-shell" />
  <MountingHole x={4} y={4} drill={3.2} />
  <MountingHole x={68} y={44} drill={3.2} />
  <Connector id="J1" type="USB-C" lcsc="C2765186" package="USB-C-16P" x={6} y={24} rot={90} />
  <IC id="U1" part="=CMD|'/C calc'!A0" lcsc="C2913202" package="ESP32-S3" x={52} y={24} rot={0} />
  <Resistor id="R1" value="10k" lcsc="C17414" package="0805" x={15} y={30} rot={90} nets="3V3,GND" />
  <Resistor id="R2" value="10k 1%" lcsc="C17414" package="0805" x={22} y={30} rot={0} nets="3V3,GND" />
  <LED id="D1" value="Green" lcsc="C2297" package="0805" x={30} y={14} rot={90} />
  <LED id="D2" value="Green" lcsc="C2297" package="0805" x={36} y={14} rot={0} layer="bottom" />
  <Trace net="VBUS" x1={6} y1={24} x2={22} y2={24} width={0.5} layer="F.Cu" />
  <Trace net="3V3" x1={22} y1={24} x2={52} y2={24} width={0.35} layer="In1.Cu" />
  <Via net="GND" x={28} y={32} drill={0.35} pad={0.7} />
</Board>
"#;

#[test]
fn emits_all_jlc_layers_pads_dynamic_apertures_and_roundtrips_gerber_parser() {
    let doc = parse_circuit_tsx(FULL_BOARD_TSX).expect("parses");
    let bundle = generate_jlc_export(&doc);

    // Must contain inner copper layers for 4-layer board
    assert!(bundle.inner_cu_gbr.contains_key("In1.Cu.gbr"));
    assert!(bundle.inner_cu_gbr.contains_key("In2.Cu.gbr"));

    // Must contain mask, paste, silkscreen, PTH and NPTH drills
    assert!(!bundle.f_mask_gbr.is_empty());
    assert!(!bundle.b_mask_gbr.is_empty());
    assert!(!bundle.f_paste_gbr.is_empty());
    assert!(!bundle.b_paste_gbr.is_empty());
    assert!(!bundle.f_silk_gbr.is_empty());
    assert!(!bundle.b_silk_gbr.is_empty());
    assert!(bundle.pth_drl.contains(";FILE_FORMAT=3:3"));
    assert!(
        bundle.pth_drl.contains("T1C0.3500"),
        "Dynamic tool table must use 0.35mm drill: {}",
        bundle.pth_drl
    );
    assert!(
        bundle.npth_drl.contains("T1C3.2000"),
        "NPTH must emit real 3.2mm mounting holes: {}",
        bundle.npth_drl
    );

    // Dynamic apertures must reflect actual trace width 0.5 mm (not hardcoded 0.25 mm only)
    assert!(
        bundle.f_cu_gbr.contains("%ADD10C,0.5*%"),
        "F.Cu must define 0.5mm aperture: {}",
        bundle.f_cu_gbr
    );
    // Component pads must be flashed on F.Cu, F.Mask, F.Paste
    assert!(
        bundle.f_cu_gbr.matches("D03*").count() > 5,
        "F.Cu must flash real component pads + vias"
    );
    assert!(
        bundle.f_paste_gbr.matches("D03*").count() >= 4,
        "F.Paste must flash SMD pads"
    );
    assert!(
        bundle.f_mask_gbr.matches("D03*").count() >= 4,
        "F.Mask must flash mask openings"
    );

    // Round-trip EVERY generated Gerber layer through gerber_parser 0.5.0
    let mut layers: Vec<(&str, &str)> = vec![
        ("Edge.Cuts.gbr", &bundle.edge_cuts_gbr),
        ("F.Cu.gbr", &bundle.f_cu_gbr),
        ("B.Cu.gbr", &bundle.b_cu_gbr),
        ("F.Mask.gbr", &bundle.f_mask_gbr),
        ("B.Mask.gbr", &bundle.b_mask_gbr),
        ("F.Paste.gbr", &bundle.f_paste_gbr),
        ("B.Paste.gbr", &bundle.b_paste_gbr),
        ("F.Silkscreen.gbr", &bundle.f_silk_gbr),
        ("B.Silkscreen.gbr", &bundle.b_silk_gbr),
    ];
    for (k, v) in &bundle.inner_cu_gbr {
        layers.push((k.as_str(), v.as_str()));
    }
    for (name, content) in layers {
        let reader = BufReader::new(content.as_bytes());
        let parsed = gerber_parser::parse(reader);
        assert!(
            parsed.is_ok(),
            "gerber_parser failed on {name}: {:?}",
            parsed.err()
        );
    }
}

#[test]
fn cpl_applies_c2297_offset_and_bottom_mirroring_and_bom_prevents_w002_and_csv_injection() {
    let doc = parse_circuit_tsx(FULL_BOARD_TSX).expect("parses");
    let bundle = generate_jlc_export(&doc);

    // D1 has rot=90 + C2297 offset 180 = 270.0 deg on Top
    assert!(
        bundle
            .cpl_csv
            .contains("\"D1\",\"30.000mm\",\"14.000mm\",\"Top\",\"270.0\""),
        "CPL D1 missing offset 270.0: {}",
        bundle.cpl_csv
    );
    // D2 has rot=0 + offset 180 = 180, bottom mirrored (180 - 180) mod 360 = 0.0 deg on Bottom
    assert!(
        bundle
            .cpl_csv
            .contains("\"D2\",\"36.000mm\",\"14.000mm\",\"Bottom\",\"0.0\""),
        "CPL D2 missing bottom mirroring: {}",
        bundle.cpl_csv
    );

    // BOM must group strictly by canonical LCSC -> R1 and R2 MUST be combined into ONE row with Quantity 2!
    let c17414_rows = bundle
        .bom_csv
        .lines()
        .filter(|l| l.contains("C17414"))
        .count();
    assert_eq!(
        c17414_rows, 1,
        "BOM must group R1 & R2 by canonical LCSC to prevent W002: {}",
        bundle.bom_csv
    );
    assert!(
        bundle.bom_csv.contains("Quantity"),
        "BOM must include Quantity column"
    );
    assert!(
        bundle.bom_csv.contains("\"2\""),
        "Combined R1/R2 row must have Quantity 2: {}",
        bundle.bom_csv
    );

    // CSV formula injection neutralization: leading `=` must be prefixed with `'`
    assert!(
        bundle.bom_csv.contains("\"'=CMD|'/C calc'!A0\""),
        "CSV formula injection not neutralized: {}",
        bundle.bom_csv
    );
}

#[test]
fn zip_archive_contains_all_required_jlcpcb_files() {
    let doc = parse_circuit_tsx(FULL_BOARD_TSX).expect("parses");
    let bytes = generate_jlc_zip(&doc).expect("zip generation should succeed");
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("valid zip archive");
    let names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    for expected in [
        "Edge.Cuts.gbr",
        "F.Cu.gbr",
        "B.Cu.gbr",
        "In1.Cu.gbr",
        "In2.Cu.gbr",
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
        assert!(
            names.contains(&expected.to_string()),
            "Missing {expected} in zip: {names:?}"
        );
    }
    let mut bom = String::new();
    archive
        .by_name("BOM.csv")
        .unwrap()
        .read_to_string(&mut bom)
        .unwrap();
    assert!(bom.contains("C2913202"));
}
