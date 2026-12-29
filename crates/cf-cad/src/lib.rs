//! Parametric solid CAD STEP (ISO 10303-21) exporter using `truck-modeling` and `truck-stepio`.
//! Emits real boundary-representation (B-Rep) solids for the PCB slab and, when enabled,
//! the hollow parametric enclosure base + 4 side walls honoring `wall_mm`, `clearance_mm`, and `height_mm`.

use cf_core::ir::CircuitDoc;
use truck_modeling::{builder, Point3, Solid, Vector3};
use truck_stepio::out::{CompleteStepDisplay, StepModels};

fn make_box(x0: f64, y0: f64, z0: f64, dx: f64, dy: f64, dz: f64) -> Solid {
    let v = builder::vertex(Point3::new(x0, y0, z0));
    let e = builder::tsweep(&v, Vector3::new(dx, 0.0, 0.0));
    let f = builder::tsweep(&e, Vector3::new(0.0, dy, 0.0));
    builder::tsweep(&f, Vector3::new(0.0, 0.0, dz))
}

/// Export the PCB slab and optional hollow parametric enclosure walls as an ISO-10303-21 STEP string.
pub fn export_step(doc: &CircuitDoc) -> Result<String, String> {
    let bw = doc.board.width_mm;
    let bh = doc.board.height_mm;
    let bt = doc.board.thickness_mm;

    if bw <= 0.0 || bh <= 0.0 || bt <= 0.0 {
        return Err("Board dimensions must be positive for STEP export".to_string());
    }

    let mut solids = vec![make_box(0.0, 0.0, 0.0, bw, bh, bt)];

    if doc.enclosure.enabled {
        let w = doc.enclosure.wall_mm;
        let cl = doc.enclosure.clearance_mm;
        let h = doc.enclosure.height_mm;
        if w <= 0.0 || h <= w {
            return Err("Enclosure wall/height dimensions are invalid for STEP export".to_string());
        }
        let ox = -(cl + w);
        let oy = -(cl + w);
        let outer_w = bw + 2.0 * (cl + w);
        let outer_d = bh + 2.0 * (cl + w);
        let base_z = -(cl + w);
        let wall_h = h - w;

        // Floor slab
        solids.push(make_box(ox, oy, base_z, outer_w, outer_d, w));
        // 4 perimeter side walls
        solids.push(make_box(ox, oy, base_z + w, outer_w, w, wall_h));
        solids.push(make_box(
            ox,
            oy + outer_d - w,
            base_z + w,
            outer_w,
            w,
            wall_h,
        ));
        solids.push(make_box(
            ox,
            oy + w,
            base_z + w,
            w,
            outer_d - 2.0 * w,
            wall_h,
        ));
        solids.push(make_box(
            ox + outer_w - w,
            oy + w,
            base_z + w,
            w,
            outer_d - 2.0 * w,
            wall_h,
        ));
    }

    let compressed: Vec<_> = solids.iter().map(|s| s.compress()).collect();
    let header = truck_stepio::out::StepHeaderDescriptor {
        file_name: format!("{}.step", doc.name),
        organization_system: "CircuitForge v2.0".to_string(),
        ..Default::default()
    };
    let models: StepModels<'_, _, _, _> = compressed.iter().collect();
    let display = CompleteStepDisplay::new(models, header);
    Ok(display.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cf_core::ir::parse_circuit_tsx;

    #[test]
    fn exports_real_iso_10303_21_step_solids_for_pcb_and_enclosure() {
        let tsx = r#"
<Board size={[72, 48]} layers={2}>
  <Enclosure wall={2.0} clearance={1.5} height={14.0} />
  <Resistor id="R1" value="10k" lcsc="C17414" package="0805" x={20} y={20} />
</Board>
"#;
        let doc = parse_circuit_tsx(tsx).expect("parse");
        let step = export_step(&doc).expect("STEP export should succeed");
        assert!(step.contains("ISO-10303-21;"), "missing STEP header");
        assert!(step.contains("END-ISO-10303-21;"), "missing STEP footer");
        // 1 PCB slab + 1 floor + 4 perimeter walls = 6 MANIFOLD_SOLID_BREP entities
        let brep_count = step.matches("MANIFOLD_SOLID_BREP").count();
        assert_eq!(brep_count, 6, "Expected 6 B-Rep solids, found {brep_count}");
    }

    #[test]
    fn exports_single_pcb_solid_when_enclosure_disabled() {
        let tsx = r#"
<Board size={[40, 30]} layers={2} enclosure="none">
  <Enclosure enabled={false} wall={2.0} clearance={1.0} height={12.0} />
</Board>
"#;
        let doc = parse_circuit_tsx(tsx).expect("parse");
        let step = export_step(&doc).expect("STEP export");
        assert_eq!(step.matches("MANIFOLD_SOLID_BREP").count(), 1);
    }
}
