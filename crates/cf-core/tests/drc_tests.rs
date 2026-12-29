use cf_core::drc::{run_drc, Severity};
use cf_core::ir::parse_circuit_tsx;

#[test]
fn detects_rotated_aabb_out_of_bounds_and_via_bounds_and_edge_clearance() {
    // 20x6 mm component centered at (4, 15): at 0 deg it overhangs left (x=-6 < 0); at 90 deg hw=3, hd=10 -> inside!
    let tsx_0 = r#"
<Board size={[30, 30]} layers={2}>
  <IC id="U1" part="WIDE" lcsc="C6186" x={5} y={15} w={16} d={6} h={1.5} rot={0} cplVerified="true" />
  <Via net="GND" x={0.2} y={10} drill={0.3} pad={0.6} />
  <Trace net="V1" x1={2} y1={0.25} x2={20} y2={0.25} width={0.25} layer="F.Cu" />
</Board>
"#;
    let rep0 = run_drc(&parse_circuit_tsx(tsx_0).unwrap());
    let codes0: Vec<&str> = rep0.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(codes0.contains(&"DRC-OUT-OF-BOUNDS"), "{codes0:?}");
    assert!(codes0.contains(&"DRC-VIA-BOUNDS"), "{codes0:?}");
    assert!(codes0.contains(&"JLC-EDGE-CLEARANCE"), "{codes0:?}");

    let tsx_90 = r#"
<Board size={[30, 30]} layers={2}>
  <IC id="U1" part="WIDE" lcsc="C6186" x={5} y={15} w={16} d={6} h={1.5} rot={90} cplVerified="true" />
</Board>
"#;
    let rep90 = run_drc(&parse_circuit_tsx(tsx_90).unwrap());
    let codes90: Vec<&str> = rep90.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(
        !codes90.contains(&"DRC-OUT-OF-BOUNDS"),
        "90 deg rotated part fits inside board: {codes90:?}"
    );
}

#[test]
fn detects_copper_short_clearance_overlap_floating_net_bad_lcsc_and_cavity_height() {
    let tsx = r#"
<Board size={[40, 30]} layers={2}>
  <Enclosure wall={2.0} clearance={1.0} height={10.0} />
  <Resistor id="R1" value="10k" lcsc="Cabc" package="0805" x={10} y={10} h={4.0} layer="top" nets="NET_FLOAT" />
  <Resistor id="R2" value="10k" lcsc="C" package="0805" x={10.5} y={10} h={4.0} layer="bottom" />
  <Resistor id="R3" value="10k" lcsc="C17414" package="0805" x={10.5} y={10} h={2.0} layer="top" />
  <Trace net="A" x1={5} y1={20} x2={25} y2={20} width={0.4} layer="F.Cu" />
  <Trace net="B" x1={15} y1={15} x2={15} y2={25} width={0.4} layer="F.Cu" />
  <Trace net="C" x1={5} y1={25} x2={25} y2={25} width={0.2} layer="F.Cu" />
  <Trace net="D" x1={5} y1={25.25} x2={25} y2={25.25} width={0.2} layer="F.Cu" />
</Board>
"#;
    let rep = run_drc(&parse_circuit_tsx(tsx).unwrap());
    let codes: Vec<&str> = rep.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(
        codes.contains(&"DRC-SHORT"),
        "Crossing nets A/B must short: {codes:?}"
    );
    assert!(
        codes.contains(&"JLC-CLEARANCE"),
        "Close nets C/D must warn/error clearance: {codes:?}"
    );
    assert!(
        codes.contains(&"DRC-OVERLAP"),
        "R1 & R3 overlap on top layer: {codes:?}"
    );
    assert!(
        codes.contains(&"DRC-FLOATING-NET"),
        "NET_FLOAT appears only once: {codes:?}"
    );
    assert!(
        codes.contains(&"JLC-LCSC-MISSING"),
        "Invalid LCSC Cabc / C must fail: {codes:?}"
    );
    assert!(
        codes.contains(&"E002"),
        "Double-sided SMD must trigger jlc-lint E002: {codes:?}"
    );
    // Inner cavity: height 10 - 2*2 wall = 6mm, needed board(1.6) + top(4.0) + bottom(4.0) = 9.6mm
    assert!(
        codes.contains(&"CAD-ENC-HEIGHT"),
        "Top + bottom cavity must fail: {codes:?}"
    );
    assert!(rep
        .issues
        .iter()
        .any(|i| i.code == "DRC-SHORT" && i.severity == Severity::Error));
}
