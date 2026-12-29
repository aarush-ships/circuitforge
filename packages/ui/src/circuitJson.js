/**
 * Convert CircuitForge compiled scene JSON into standards-compliant `circuit-json` elements.
 * Uses `circuit-json` schema (ISC license) element types.
 */
export function sceneToCircuitJson(scene) {
  if (!scene || !scene.board) return [];
  const b = scene.board;
  const soup = [
    {
      type: "pcb_board",
      pcb_board_id: "pcb_board_0",
      center: { x: b.w / 2, y: b.h / 2 },
      width: b.w,
      height: b.h,
      thickness: b.thickness,
      num_layers: b.layers,
    },
  ];

  (scene.components || []).forEach((c) => {
    soup.push({
      type: "pcb_component",
      pcb_component_id: `pcb_comp_${c.id}`,
      source_component_id: c.id,
      center: { x: c.x, y: c.y },
      layer: c.layer === "bottom" ? "bottom" : "top",
      rotation: c.rot,
      width: c.w,
      height: c.d,
    });
    (c.pads || []).forEach((p, pidx) => {
      if (p.isTht) {
        soup.push({
          type: "pcb_plated_hole",
          pcb_plated_hole_id: `ph_${c.id}_${pidx}`,
          x: p.x,
          y: p.y,
          shape: "circle",
          hole_diameter: p.drill,
          outer_diameter: Math.max(p.w, p.h),
          layers: ["top", "bottom"],
        });
      } else {
        soup.push({
          type: "pcb_smtpad",
          pcb_smtpad_id: `pad_${c.id}_${pidx}`,
          shape: "rect",
          x: p.x,
          y: p.y,
          width: p.w,
          height: p.h,
          layer: c.layer === "bottom" ? "bottom" : "top",
        });
      }
    });
  });

  (scene.traces || []).forEach((t, idx) => {
    const layer = t.layer === "B.Cu" ? "bottom" : t.layer === "F.Cu" ? "top" : t.layer.toLowerCase();
    soup.push({
      type: "pcb_trace",
      pcb_trace_id: `trace_${idx}`,
      source_trace_id: t.net,
      route: [
        { route_type: "wire", x: t.x1, y: t.y1, width: t.width, layer },
        { route_type: "wire", x: t.x2, y: t.y2, width: t.width, layer },
      ],
    });
  });

  (scene.vias || []).forEach((v, idx) => {
    soup.push({
      type: "pcb_via",
      pcb_via_id: `via_${idx}`,
      x: v.x,
      y: v.y,
      hole_diameter: v.drill,
      outer_diameter: v.pad,
      layers: ["top", "bottom"],
    });
  });

  (scene.mountingHoles || []).forEach((m, idx) => {
    soup.push({
      type: "pcb_hole",
      pcb_hole_id: `hole_${idx}`,
      hole_shape: "circle",
      x: m.x,
      y: m.y,
      hole_diameter: m.drill,
    });
  });

  return soup;
}
