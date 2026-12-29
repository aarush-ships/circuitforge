//! Offline-first JLCPCB & LCSC component catalog + `jlc-lint` PCBA rules engine.
//! Explicitly separates JLCPCB SMT Assembly stock from LCSC retail stock.

use std::collections::{BTreeMap, HashSet};

pub const ECONOMIC_SETUP_FEE: f64 = 8.00;
pub const STANDARD_SETUP_FEE: f64 = 25.00;
pub const EXTENDED_FEE: f64 = 3.00;
pub const MAX_ECONOMIC_LINES: usize = 300;
pub const LOW_STOCK_THRESHOLD: u32 = 100;
pub const SWAP_MIN_STOCK: u32 = 1000;

#[derive(Debug, Clone, PartialEq)]
pub struct JlcPart {
    pub lcsc: &'static str,
    pub mpn: &'static str,
    pub category: &'static str,
    pub package: &'static str,
    pub value: &'static str,
    pub feeder_type: &'static str, // "Basic", "Preferred", or "Extended"
    pub jlc_smt_stock: u32,
    pub lcsc_retail_stock: u32,
    pub unit_price_usd: f64,
    pub cpl_offset_deg: f64,
    pub standard_only: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BomInputItem {
    pub refs: Vec<String>,
    pub lcsc: String,
    pub value: String,
    pub package: String,
    pub side: String, // "top" or "bottom"
    pub dnp: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LintFinding {
    pub code: String,
    pub severity: String, // "ERROR" or "WARN"
    pub refs: Vec<String>,
    pub lcsc: String,
    pub message: String,
    pub cost_impact: f64,
    pub swap_lcsc: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwapSuggestion {
    pub refs: Vec<String>,
    pub current_lcsc: String,
    pub value: String,
    pub package: String,
    pub swap_lcsc: String,
    pub swap_tier: String,
    pub swap_stock: u32,
    pub savings: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LintResult {
    pub active_lines: usize,
    pub economic_eligible: bool,
    pub extended_count: usize,
    pub extended_fees: f64,
    pub estimated_setup_fee: f64,
    pub potential_savings: f64,
    pub findings: Vec<LintFinding>,
    pub swaps: Vec<SwapSuggestion>,
}

const CATALOG: &[JlcPart] = &[
    JlcPart {
        lcsc: "C2913202",
        mpn: "ESP32-S3-WROOM-1-N16R8",
        category: "MCU",
        package: "ESP32-S3",
        value: "ESP32-S3-WROOM-1",
        feeder_type: "Extended",
        jlc_smt_stock: 1420,
        lcsc_retail_stock: 4850,
        unit_price_usd: 3.18,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
    JlcPart {
        lcsc: "C2765186",
        mpn: "TYPE-C-31-M-12 (USB-C 16P)",
        category: "Connector",
        package: "USB-C-16P",
        value: "USB-C",
        feeder_type: "Basic",
        jlc_smt_stock: 18400,
        lcsc_retail_stock: 92000,
        unit_price_usd: 0.14,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
    JlcPart {
        lcsc: "C6186",
        mpn: "AMS1117-3.3",
        category: "LDO Regulator",
        package: "SOT-223",
        value: "AMS1117-3.3",
        feeder_type: "Basic",
        jlc_smt_stock: 42500,
        lcsc_retail_stock: 180000,
        unit_price_usd: 0.04,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
    JlcPart {
        lcsc: "C15850",
        mpn: "10uF 16V X5R 0805",
        category: "Capacitor",
        package: "0805",
        value: "10uF",
        feeder_type: "Basic",
        jlc_smt_stock: 124500,
        lcsc_retail_stock: 540000,
        unit_price_usd: 0.008,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
    JlcPart {
        lcsc: "C49678",
        mpn: "100nF 50V X7R 0805",
        category: "Capacitor",
        package: "0805",
        value: "100nF",
        feeder_type: "Basic",
        jlc_smt_stock: 310000,
        lcsc_retail_stock: 980000,
        unit_price_usd: 0.004,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
    JlcPart {
        lcsc: "C27834",
        mpn: "5.1k 1% 0805 (USB-C CC)",
        category: "Resistor",
        package: "0805",
        value: "5.1k",
        feeder_type: "Basic",
        jlc_smt_stock: 89200,
        lcsc_retail_stock: 410000,
        unit_price_usd: 0.002,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
    JlcPart {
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
    JlcPart {
        lcsc: "C2297",
        mpn: "Emerald Green LED 0805",
        category: "LED",
        package: "0805",
        value: "Green",
        feeder_type: "Basic",
        jlc_smt_stock: 64300,
        lcsc_retail_stock: 290000,
        unit_price_usd: 0.011,
        cpl_offset_deg: 180.0,
        standard_only: false,
    },
    JlcPart {
        lcsc: "C20917",
        mpn: "AO3401A P-MOSFET",
        category: "MOSFET",
        package: "SOT-23",
        value: "AO3401A",
        feeder_type: "Basic",
        jlc_smt_stock: 51200,
        lcsc_retail_stock: 210000,
        unit_price_usd: 0.019,
        cpl_offset_deg: 0.0,
        standard_only: false,
    },
];

pub fn default_catalog() -> &'static [JlcPart] {
    CATALOG
}

/// Strictly validate an LCSC part identifier against `^C\d{4,}$` (case-insensitive prefix).
pub fn is_valid_lcsc_id(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() < 5 {
        return false;
    }
    let bytes = s.as_bytes();
    (bytes[0] == b'C' || bytes[0] == b'c') && bytes[1..].iter().all(|b| b.is_ascii_digit())
}

pub fn lookup_part(lcsc: &str) -> Option<&'static JlcPart> {
    lookup_part_in(CATALOG, lcsc)
}

pub fn lookup_part_in<'a>(catalog: &'a [JlcPart], lcsc: &str) -> Option<&'a JlcPart> {
    let needle = lcsc.trim();
    catalog.iter().find(|p| p.lcsc.eq_ignore_ascii_case(needle))
}

pub fn search_parts(query: &str, basic_only: bool) -> Vec<&'static JlcPart> {
    let q = query.trim().to_ascii_lowercase();
    CATALOG
        .iter()
        .filter(|p| !basic_only || p.feeder_type == "Basic" || p.feeder_type == "Preferred")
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

/// Normalize footprint / package names into standard JLCPCB codes (ported from `jlc-lint`).
pub fn normalize_package(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let spaced = s.replace(['_', '-', ':', '/'], " ");
    const KNOWN_NUMERIC: &[&str] = &[
        "01005", "0201", "0402", "0603", "0805", "1206", "1210", "2010", "2512",
    ];
    for tok in spaced.split_whitespace() {
        if KNOWN_NUMERIC.contains(&tok) {
            return tok.to_string();
        }
        // Handle `R0805`, `C0603`, etc.
        if tok.len() >= 5 {
            let suffix = &tok[1..];
            if matches!(tok.as_bytes()[0], b'R' | b'r' | b'C' | b'c')
                && KNOWN_NUMERIC.contains(&suffix)
            {
                return suffix.to_string();
            }
        }
    }
    if let Some((_, rhs)) = s.split_once(':') {
        return rhs.trim().to_ascii_uppercase();
    }
    s.to_ascii_uppercase()
}

fn first_value_token(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    // Keep unit immediately after number ("10 kΩ" -> "10kΩ", "22 pF" -> "22pF").
    let mut parts = s.split_whitespace();
    let first = parts.next().unwrap_or("");
    if let Some(second) = parts.next() {
        if first.chars().all(|c| c.is_ascii_digit() || c == '.')
            && second
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == 'Ω' || c == 'µ' || c == 'μ')
        {
            return format!("{first}{second}");
        }
    }
    first.to_string()
}

/// Case-sensitive resistance parser (`m` = milli, `M`/`meg` = mega, `4k7` = 4700).
pub fn parse_resistance(raw: &str) -> Option<f64> {
    let token = first_value_token(raw);
    if token.is_empty() {
        return None;
    }
    let stripped = token
        .trim_end_matches("ohms")
        .trim_end_matches("OHMS")
        .trim_end_matches("ohm")
        .trim_end_matches("OHM")
        .trim_end_matches('Ω');
    let split_idx = stripped
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(stripped.len());
    let num_s = &stripped[..split_idx];
    if num_s.is_empty() {
        return None;
    }
    let rest = &stripped[split_idx..];

    let (mult_s, frac_s) = if rest.is_empty() {
        ("", "")
    } else if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("meg") {
        ("M", &rest[3..])
    } else {
        let mut chars = rest.char_indices();
        let (_, ch) = chars.next()?;
        let after = chars.next().map(|(i, _)| i).unwrap_or(rest.len());
        (&rest[..after], &rest[after..]).pipe_check_char(ch)
    };

    let mult = match mult_s {
        "" | "r" | "R" => 1.0,
        "k" | "K" => 1e3,
        "m" => 1e-3,
        "M" => 1e6,
        "g" | "G" => 1e9,
        _ => return None,
    };

    if !frac_s.is_empty() && (!frac_s.bytes().all(|b| b.is_ascii_digit()) || num_s.contains('.')) {
        return None;
    }
    let val = if frac_s.is_empty() {
        num_s.parse::<f64>().ok()?
    } else {
        format!("{num_s}.{frac_s}").parse::<f64>().ok()?
    };
    let result = val * mult;
    result.is_finite().then_some(result)
}

trait CheckCharExt {
    fn pipe_check_char(self, ch: char) -> Self;
}
impl<'a> CheckCharExt for (&'a str, &'a str) {
    fn pipe_check_char(self, ch: char) -> Self {
        if matches!(ch, 'r' | 'R' | 'k' | 'K' | 'm' | 'M' | 'g' | 'G') {
            self
        } else {
            ("?", self.1)
        }
    }
}

/// Capacitance parser (`p`, `n`, `u`/`µ`/`μ`, `m` + optional `F`).
pub fn parse_capacitance(raw: &str) -> Option<f64> {
    let token = first_value_token(raw);
    if token.is_empty() {
        return None;
    }
    let stripped = token.trim_end_matches(['f', 'F']);
    let split_idx = stripped
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(stripped.len());
    let num_s = &stripped[..split_idx];
    let mult_s = &stripped[split_idx..];
    if num_s.is_empty() || mult_s.is_empty() {
        return None;
    }
    let val = num_s.parse::<f64>().ok()?;
    let mult = match mult_s {
        "p" | "P" => 1e-12,
        "n" | "N" => 1e-9,
        "u" | "U" | "µ" | "μ" => 1e-6,
        "m" | "M" => 1e-3,
        _ => return None,
    };
    let res = val * mult;
    res.is_finite().then_some(res)
}

fn detect_component_class(refs: &[String], category: &str, value: &str, pkg: &str) -> &'static str {
    let cat = category.to_ascii_lowercase();
    if cat.contains("capacitor") {
        return "C";
    }
    if cat.contains("resistor") {
        return "R";
    }
    let p_lo = pkg.to_ascii_lowercase();
    if p_lo.starts_with("c_") {
        return "C";
    }
    if p_lo.starts_with("r_") {
        return "R";
    }
    if let Some(first) = refs.first() {
        let prefix: String = first
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if prefix.eq_ignore_ascii_case("R") {
            return "R";
        }
        if prefix.eq_ignore_ascii_case("C") {
            return "C";
        }
    }
    if parse_capacitance(value).is_some() {
        return "C";
    }
    ""
}

fn values_equal(cls: &str, a: &str, b: &str) -> bool {
    let (va, vb) = match cls {
        "R" => (parse_resistance(a), parse_resistance(b)),
        "C" => (parse_capacitance(a), parse_capacitance(b)),
        _ => return false,
    };
    let (Some(x), Some(y)) = (va, vb) else {
        return false;
    };
    if x == 0.0 && y == 0.0 {
        return true;
    }
    let denom = x.abs().max(y.abs()).max(1e-18);
    (x - y).abs() / denom <= 1e-3
}

pub fn find_basic_swap<'a>(
    catalog: &'a [JlcPart],
    cls: &str,
    value: &str,
    pkg: &str,
) -> Option<&'a JlcPart> {
    if cls != "R" && cls != "C" {
        return None;
    }
    let target_pkg = normalize_package(pkg);
    catalog
        .iter()
        .filter(|p| {
            (p.feeder_type == "Basic" || p.feeder_type == "Preferred")
                && p.jlc_smt_stock > SWAP_MIN_STOCK
        })
        .filter(|p| normalize_package(p.package) == target_pkg)
        .filter(|p| detect_component_class(&[], p.category, p.value, p.package) == cls)
        .filter(|p| values_equal(cls, value, p.value))
        .max_by_key(|p| p.jlc_smt_stock)
}

/// Run all `jlc-lint` PCBA rules (`E001`-`E003`, `W001`-`W004`) against the default catalog.
pub fn lint_bom(items: &[BomInputItem]) -> LintResult {
    lint_bom_with_catalog(items, CATALOG)
}

/// Run all `jlc-lint` PCBA rules against an explicit catalog slice.
pub fn lint_bom_with_catalog(items: &[BomInputItem], catalog: &[JlcPart]) -> LintResult {
    let active: Vec<&BomInputItem> = items.iter().filter(|it| !it.dnp).collect();
    let mut findings = Vec::new();
    let mut swaps = Vec::new();
    let mut economic_eligible = true;
    let mut extended_count = 0usize;
    let mut extended_fees = 0.0_f64;
    let mut potential_savings = 0.0_f64;

    if active.len() > MAX_ECONOMIC_LINES {
        economic_eligible = false;
        findings.push(LintFinding {
            code: "E003".to_string(),
            severity: "ERROR".to_string(),
            refs: Vec::new(),
            lcsc: String::new(),
            message: format!(
                "BOM has {} unique active lines (Economic PCBA cap is {MAX_ECONOMIC_LINES})",
                active.len()
            ),
            cost_impact: STANDARD_SETUP_FEE - ECONOMIC_SETUP_FEE,
            swap_lcsc: None,
        });
    }

    let has_top = active.iter().any(|it| it.side.eq_ignore_ascii_case("top"));
    let has_bottom = active
        .iter()
        .any(|it| it.side.eq_ignore_ascii_case("bottom"));
    if has_top && has_bottom {
        economic_eligible = false;
        let bottom_refs: Vec<String> = active
            .iter()
            .filter(|it| it.side.eq_ignore_ascii_case("bottom"))
            .flat_map(|it| it.refs.iter().cloned())
            .take(8)
            .collect();
        findings.push(LintFinding {
            code: "E002".to_string(),
            severity: "ERROR".to_string(),
            refs: bottom_refs,
            lcsc: String::new(),
            message:
                "Double-sided SMD placement detected (top + bottom) — disqualifies Economic PCBA"
                    .to_string(),
            cost_impact: STANDARD_SETUP_FEE - ECONOMIC_SETUP_FEE,
            swap_lcsc: None,
        });
    }

    let mut lcsc_rows: BTreeMap<String, Vec<&BomInputItem>> = BTreeMap::new();
    let mut seen_extended: HashSet<String> = HashSet::new();

    for it in &active {
        let lcsc_norm = it.lcsc.trim().to_ascii_uppercase();
        if lcsc_norm.is_empty() || !is_valid_lcsc_id(&lcsc_norm) {
            findings.push(LintFinding {
                code: "W004".to_string(),
                severity: "WARN".to_string(),
                refs: it.refs.clone(),
                lcsc: String::new(),
                message: format!(
                    "Missing or invalid LCSC part number for {}",
                    if !it.value.is_empty() {
                        it.value.as_str()
                    } else if !it.package.is_empty() {
                        it.package.as_str()
                    } else {
                        "component"
                    }
                ),
                cost_impact: 0.0,
                swap_lcsc: None,
            });
            continue;
        }

        lcsc_rows.entry(lcsc_norm.clone()).or_default().push(it);
        let part = lookup_part_in(catalog, &lcsc_norm);
        let pkg = normalize_package(part.map(|p| p.package).unwrap_or(&it.package));

        let is_std_pkg = pkg == "0201" || pkg == "01005" || pkg.contains("BGA");
        if part.is_some_and(|p| p.standard_only) || is_std_pkg {
            economic_eligible = false;
            let reason = if is_std_pkg {
                format!("package {pkg}")
            } else {
                "marked Standard Only".to_string()
            };
            findings.push(LintFinding {
                code: "E001".to_string(),
                severity: "ERROR".to_string(),
                refs: it.refs.clone(),
                lcsc: lcsc_norm.clone(),
                message: format!(
                    "{lcsc_norm} ({reason}) silently forces Standard PCBA (+${:.2} setup)",
                    STANDARD_SETUP_FEE - ECONOMIC_SETUP_FEE
                ),
                cost_impact: STANDARD_SETUP_FEE - ECONOMIC_SETUP_FEE,
                swap_lcsc: None,
            });
        }

        if let Some(p) = part {
            if p.jlc_smt_stock == 0 {
                findings.push(LintFinding {
                    code: "W003".to_string(),
                    severity: "WARN".to_string(),
                    refs: it.refs.clone(),
                    lcsc: lcsc_norm.clone(),
                    message: format!("{lcsc_norm} is out of stock (0 pcs JLC SMT)"),
                    cost_impact: 0.0,
                    swap_lcsc: None,
                });
            } else if p.jlc_smt_stock < LOW_STOCK_THRESHOLD {
                findings.push(LintFinding {
                    code: "W003".to_string(),
                    severity: "WARN".to_string(),
                    refs: it.refs.clone(),
                    lcsc: lcsc_norm.clone(),
                    message: format!(
                        "{lcsc_norm} has low JLC SMT stock ({} pcs < {LOW_STOCK_THRESHOLD})",
                        p.jlc_smt_stock
                    ),
                    cost_impact: 0.0,
                    swap_lcsc: None,
                });
            }

            if p.feeder_type == "Extended" && seen_extended.insert(lcsc_norm.clone()) {
                extended_count += 1;
                extended_fees += EXTENDED_FEE;
                let effective_val = if !it.value.is_empty() {
                    it.value.as_str()
                } else {
                    p.value
                };
                let cls = detect_component_class(&it.refs, p.category, effective_val, &pkg);
                let swap = find_basic_swap(catalog, cls, effective_val, &pkg);
                let mut msg = format!("{lcsc_norm} is Extended (+${EXTENDED_FEE:.2} feeder fee)");
                let swap_lcsc = if let Some(s) = swap {
                    msg.push_str(&format!(
                        " -> swap to {} {} ({} in stock)",
                        s.feeder_type, s.lcsc, s.jlc_smt_stock
                    ));
                    swaps.push(SwapSuggestion {
                        refs: it.refs.clone(),
                        current_lcsc: lcsc_norm.clone(),
                        value: effective_val.to_string(),
                        package: pkg.clone(),
                        swap_lcsc: s.lcsc.to_string(),
                        swap_tier: s.feeder_type.to_string(),
                        swap_stock: s.jlc_smt_stock,
                        savings: EXTENDED_FEE,
                    });
                    potential_savings += EXTENDED_FEE;
                    Some(s.lcsc.to_string())
                } else {
                    None
                };

                findings.push(LintFinding {
                    code: "W001".to_string(),
                    severity: "WARN".to_string(),
                    refs: it.refs.clone(),
                    lcsc: lcsc_norm,
                    message: msg,
                    cost_impact: EXTENDED_FEE,
                    swap_lcsc,
                });
            }
        }
    }

    for (lcsc, rows) in lcsc_rows {
        if rows.len() > 1 {
            let merged_refs: Vec<String> = rows
                .iter()
                .flat_map(|row| row.refs.iter().cloned())
                .collect();
            findings.push(LintFinding {
                code: "W002".to_string(),
                severity: "WARN".to_string(),
                refs: merged_refs,
                lcsc: lcsc.clone(),
                message: format!(
                    "Duplicate LCSC {lcsc} split across {} BOM rows (triggers JLCPCB untick bug)",
                    rows.len()
                ),
                cost_impact: 0.0,
                swap_lcsc: None,
            });
        }
    }

    let estimated_setup_fee = if economic_eligible {
        ECONOMIC_SETUP_FEE
    } else {
        STANDARD_SETUP_FEE
    };
    if !economic_eligible {
        potential_savings += STANDARD_SETUP_FEE - ECONOMIC_SETUP_FEE;
    }

    LintResult {
        active_lines: active.len(),
        economic_eligible,
        extended_count,
        extended_fees,
        estimated_setup_fee,
        potential_savings,
        findings,
        swaps,
    }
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
