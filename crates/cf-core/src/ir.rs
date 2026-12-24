//! Declarative TSX-like Circuit IR parser (zero dependencies, fail-fast).

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq)]
pub struct BoardSpec {
    pub width_mm: f64,
    pub height_mm: f64,
    pub thickness_mm: f64,
    pub layers: u8,
    pub mask_color: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnclosureSpec {
    pub enabled: bool,
    pub wall_mm: f64,
    pub clearance_mm: f64,
    pub height_mm: f64,
    pub style: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentSpec {
    pub id: String,
    pub kind: String,
    pub part: String,
    pub lcsc: String,
    pub package: String,
    pub x_mm: f64,
    pub y_mm: f64,
    pub rot_deg: f64,
    pub layer: String,
    pub width_mm: f64,
    pub depth_mm: f64,
    pub height_mm: f64,
    pub cpl_verified: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceSpec {
    pub net: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width_mm: f64,
    pub layer: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViaSpec {
    pub net: String,
    pub x_mm: f64,
    pub y_mm: f64,
    pub drill_mm: f64,
    pub pad_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CircuitDoc {
    pub name: String,
    pub board: BoardSpec,
    pub enclosure: EnclosureSpec,
    pub components: Vec<ComponentSpec>,
    pub traces: Vec<TraceSpec>,
    pub vias: Vec<ViaSpec>,
}

/// Extract attribute `key="value"` or `key='value'` or `key={number}` from a tag line.
fn extract_attr(line: &str, key: &str) -> Option<String> {
    let patterns = [format!("{}=", key)];
    for pat in &patterns {
        let mut search_from = 0;
        while let Some(rel_idx) = line[search_from..].find(pat) {
            let idx = search_from + rel_idx;
            // Ensure boundary before key (whitespace or '<')
            let valid_prefix = idx == 0 || matches!(line.as_bytes()[idx - 1], b' ' | b'\t' | b'<');
            if !valid_prefix {
                search_from = idx + pat.len();
                continue;
            }
            let rest = &line[idx + pat.len()..];
            if let Some(after_quote) = rest.strip_prefix('"') {
                if let Some(end) = after_quote.find('"') {
                    return Some(after_quote[..end].to_string());
                }
            } else if let Some(after_quote) = rest.strip_prefix('\'') {
                if let Some(end) = after_quote.find('\'') {
                    return Some(after_quote[..end].to_string());
                }
            } else if let Some(after_brace) = rest.strip_prefix('{') {
                if let Some(end) = after_brace.find('}') {
                    return Some(after_brace[..end].trim().to_string());
                }
            }
            search_from = idx + pat.len();
        }
    }
    None
}

fn parse_f64_attr(line: &str, key: &str, default: f64, lineno: usize) -> Result<f64, ParseError> {
    match extract_attr(line, key) {
        None => Ok(default),
        Some(raw) => raw.trim().parse::<f64>().map_err(|_| ParseError {
            line: lineno,
            message: format!("Invalid numeric value for `{}`: `{}`", key, raw),
        }),
    }
}

fn parse_size_pair(raw: &str, lineno: usize) -> Result<(f64, f64), ParseError> {
    let cleaned = raw.trim().trim_start_matches('[').trim_end_matches(']');
    let mut parts = cleaned.split(',');
    let w_str = parts.next().ok_or_else(|| ParseError {
        line: lineno,
        message: "Board size requires [width, height]".to_string(),
    })?;
    let h_str = parts.next().ok_or_else(|| ParseError {
        line: lineno,
        message: "Board size requires [width, height]".to_string(),
    })?;
    let w = w_str.trim().parse::<f64>().map_err(|_| ParseError {
        line: lineno,
        message: format!("Invalid board width: `{}`", w_str.trim()),
    })?;
    let h = h_str.trim().parse::<f64>().map_err(|_| ParseError {
        line: lineno,
        message: format!("Invalid board height: `{}`", h_str.trim()),
    })?;
    if w <= 0.0 || h <= 0.0 || w > 500.0 || h > 500.0 {
        return Err(ParseError {
            line: lineno,
            message: format!(
                "Board dimensions out of valid range (1..500 mm): [{}, {}]",
                w, h
            ),
        });
    }
    Ok((w, h))
}

fn default_dims_for_kind(kind: &str, part: &str) -> (f64, f64, f64) {
    let p_upper = part.to_uppercase();
    if p_upper.contains("ESP32") {
        return (18.0, 25.5, 3.2);
    }
    if p_upper.contains("USB-C") || p_upper.contains("USBC") {
        return (9.0, 7.5, 3.3);
    }
    if p_upper.contains("AMS1117") || p_upper.contains("SOT-223") {
        return (6.5, 3.5, 1.8);
    }
    match kind {
        "IC" => (7.0, 7.0, 1.2),
        "Connector" => (9.0, 7.5, 3.3),
        "Header" => (25.4, 2.54, 8.5),
        "Resistor" | "Capacitor" => (2.0, 1.25, 0.8),
        "LED" => (2.0, 1.25, 1.1),
        _ => (4.0, 4.0, 1.5),
    }
}

pub fn parse_circuit_tsx(source: &str) -> Result<CircuitDoc, ParseError> {
    if source.trim().is_empty() {
        return Err(ParseError {
            line: 1,
            message: "Circuit source cannot be empty".to_string(),
        });
    }

    let mut name = "power-supply-v3".to_string();
    let mut board = BoardSpec {
        width_mm: 72.0,
        height_mm: 48.0,
        thickness_mm: 1.6,
        layers: 2,
        mask_color: "olive".to_string(),
    };
    let mut enclosure = EnclosureSpec {
        enabled: true,
        wall_mm: 2.0,
        clearance_mm: 1.5,
        height_mm: 14.0,
        style: "frosted-shell".to_string(),
    };
    let mut components = Vec::new();
    let mut traces = Vec::new();
    let mut vias = Vec::new();
    let mut saw_board = false;

    // Normalize inline consecutive tags (`><`) onto separate virtual lines while preserving line numbers
    let mut expanded: Vec<(usize, String)> = Vec::new();
    for (idx, raw_line) in source.lines().enumerate() {
        let lineno = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("import ") {
            continue;
        }
        if trimmed.starts_with("export default function ") {
            if let Some(rest) = trimmed.strip_prefix("export default function ") {
                if let Some(paren) = rest.find('(') {
                    let fn_name = rest[..paren].trim();
                    if !fn_name.is_empty() {
                        name = fn_name.to_string();
                    }
                }
            }
            continue;
        }
        for segment in trimmed.split("><") {
            let mut seg = segment.trim().to_string();
            if !seg.starts_with('<')
                && (seg.contains('=')
                    || seg.starts_with("Board")
                    || seg.starts_with("Via")
                    || seg.starts_with("IC")
                    || seg.starts_with("Trace")
                    || seg.starts_with("Enclosure")
                    || seg.starts_with("Connector")
                    || seg.starts_with("Resistor")
                    || seg.starts_with("Capacitor")
                    || seg.starts_with("LED")
                    || seg.starts_with("Header"))
            {
                seg.insert(0, '<');
            }
            if !seg.ends_with('>') {
                seg.push('>');
            }
            expanded.push((lineno, seg));
        }
    }

    for (lineno, line_owned) in expanded {
        let line = line_owned.as_str();

        if line.starts_with("<Board ") || line == "<Board>" {
            saw_board = true;
            if let Some(sz) = extract_attr(line, "size") {
                let (w, h) = parse_size_pair(&sz, lineno)?;
                board.width_mm = w;
                board.height_mm = h;
            }
            if let Some(layers_raw) = extract_attr(line, "layers") {
                let l = layers_raw.trim().parse::<u8>().map_err(|_| ParseError {
                    line: lineno,
                    message: format!("Invalid layers count: `{}`", layers_raw),
                })?;
                if l != 2 && l != 4 && l != 6 {
                    return Err(ParseError {
                        line: lineno,
                        message: format!("Unsupported PCB layer count `{}` (use 2, 4, or 6)", l),
                    });
                }
                board.layers = l;
            }
            if let Some(enc) = extract_attr(line, "enclosure") {
                enclosure.enabled = enc != "none" && enc != "false";
                enclosure.style = enc;
            }
            if let Some(mask) = extract_attr(line, "mask") {
                board.mask_color = mask;
            }
            continue;
        }

        if line.starts_with("<Enclosure ") {
            enclosure.enabled = extract_attr(line, "enabled")
                .map(|v| v != "false")
                .unwrap_or(true);
            enclosure.wall_mm = parse_f64_attr(line, "wall", enclosure.wall_mm, lineno)?;
            enclosure.clearance_mm =
                parse_f64_attr(line, "clearance", enclosure.clearance_mm, lineno)?;
            enclosure.height_mm = parse_f64_attr(line, "height", enclosure.height_mm, lineno)?;
            if let Some(style) = extract_attr(line, "style") {
                enclosure.style = style;
            }
            continue;
        }

        if line.starts_with("<Trace ") {
            let net = extract_attr(line, "net").unwrap_or_else(|| "NET".to_string());
            let x1 = parse_f64_attr(line, "x1", 0.0, lineno)?;
            let y1 = parse_f64_attr(line, "y1", 0.0, lineno)?;
            let x2 = parse_f64_attr(line, "x2", 0.0, lineno)?;
            let y2 = parse_f64_attr(line, "y2", 0.0, lineno)?;
            let width_mm = parse_f64_attr(line, "width", 0.25, lineno)?;
            let layer = extract_attr(line, "layer").unwrap_or_else(|| "F.Cu".to_string());
            traces.push(TraceSpec {
                net,
                x1,
                y1,
                x2,
                y2,
                width_mm,
                layer,
            });
            continue;
        }

        if line.starts_with("<Via ") {
            let net = extract_attr(line, "net").unwrap_or_else(|| "GND".to_string());
            let x_mm = parse_f64_attr(line, "x", 0.0, lineno)?;
            let y_mm = parse_f64_attr(line, "y", 0.0, lineno)?;
            let drill_mm = parse_f64_attr(line, "drill", 0.3, lineno)?;
            let pad_mm = parse_f64_attr(line, "pad", 0.6, lineno)?;
            vias.push(ViaSpec {
                net,
                x_mm,
                y_mm,
                drill_mm,
                pad_mm,
            });
            continue;
        }

        for kind in &["IC", "Connector", "Header", "Resistor", "Capacitor", "LED"] {
            let prefix = format!("<{} ", kind);
            if line.starts_with(&prefix) {
                let id = extract_attr(line, "id").ok_or_else(|| ParseError {
                    line: lineno,
                    message: format!("<{}> requires an `id` attribute", kind),
                })?;
                let part = extract_attr(line, "part")
                    .or_else(|| extract_attr(line, "type"))
                    .or_else(|| extract_attr(line, "value"))
                    .unwrap_or_else(|| (*kind).to_string());
                let lcsc = extract_attr(line, "lcsc").unwrap_or_else(|| "UNASSIGNED".to_string());
                let package = extract_attr(line, "package").unwrap_or_else(|| "SMD".to_string());
                let x_mm = parse_f64_attr(line, "x", 0.0, lineno)?;
                let y_mm = parse_f64_attr(line, "y", 0.0, lineno)?;
                let rot_deg = parse_f64_attr(line, "rot", 0.0, lineno)?;
                let layer = extract_attr(line, "layer").unwrap_or_else(|| "top".to_string());
                let (dw, dd, dh) = default_dims_for_kind(kind, &part);
                let width_mm = parse_f64_attr(line, "w", dw, lineno)?;
                let depth_mm = parse_f64_attr(line, "d", dd, lineno)?;
                let height_mm = parse_f64_attr(line, "h", dh, lineno)?;
                let cpl_verified = extract_attr(line, "cplVerified")
                    .map(|v| v == "true")
                    .unwrap_or(false);
                components.push(ComponentSpec {
                    id,
                    kind: (*kind).to_string(),
                    part,
                    lcsc,
                    package,
                    x_mm,
                    y_mm,
                    rot_deg,
                    layer,
                    width_mm,
                    depth_mm,
                    height_mm,
                    cpl_verified,
                });
                break;
            }
        }
    }

    if !saw_board {
        return Err(ParseError {
            line: 1,
            message: "Missing <Board ...> root declaration".to_string(),
        });
    }

    Ok(CircuitDoc {
        name,
        board,
        enclosure,
        components,
        traces,
        vias,
    })
}
