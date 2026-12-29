use cf_core::ir::{parse_circuit_tsx, ParseError};

#[test]
fn parses_multiline_tabs_comments_and_quoted_special_chars() {
    let tsx = r#"
import { Board, IC, Resistor, Trace, Via, MountingHole } from '@circuit/core';
// single-line comment with <FakeTag />
/* multi-line block comment
   with <BadTag x={1} /> inside */
export default function MultiLineBoard() {
  return (
    <Board
      size={[80, 50]}
      layers={4}
      enclosure="frosted-shell"
    >
      {/* JSX comment with <Ignored /> */}
      <Enclosure
        wall={2.4}
        clearance={1.2}
        height={16.0}
      />
      <IC
        id="U1"
        part="MCU><CTRL x=9"
        lcsc="C2913202"
        package="0402"
        x={40}
        y={25}
        rot={90}
        layer="front"
      />
      <Resistor
        id="R1"
        value="10k"
        lcsc="C17414"
        package="0402"
        x={20}
        y={20}
        nets="3V3,GND"
      />
      <Trace net="3V3" x1={20} y1={20} x2={40} y2={25} width={0.25} layer="in1.cu" />
      <Via net="GND" x={30} y={30} drill={0.3} pad={0.6} />
      <MountingHole x={4} y={4} drill={3.2} />
    </Board>
  );
}
"#;
    let doc = parse_circuit_tsx(tsx).expect("valid multi-line TSX should parse");
    assert_eq!(doc.name, "MultiLineBoard");
    assert_eq!(doc.board.layers, 4);
    assert_eq!(doc.components.len(), 2);
    assert_eq!(doc.components[0].part, "MCU><CTRL x=9");
    assert_eq!(doc.components[0].layer, "top");
    // Package 0402 must drive default dimensions (1.0 x 0.5 mm), NOT generic IC 7x7 mm!
    assert!((doc.components[0].width_mm - 1.0).abs() < 0.01);
    assert!((doc.components[0].depth_mm - 0.5).abs() < 0.01);
    assert_eq!(doc.components[1].nets, vec!["3V3", "GND"]);
    assert_eq!(doc.traces[0].layer, "In1.Cu");
    assert_eq!(doc.mounting_holes.len(), 1);
    assert_eq!(doc.mounting_holes[0].drill_mm, 3.2);
}

#[test]
fn rejects_unknown_tags_and_unknown_attributes_with_line_number() {
    let unknown_tag = "<Board size={[50, 40]} layers={2}>\n  <MysteryPart id=\"X1\" />\n</Board>";
    let err: ParseError = parse_circuit_tsx(unknown_tag).unwrap_err();
    assert_eq!(err.line, 2);
    assert!(
        err.message.to_lowercase().contains("unknown") || err.message.contains("MysteryPart"),
        "{err}"
    );

    let unknown_attr = "<Board size={[50, 40]} layers={2}>\n  <Resistor id=\"R1\" bogus=\"1\" x={10} y={10} />\n</Board>";
    let err2 = parse_circuit_tsx(unknown_attr).unwrap_err();
    assert_eq!(err2.line, 2);
    assert!(err2.message.contains("bogus"), "{err2}");
}

#[test]
fn rejects_nan_infinity_non_positive_dims_and_extra_size_elements() {
    let cases = [
        "<Board size={[NaN, 40]} layers={2} />",
        "<Board size={[50, Infinity]} layers={2} />",
        "<Board size={[50, 40, 10]} layers={2} />",
        "<Board size={[50, 40]} layers={2}><Resistor id=\"R1\" x={NaN} y={10} /></Board>",
        "<Board size={[50, 40]} layers={2}><Resistor id=\"R1\" x={10} y={10} w={0} /></Board>",
        "<Board size={[50, 40]} layers={2}><Resistor id=\"R1\" x={10} y={10} d={-1} /></Board>",
        "<Board size={[50, 40]} layers={2}><Resistor id=\"R1\" x={10} y={10} h={0} /></Board>",
        "<Board size={[50, 40]} layers={2}><Enclosure wall={0} clearance={1} height={10} /></Board>",
        "<Board size={[50, 40]} layers={2}><Via net=\"GND\" x={10} y={10} drill={0} pad={0.6} /></Board>",
        "<Board size={[50, 40]} layers={2}><Resistor id=\"R1\" x={10} y={10} layer=\"middle\" /></Board>",
        "<Board size={[50, 40]} layers={2}><Resistor id=\"R1,R2\" x={10} y={10} /></Board>",
        "<Board size={[50, 40]} layers={2}><Trace net=\"V\" x1={0} y1={0} x2={10} y2={10} width={0.2} layer=\"bogus\" /></Board>",
    ];
    for src in cases {
        assert!(
            parse_circuit_tsx(src).is_err(),
            "Expected parse error for: {src}"
        );
    }
}

#[test]
fn normalizes_layer_aliases_and_package_dimensions() {
    let src = r#"
<Board size={[60, 40]} layers={2}>
  <Capacitor id="C1" package="0402" x={10} y={10} layer="B.Cu" />
  <Capacitor id="C2" package="0805" x={20} y={10} layer="bot" />
  <Capacitor id="C3" package="1206" x={30} y={10} layer="back" />
  <Trace net="N1" x1={10} y1={10} x2={20} y2={10} width={0.2} layer="bottom" />
</Board>
"#;
    let doc = parse_circuit_tsx(src).unwrap();
    assert_eq!(doc.components[0].layer, "bottom");
    assert_eq!(doc.components[1].layer, "bottom");
    assert_eq!(doc.components[2].layer, "bottom");
    assert!(doc.components[0].width_mm < doc.components[1].width_mm);
    assert!(doc.components[1].width_mm < doc.components[2].width_mm);
    assert_eq!(doc.traces[0].layer, "B.Cu");
}
