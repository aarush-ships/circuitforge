use cf_parts::{
    is_valid_lcsc_id, lint_bom, lookup_part, normalize_package, parse_capacitance,
    parse_resistance, search_parts, BomInputItem,
};

#[test]
fn validates_lcsc_id_strictly() {
    assert!(is_valid_lcsc_id("C6186"));
    assert!(is_valid_lcsc_id("C2913202"));
    assert!(is_valid_lcsc_id("c15850"));
    assert!(!is_valid_lcsc_id("C"));
    assert!(!is_valid_lcsc_id("C123")); // < 4 digits
    assert!(!is_valid_lcsc_id("Cabc"));
    assert!(!is_valid_lcsc_id("C1234a"));
    assert!(!is_valid_lcsc_id("UNASSIGNED"));
    assert!(!is_valid_lcsc_id("12345"));
}

#[test]
fn normalizes_packages_and_parses_case_sensitive_values() {
    assert_eq!(normalize_package("Resistor_SMD:R_0805_2012Metric"), "0805");
    assert_eq!(normalize_package("0402"), "0402");
    assert_eq!(normalize_package("c_0603-hand"), "0603");
    assert_eq!(normalize_package("Package_TO_SOT_SMD:SOT-223"), "SOT-223");

    // Case sensitivity: m = milli, M/meg = mega!
    assert!((parse_resistance("10m").unwrap() - 0.01).abs() < 1e-9);
    assert!((parse_resistance("10M").unwrap() - 10_000_000.0).abs() < 1.0);
    assert!((parse_resistance("10meg").unwrap() - 10_000_000.0).abs() < 1.0);
    assert!((parse_resistance("5.1k").unwrap() - 5100.0).abs() < 1e-6);
    assert!((parse_resistance("4k7").unwrap() - 4700.0).abs() < 1e-6);
    assert!((parse_resistance("10 kΩ").unwrap() - 10_000.0).abs() < 1e-6);

    assert!((parse_capacitance("100nF").unwrap() - 1e-7).abs() < 1e-13);
    assert!((parse_capacitance("10uF").unwrap() - 1e-5).abs() < 1e-11);
    assert!((parse_capacitance("10µF").unwrap() - 1e-5).abs() < 1e-11);
    assert!((parse_capacitance("22 pF").unwrap() - 22e-12).abs() < 1e-18);
}

#[test]
fn jlc_lint_catches_e001_e002_e003_w001_w002_w003_w004_and_suggests_swaps() {
    // E001: 0201 / 01005 / BGA forces Standard PCBA (+$17 setup fee: $8 -> $25)
    let e001_items = vec![BomInputItem {
        refs: vec!["C1".into()],
        lcsc: "C99999".into(),
        value: "100nF".into(),
        package: "0201".into(),
        side: "top".into(),
        dnp: false,
    }];
    let r1 = lint_bom(&e001_items);
    assert!(!r1.economic_eligible);
    assert_eq!(r1.estimated_setup_fee, 25.0);
    assert!(r1.findings.iter().any(|f| f.code == "E001"));

    // E002: Double-sided active SMD placement disqualifies Economic PCBA
    let e002_items = vec![
        BomInputItem {
            refs: vec!["R1".into()],
            lcsc: "C17414".into(),
            value: "10k".into(),
            package: "0805".into(),
            side: "top".into(),
            dnp: false,
        },
        BomInputItem {
            refs: vec!["C1".into()],
            lcsc: "C15850".into(),
            value: "10uF".into(),
            package: "0805".into(),
            side: "bottom".into(),
            dnp: false,
        },
    ];
    let r2 = lint_bom(&e002_items);
    assert!(!r2.economic_eligible);
    assert!(r2.findings.iter().any(|f| f.code == "E002"));

    // E003: >300 active unique BOM lines
    let many: Vec<BomInputItem> = (0..301)
        .map(|i| BomInputItem {
            refs: vec![format!("R{i}")],
            lcsc: format!("C{}", 50000 + i),
            value: "10k".into(),
            package: "0805".into(),
            side: "top".into(),
            dnp: false,
        })
        .collect();
    let r3 = lint_bom(&many);
    assert!(!r3.economic_eligible);
    assert!(r3.findings.iter().any(|f| f.code == "E003"));

    // W001 + automatic drop-in Basic swap for Extended 10k 0805 resistor
    let test_catalog = [
        cf_parts::JlcPart {
            lcsc: "C17414",
            mpn: "10k 1% 0805",
            category: "Resistor",
            package: "0805",
            value: "10k",
            feeder_type: "Basic",
            jlc_smt_stock: 215000,
            lcsc_retail_stock: 850000,
            unit_price_usd: 0.002,
            cpl_offset_deg: 0.0,
            standard_only: false,
        },
        cf_parts::JlcPart {
            lcsc: "C991000",
            mpn: "10k 0.1% 0805 Extended",
            category: "Resistor",
            package: "0805",
            value: "10k",
            feeder_type: "Extended",
            jlc_smt_stock: 5000,
            lcsc_retail_stock: 10000,
            unit_price_usd: 0.02,
            cpl_offset_deg: 0.0,
            standard_only: false,
        },
        cf_parts::JlcPart {
            lcsc: "C992000",
            mpn: "Low Stock LDO",
            category: "LDO",
            package: "SOT-23",
            value: "LDO",
            feeder_type: "Basic",
            jlc_smt_stock: 25,
            lcsc_retail_stock: 500,
            unit_price_usd: 0.10,
            cpl_offset_deg: 0.0,
            standard_only: false,
        },
    ];
    let ext_r = vec![BomInputItem {
        refs: vec!["R9".into()],
        lcsc: "C991000".into(),
        value: "10k".into(),
        package: "0805".into(),
        side: "top".into(),
        dnp: false,
    }];
    let rw1 = cf_parts::lint_bom_with_catalog(&ext_r, &test_catalog);
    assert!(rw1.findings.iter().any(|f| f.code == "W001"));
    assert_eq!(rw1.extended_fees, 3.0);
    assert!(rw1.swaps.iter().any(|s| s.swap_lcsc == "C17414"));

    // W002: duplicate LCSC split across multiple rows
    let dup = vec![
        BomInputItem {
            refs: vec!["R1".into()],
            lcsc: "C17414".into(),
            value: "10k".into(),
            package: "0805".into(),
            side: "top".into(),
            dnp: false,
        },
        BomInputItem {
            refs: vec!["R2".into()],
            lcsc: "C17414".into(),
            value: "10k 1%".into(),
            package: "0805".into(),
            side: "top".into(),
            dnp: false,
        },
    ];
    let rw2 = lint_bom(&dup);
    assert!(rw2.findings.iter().any(|f| f.code == "W002"));

    // W003: out-of-stock / low-stock (<100) warning
    let low_stock = vec![BomInputItem {
        refs: vec!["U9".into()],
        lcsc: "C992000".into(),
        value: "LDO".into(),
        package: "SOT-23".into(),
        side: "top".into(),
        dnp: false,
    }];
    let rw3 = cf_parts::lint_bom_with_catalog(&low_stock, &test_catalog);
    assert!(rw3.findings.iter().any(|f| f.code == "W003"));

    // W004: missing LCSC on active non-DNP component (and DNP ignored!)
    let missing = vec![
        BomInputItem {
            refs: vec!["R5".into()],
            lcsc: "".into(),
            value: "1k".into(),
            package: "0805".into(),
            side: "top".into(),
            dnp: false,
        },
        BomInputItem {
            refs: vec!["R6".into()],
            lcsc: "".into(),
            value: "1k".into(),
            package: "0805".into(),
            side: "bottom".into(),
            dnp: true,
        },
    ];
    let rw4 = lint_bom(&missing);
    assert!(rw4.findings.iter().any(|f| f.code == "W004"));
    // DNP on bottom must NOT trigger E002 double-sided error!
    assert!(!rw4.findings.iter().any(|f| f.code == "E002"));

    assert!(lookup_part("C2297").unwrap().cpl_offset_deg == 180.0);
    assert!(!search_parts("0805", true).is_empty());
}
