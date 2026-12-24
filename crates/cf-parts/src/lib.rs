//! Offline-first JLCPCB & LCSC component catalog.
//! Explicitly separates JLCPCB SMT Assembly stock from LCSC retail stock.

#[derive(Debug, Clone, PartialEq)]
pub struct JlcPart {
    pub lcsc: &'static str,
    pub mpn: &'static str,
    pub category: &'static str,
    pub package: &'static str,
    pub feeder_type: &'static str, // "Basic", "Preferred", or "Extended"
    pub jlc_smt_stock: u32,
    pub lcsc_retail_stock: u32,
    pub unit_price_usd: f64,
    pub cpl_offset_deg: f64,
}

const CATALOG: &[JlcPart] = &[
    JlcPart {
        lcsc: "C2913202",
        mpn: "ESP32-S3-WROOM-1-N16R8",
        category: "MCU",
        package: "ESP32-S3",
        feeder_type: "Extended",
        jlc_smt_stock: 1420,
        lcsc_retail_stock: 4850,
        unit_price_usd: 3.18,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C2765186",
        mpn: "TYPE-C-31-M-12 (USB-C 16P)",
        category: "Connector",
        package: "USB-C-16P",
        feeder_type: "Basic",
        jlc_smt_stock: 18400,
        lcsc_retail_stock: 92000,
        unit_price_usd: 0.14,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C6186",
        mpn: "AMS1117-3.3",
        category: "LDO Regulator",
        package: "SOT-223",
        feeder_type: "Basic",
        jlc_smt_stock: 42500,
        lcsc_retail_stock: 180000,
        unit_price_usd: 0.04,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C15850",
        mpn: "10uF 16V X5R 0805",
        category: "Capacitor",
        package: "0805",
        feeder_type: "Basic",
        jlc_smt_stock: 124500,
        lcsc_retail_stock: 540000,
        unit_price_usd: 0.008,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C49678",
        mpn: "100nF 50V X7R 0805",
        category: "Capacitor",
        package: "0805",
        feeder_type: "Basic",
        jlc_smt_stock: 310000,
        lcsc_retail_stock: 980000,
        unit_price_usd: 0.004,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C27834",
        mpn: "5.1k 1% 0805 (USB-C CC)",
        category: "Resistor",
        package: "0805",
        feeder_type: "Basic",
        jlc_smt_stock: 89200,
        lcsc_retail_stock: 410000,
        unit_price_usd: 0.002,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C17414",
        mpn: "10k 1% 0805",
        category: "Resistor",
        package: "0805",
        feeder_type: "Basic",
        jlc_smt_stock: 215000,
        lcsc_retail_stock: 850000,
        unit_price_usd: 0.002,
        cpl_offset_deg: 0.0,
    },
    JlcPart {
        lcsc: "C2297",
        mpn: "Emerald Green LED 0805",
        category: "LED",
        package: "0805",
        feeder_type: "Basic",
        jlc_smt_stock: 64300,
        lcsc_retail_stock: 290000,
        unit_price_usd: 0.011,
        cpl_offset_deg: 180.0,
    },
    JlcPart {
        lcsc: "C20917",
        mpn: "AO3401A P-MOSFET",
        category: "MOSFET",
        package: "SOT-23",
        feeder_type: "Basic",
        jlc_smt_stock: 51200,
        lcsc_retail_stock: 210000,
        unit_price_usd: 0.019,
        cpl_offset_deg: 0.0,
    },
];

pub fn search_parts(query: &str, basic_only: bool) -> Vec<&'static JlcPart> {
    let q = query.trim().to_ascii_lowercase();
    CATALOG
        .iter()
        .filter(|p| !basic_only || p.feeder_type == "Basic")
        .filter(|p| {
            if q.is_empty() {
                return true;
            }
            p.lcsc.to_ascii_lowercase().contains(&q)
                || p.mpn.to_ascii_lowercase().contains(&q)
                || p.category.to_ascii_lowercase().contains(&q)
                || p.package.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_jlc_smt_from_lcsc_retail_stock() {
        let hits = search_parts("ESP32", false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].lcsc, "C2913202");
        assert!(hits[0].jlc_smt_stock < hits[0].lcsc_retail_stock);
    }

    #[test]
    fn filters_basic_parts_only() {
        let all_esp = search_parts("ESP32", false);
        let basic_esp = search_parts("ESP32", true);
        assert_eq!(all_esp.len(), 1);
        assert_eq!(basic_esp.len(), 0);
    }
}
