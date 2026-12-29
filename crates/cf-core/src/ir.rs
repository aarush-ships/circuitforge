//! Stateful JSX-like Circuit IR lexer & parser (zero silent drops, strict validation).

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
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
    pub layer: String, // normalized "top" or "bottom"
    pub width_mm: f64,
    pub depth_mm: f64,
    pub height_mm: f64,
    pub cpl_verified: bool,
    pub dnp: bool,
    pub nets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceSpec {
    pub net: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width_mm: f64,
    pub layer: String, // normalized "F.Cu", "B.Cu", "In1.Cu".."In4.Cu"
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
pub struct MountingHoleSpec {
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
    pub mounting_holes: Vec<MountingHoleSpec>,
}

/// Real SMD pad offset (relative to component center, before rotation) for Gerber/mask/paste output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadDef {
    pub rel_x: f64,
    pub rel_y: f64,
    pub w: f64,
    pub h: f64,
    pub is_tht: bool,
    pub drill_mm: f64,
}

/// Return representative footprint pad geometry keyed off normalized package first.
pub fn footprint_pads(comp: &ComponentSpec) -> Vec<PadDef> {
    let pkg = cf_parts::normalize_package(&comp.package);
    match pkg.as_str() {
        "0201" => vec![
            PadDef {
                rel_x: -0.28,
                rel_y: 0.0,
                w: 0.30,
                h: 0.32,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.28,
                rel_y: 0.0,
                w: 0.30,
                h: 0.32,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        "0402" => vec![
            PadDef {
                rel_x: -0.48,
                rel_y: 0.0,
                w: 0.56,
                h: 0.62,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.48,
                rel_y: 0.0,
                w: 0.56,
                h: 0.62,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        "0603" => vec![
            PadDef {
                rel_x: -0.80,
                rel_y: 0.0,
                w: 0.90,
                h: 0.95,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.80,
                rel_y: 0.0,
                w: 0.90,
                h: 0.95,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        "0805" => vec![
            PadDef {
                rel_x: -1.02,
                rel_y: 0.0,
                w: 1.00,
                h: 1.35,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 1.02,
                rel_y: 0.0,
                w: 1.00,
                h: 1.35,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        "1206" => vec![
            PadDef {
                rel_x: -1.55,
                rel_y: 0.0,
                w: 1.15,
                h: 1.75,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 1.55,
                rel_y: 0.0,
                w: 1.15,
                h: 1.75,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        "SOT-23" => vec![
            PadDef {
                rel_x: -0.95,
                rel_y: -1.00,
                w: 0.60,
                h: 0.80,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.95,
                rel_y: -1.00,
                w: 0.60,
                h: 0.80,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.0,
                rel_y: 1.00,
                w: 0.60,
                h: 0.80,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        "SOT-223" => vec![
            PadDef {
                rel_x: -2.30,
                rel_y: -3.15,
                w: 1.00,
                h: 1.50,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.0,
                rel_y: -3.15,
                w: 1.00,
                h: 1.50,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 2.30,
                rel_y: -3.15,
                w: 1.00,
                h: 1.50,
                is_tht: false,
                drill_mm: 0.0,
            },
            PadDef {
                rel_x: 0.0,
                rel_y: 3.15,
                w: 3.20,
                h: 1.80,
                is_tht: false,
                drill_mm: 0.0,
            },
        ],
        _ if comp.kind == "Header" => {
            let n = (comp.width_mm / 2.54).round().clamp(1.0, 40.0) as usize;
            let start = -((n as f64 - 1.0) * 2.54) / 2.0;
            (0..n)
                .map(|i| PadDef {
                    rel_x: start + i as f64 * 2.54,
                    rel_y: 0.0,
                    w: 1.70,
                    h: 1.70,
                    is_tht: true,
                    drill_mm: 1.00,
                })
                .collect()
        }
        _ if pkg.contains("USB-C") => {
            let mut pads = Vec::new();
            for i in 0..8 {
                pads.push(PadDef {
                    rel_x: -3.15 + i as f64 * 0.90,
                    rel_y: -3.10,
                    w: 0.45,
                    h: 1.15,
                    is_tht: false,
                    drill_mm: 0.0,
                });
            }
            for sx in [-4.32, 4.32] {
                for sy in [-1.5, 2.2] {
                    pads.push(PadDef {
                        rel_x: sx,
                        rel_y: sy,
                        w: 1.30,
                        h: 1.80,
                        is_tht: true,
                        drill_mm: 0.65,
                    });
                }
            }
            pads
        }
        _ if pkg.contains("ESP32") => {
            let mut pads = Vec::new();
            for i in 0..10 {
                let y = -7.0 + i as f64 * 1.27;
                pads.push(PadDef {
                    rel_x: -8.75,
                    rel_y: y,
                    w: 1.5,
                    h: 0.8,
                    is_tht: false,
                    drill_mm: 0.0,
                });
                pads.push(PadDef {
                    rel_x: 8.75,
                    rel_y: y,
                    w: 1.5,
                    h: 0.8,
                    is_tht: false,
                    drill_mm: 0.0,
                });
            }
            pads
        }
        _ => {
            let hw = (comp.width_mm / 2.0 - 0.5).max(0.4);
            vec![
                PadDef {
                    rel_x: -hw,
                    rel_y: 0.0,
                    w: 0.8,
                    h: (comp.depth_mm * 0.6).max(0.5),
                    is_tht: false,
                    drill_mm: 0.0,
                },
                PadDef {
                    rel_x: hw,
                    rel_y: 0.0,
                    w: 0.8,
                    h: (comp.depth_mm * 0.6).max(0.5),
                    is_tht: false,
                    drill_mm: 0.0,
                },
            ]
        }
    }
}

pub fn default_dims_for_kind(kind: &str, part: &str, package: &str) -> (f64, f64, f64) {
    // 1. Key off normalized package FIRST.
    let norm_pkg = cf_parts::normalize_package(package);
    match norm_pkg.as_str() {
        "01005" => return (0.4, 0.2, 0.13),
        "0201" => return (0.6, 0.3, 0.23),
        "0402" => return (1.0, 0.5, 0.35),
        "0603" => return (1.6, 0.8, 0.55),
        "0805" => return (2.0, 1.25, 0.85),
        "1206" => return (3.2, 1.6, 1.1),
        "1210" => return (3.2, 2.5, 1.2),
        "2010" => return (5.0, 2.5, 1.2),
        "2512" => return (6.3, 3.2, 1.2),
        "SOT-23" => return (2.9, 2.4, 1.1),
        "SOT-223" => return (6.5, 7.0, 1.8),
        "USB-C-16P" => return (9.0, 7.5, 3.3),
        "ESP32-S3" => return (18.0, 25.5, 3.2),
        _ => {
            if norm_pkg.contains("QFN") {
                return (5.0, 5.0, 0.9);
            }
            if norm_pkg.contains("BGA") {
                return (6.0, 6.0, 1.0);
            }
        }
    }
    // 2. Fall back to part name hints.
    let p_upper = part.to_ascii_uppercase();
    if p_upper.contains("ESP32") {
        return (18.0, 25.5, 3.2);
    }
    if p_upper.contains("USB-C") || p_upper.contains("USBC") {
        return (9.0, 7.5, 3.3);
    }
    if p_upper.contains("AMS1117") || p_upper.contains("SOT-223") {
        return (6.5, 7.0, 1.8);
    }
    // 3. Fall back to component kind.
    match kind {
        "IC" => (7.0, 7.0, 1.2),
        "Connector" => (9.0, 7.5, 3.3),
        "Header" => (25.4, 2.54, 8.5),
        "Resistor" | "Capacitor" => (2.0, 1.25, 0.8),
        "LED" => (2.0, 1.25, 1.1),
        _ => (4.0, 4.0, 1.5),
    }
}

fn normalize_component_layer(raw: &str, lineno: usize) -> Result<String, ParseError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top" | "front" | "f.cu" => Ok("top".to_string()),
        "bottom" | "bot" | "back" | "b.cu" => Ok("bottom".to_string()),
        other => Err(ParseError {
            line: lineno,
            message: format!(
                "Invalid component layer `{other}` (use top/front/F.Cu or bottom/bot/back/B.Cu)"
            ),
        }),
    }
}

fn normalize_copper_layer(raw: &str, lineno: usize) -> Result<String, ParseError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top" | "front" | "f.cu" => Ok("F.Cu".to_string()),
        "bottom" | "bot" | "back" | "b.cu" => Ok("B.Cu".to_string()),
        "in1.cu" => Ok("In1.Cu".to_string()),
        "in2.cu" => Ok("In2.Cu".to_string()),
        "in3.cu" => Ok("In3.Cu".to_string()),
        "in4.cu" => Ok("In4.Cu".to_string()),
        other => Err(ParseError {
            line: lineno,
            message: format!("Invalid copper layer `{other}` (use F.Cu, B.Cu, or In1.Cu..In4.Cu)"),
        }),
    }
}

struct ParsedTag {
    name: String,
    attrs: BTreeMap<String, String>,
    is_closing: bool,
    is_self_closing: bool,
    line: usize,
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line: 1,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<u8> {
        self.bytes.get(self.pos + 1).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.pos).copied()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
        }
        Some(b)
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), ParseError> {
        loop {
            while let Some(b) = self.peek() {
                if b.is_ascii_whitespace() {
                    self.bump();
                } else {
                    break;
                }
            }
            if self.peek() == Some(b'/') && self.peek_next() == Some(b'/') {
                while let Some(b) = self.bump() {
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            if self.peek() == Some(b'/') && self.peek_next() == Some(b'*') {
                let start_line = self.line;
                self.bump();
                self.bump();
                let mut closed = false;
                while let Some(b) = self.bump() {
                    if b == b'*' && self.peek() == Some(b'/') {
                        self.bump();
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(ParseError {
                        line: start_line,
                        message: "Unterminated block comment `/*`".to_string(),
                    });
                }
                continue;
            }
            if self.src[self.pos..].starts_with("{/*") {
                let start_line = self.line;
                self.pos += 3;
                let mut closed = false;
                while self.pos < self.bytes.len() {
                    if self.src[self.pos..].starts_with("*/}") {
                        self.pos += 3;
                        closed = true;
                        break;
                    }
                    self.bump();
                }
                if !closed {
                    return Err(ParseError {
                        line: start_line,
                        message: "Unterminated JSX comment `{/*`".to_string(),
                    });
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn read_ident(&mut self) -> String {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' {
                self.bump();
            } else {
                break;
            }
        }
        self.src[start..self.pos].to_string()
    }

    fn read_quoted(&mut self, quote: u8) -> Result<String, ParseError> {
        let start_line = self.line;
        self.bump(); // consume opening quote
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let ch = self.src[self.pos..]
                .chars()
                .next()
                .ok_or_else(|| ParseError {
                    line: self.line,
                    message: "Unexpected EOF inside string".to_string(),
                })?;
            self.pos += ch.len_utf8();
            if ch == '\n' {
                self.line += 1;
            }
            if ch == '\\' {
                let esc = self.src[self.pos..]
                    .chars()
                    .next()
                    .ok_or_else(|| ParseError {
                        line: self.line,
                        message: "Unterminated escape sequence".to_string(),
                    })?;
                self.pos += esc.len_utf8();
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    '\\' => out.push('\\'),
                    other => out.push(other),
                }
                continue;
            }
            if ch as u32 == quote as u32 {
                return Ok(out);
            }
            out.push(ch);
        }
        Err(ParseError {
            line: start_line,
            message: "Unterminated string literal".to_string(),
        })
    }

    fn read_braced(&mut self) -> Result<String, ParseError> {
        let start_line = self.line;
        self.bump(); // consume '{'
        let content_start = self.pos;
        let mut depth: usize = 1;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' || b == b'\'' {
                let _ = self.read_quoted(b)?;
                continue;
            }
            if b == b'/' && self.peek_next() == Some(b'*') {
                self.bump();
                self.bump();
                while let Some(cb) = self.bump() {
                    if cb == b'*' && self.peek() == Some(b'/') {
                        self.bump();
                        break;
                    }
                }
                continue;
            }
            self.bump();
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    return Ok(self.src[content_start..self.pos - 1].trim().to_string());
                }
            }
        }
        Err(ParseError {
            line: start_line,
            message: "Unclosed `{` expression".to_string(),
        })
    }

    fn parse_tag(&mut self) -> Result<ParsedTag, ParseError> {
        let start_line = self.line;
        self.bump(); // '<'
        self.skip_ws_and_comments()?;
        let is_closing = if self.peek() == Some(b'/') {
            self.bump();
            true
        } else {
            false
        };
        let name = self.read_ident();
        if name.is_empty() {
            return Err(ParseError {
                line: start_line,
                message: "Expected JSX tag name after `<`".to_string(),
            });
        }
        let mut attrs = BTreeMap::new();
        let mut is_self_closing = false;

        loop {
            self.skip_ws_and_comments()?;
            match self.peek() {
                None => {
                    return Err(ParseError {
                        line: start_line,
                        message: format!("Unclosed tag `<{name}`"),
                    });
                }
                Some(b'>') => {
                    self.bump();
                    break;
                }
                Some(b'/') if self.peek_next() == Some(b'>') => {
                    self.bump();
                    self.bump();
                    is_self_closing = true;
                    break;
                }
                Some(_) => {
                    if is_closing {
                        return Err(ParseError {
                            line: self.line,
                            message: format!("Closing tag `</{name}>` cannot contain attributes"),
                        });
                    }
                    let key_line = self.line;
                    let key = self.read_ident();
                    if key.is_empty() {
                        return Err(ParseError {
                            line: key_line,
                            message: format!("Malformed attribute syntax inside `<{name}>`"),
                        });
                    }
                    self.skip_ws_and_comments()?;
                    if self.peek() != Some(b'=') {
                        return Err(ParseError {
                            line: key_line,
                            message: format!(
                                "Attribute `{key}` on `<{name}>` requires `=` and a value"
                            ),
                        });
                    }
                    self.bump();
                    self.skip_ws_and_comments()?;
                    let val = match self.peek() {
                        Some(b'"') => self.read_quoted(b'"')?,
                        Some(b'\'') => self.read_quoted(b'\'')?,
                        Some(b'{') => self.read_braced()?,
                        _ => {
                            return Err(ParseError {
                                line: key_line,
                                message: format!(
                                    "Attribute `{key}` on `<{name}>` must use quotes or `{{...}}`"
                                ),
                            });
                        }
                    };
                    if attrs.insert(key.clone(), val).is_some() {
                        return Err(ParseError {
                            line: key_line,
                            message: format!("Duplicate attribute `{key}` on `<{name}>`"),
                        });
                    }
                }
            }
        }

        Ok(ParsedTag {
            name,
            attrs,
            is_closing,
            is_self_closing,
            line: start_line,
        })
    }
}

fn check_allowed_attrs(tag: &ParsedTag, allowed: &[&str]) -> Result<(), ParseError> {
    for k in tag.attrs.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(ParseError {
                line: tag.line,
                message: format!("Unknown attribute `{k}` on `<{}>`", tag.name),
            });
        }
    }
    Ok(())
}

fn parse_finite_f64(raw: &str, field: &str, lineno: usize) -> Result<f64, ParseError> {
    let v = raw.trim().parse::<f64>().map_err(|_| ParseError {
        line: lineno,
        message: format!("Invalid numeric value for `{field}`: `{raw}`"),
    })?;
    if !v.is_finite() {
        return Err(ParseError {
            line: lineno,
            message: format!("Numeric value for `{field}` must be finite (got `{raw}`)"),
        });
    }
    Ok(v)
}

fn parse_f64_attr(
    attrs: &BTreeMap<String, String>,
    key: &str,
    default: f64,
    lineno: usize,
) -> Result<f64, ParseError> {
    match attrs.get(key) {
        None => Ok(default),
        Some(raw) => parse_finite_f64(raw, key, lineno),
    }
}

fn parse_bool_attr(
    attrs: &BTreeMap<String, String>,
    key: &str,
    default: bool,
    lineno: usize,
) -> Result<bool, ParseError> {
    match attrs.get(key) {
        None => Ok(default),
        Some(raw) => match raw.trim() {
            "true" => Ok(true),
            "false" => Ok(false),
            other => Err(ParseError {
                line: lineno,
                message: format!("Invalid boolean for `{key}`: `{other}` (use true or false)"),
            }),
        },
    }
}

fn parse_size_pair(raw: &str, lineno: usize) -> Result<(f64, f64), ParseError> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| ParseError {
            line: lineno,
            message: "Board size requires [width, height]".to_string(),
        })?;
    let parts: Vec<&str> = inner.split(',').collect();
    if parts.len() != 2 {
        return Err(ParseError {
            line: lineno,
            message: format!(
                "Board size requires exactly 2 elements [width, height], got {}",
                parts.len()
            ),
        });
    }
    let w = parse_finite_f64(parts[0], "size[0]", lineno)?;
    let h = parse_finite_f64(parts[1], "size[1]", lineno)?;
    if w <= 0.0 || h <= 0.0 || w > 500.0 || h > 500.0 {
        return Err(ParseError {
            line: lineno,
            message: format!("Board dimensions out of valid range (0 < mm <= 500): [{w}, {h}]"),
        });
    }
    Ok((w, h))
}

fn extract_export_fn_name(source: &str) -> Option<String> {
    let marker = "export default function ";
    let idx = source.find(marker)?;
    let rest = &source[idx + marker.len()..];
    let end = rest.find('(')?;
    let name = rest[..end].trim();
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some(name.to_string())
    } else {
        None
    }
}

pub fn parse_circuit_tsx(source: &str) -> Result<CircuitDoc, ParseError> {
    if source.trim().is_empty() {
        return Err(ParseError {
            line: 1,
            message: "Circuit source cannot be empty".to_string(),
        });
    }

    let name = extract_export_fn_name(source).unwrap_or_else(|| "circuit".to_string());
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
    let mut mounting_holes = Vec::new();
    let mut saw_board = false;
    let mut tag_stack: Vec<String> = Vec::new();

    let mut lexer = Lexer::new(source);
    // Advance through top-level preamble (`import`, `export default function`, `return (`) safely.
    while lexer.pos < lexer.bytes.len() {
        lexer.skip_ws_and_comments()?;
        if lexer.pos >= lexer.bytes.len() {
            break;
        }
        let b = lexer.bytes[lexer.pos];
        if b == b'"' || b == b'\'' {
            let _ = lexer.read_quoted(b)?;
            continue;
        }
        if b != b'<' {
            lexer.bump();
            continue;
        }
        let tag = lexer.parse_tag()?;

        if tag.is_closing {
            match tag_stack.pop() {
                Some(open) if open == tag.name => continue,
                Some(open) => {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!(
                            "Mismatched closing tag `</{}>` (expected `</{open}>`)",
                            tag.name
                        ),
                    });
                }
                None => {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Unexpected closing tag `</{}>`", tag.name),
                    });
                }
            }
        }

        if tag.name == "Board" {
            check_allowed_attrs(&tag, &["size", "layers", "thickness", "enclosure", "mask"])?;
            saw_board = true;
            if let Some(sz) = tag.attrs.get("size") {
                let (w, h) = parse_size_pair(sz, tag.line)?;
                board.width_mm = w;
                board.height_mm = h;
            }
            if let Some(layers_raw) = tag.attrs.get("layers") {
                let l = layers_raw.trim().parse::<u8>().map_err(|_| ParseError {
                    line: tag.line,
                    message: format!("Invalid layers count: `{layers_raw}`"),
                })?;
                if l != 2 && l != 4 && l != 6 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Unsupported PCB layer count `{l}` (use 2, 4, or 6)"),
                    });
                }
                board.layers = l;
            }
            if let Some(th) = tag.attrs.get("thickness") {
                let v = parse_finite_f64(th, "thickness", tag.line)?;
                if v <= 0.0 || v > 10.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Board thickness must be > 0 and <= 10 mm (got {v})"),
                    });
                }
                board.thickness_mm = v;
            }
            if let Some(enc) = tag.attrs.get("enclosure") {
                enclosure.enabled = enc != "none" && enc != "false";
                enclosure.style = enc.clone();
            }
            if let Some(mask) = tag.attrs.get("mask") {
                board.mask_color = mask.clone();
            }
            if !tag.is_self_closing {
                tag_stack.push(tag.name);
            }
            continue;
        }

        if !saw_board {
            return Err(ParseError {
                line: tag.line,
                message: format!("Tag `<{}>` must appear inside `<Board>`", tag.name),
            });
        }

        match tag.name.as_str() {
            "Enclosure" => {
                check_allowed_attrs(&tag, &["enabled", "wall", "clearance", "height", "style"])?;
                enclosure.enabled = parse_bool_attr(&tag.attrs, "enabled", true, tag.line)?;
                let wall = parse_f64_attr(&tag.attrs, "wall", enclosure.wall_mm, tag.line)?;
                let clearance =
                    parse_f64_attr(&tag.attrs, "clearance", enclosure.clearance_mm, tag.line)?;
                let height = parse_f64_attr(&tag.attrs, "height", enclosure.height_mm, tag.line)?;
                if wall <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Enclosure wall must be > 0 mm (got {wall})"),
                    });
                }
                if clearance < 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!(
                            "Enclosure clearance cannot be negative (got {clearance})"
                        ),
                    });
                }
                if height <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Enclosure height must be > 0 mm (got {height})"),
                    });
                }
                enclosure.wall_mm = wall;
                enclosure.clearance_mm = clearance;
                enclosure.height_mm = height;
                if let Some(style) = tag.attrs.get("style") {
                    enclosure.style = style.clone();
                }
            }
            "Trace" => {
                check_allowed_attrs(&tag, &["net", "x1", "y1", "x2", "y2", "width", "layer"])?;
                let net = tag
                    .attrs
                    .get("net")
                    .cloned()
                    .unwrap_or_else(|| "NET".to_string());
                let x1 = parse_f64_attr(&tag.attrs, "x1", 0.0, tag.line)?;
                let y1 = parse_f64_attr(&tag.attrs, "y1", 0.0, tag.line)?;
                let x2 = parse_f64_attr(&tag.attrs, "x2", 0.0, tag.line)?;
                let y2 = parse_f64_attr(&tag.attrs, "y2", 0.0, tag.line)?;
                let width_mm = parse_f64_attr(&tag.attrs, "width", 0.25, tag.line)?;
                if width_mm <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Trace width must be > 0 mm (got {width_mm})"),
                    });
                }
                let layer_raw = tag.attrs.get("layer").map(String::as_str).unwrap_or("F.Cu");
                let layer = normalize_copper_layer(layer_raw, tag.line)?;
                traces.push(TraceSpec {
                    net,
                    x1,
                    y1,
                    x2,
                    y2,
                    width_mm,
                    layer,
                });
            }
            "Via" => {
                check_allowed_attrs(&tag, &["net", "x", "y", "drill", "pad"])?;
                let net = tag
                    .attrs
                    .get("net")
                    .cloned()
                    .unwrap_or_else(|| "GND".to_string());
                let x_mm = parse_f64_attr(&tag.attrs, "x", 0.0, tag.line)?;
                let y_mm = parse_f64_attr(&tag.attrs, "y", 0.0, tag.line)?;
                let drill_mm = parse_f64_attr(&tag.attrs, "drill", 0.3, tag.line)?;
                let pad_mm = parse_f64_attr(&tag.attrs, "pad", 0.6, tag.line)?;
                if drill_mm <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Via drill must be > 0 mm (got {drill_mm})"),
                    });
                }
                if pad_mm <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("Via pad must be > 0 mm (got {pad_mm})"),
                    });
                }
                vias.push(ViaSpec {
                    net,
                    x_mm,
                    y_mm,
                    drill_mm,
                    pad_mm,
                });
            }
            "MountingHole" => {
                check_allowed_attrs(&tag, &["x", "y", "drill", "pad"])?;
                let x_mm = parse_f64_attr(&tag.attrs, "x", 0.0, tag.line)?;
                let y_mm = parse_f64_attr(&tag.attrs, "y", 0.0, tag.line)?;
                let drill_mm = parse_f64_attr(&tag.attrs, "drill", 3.2, tag.line)?;
                let pad_mm = parse_f64_attr(&tag.attrs, "pad", drill_mm + 2.0, tag.line)?;
                if drill_mm <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("MountingHole drill must be > 0 mm (got {drill_mm})"),
                    });
                }
                if pad_mm < 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!("MountingHole pad cannot be negative (got {pad_mm})"),
                    });
                }
                mounting_holes.push(MountingHoleSpec {
                    x_mm,
                    y_mm,
                    drill_mm,
                    pad_mm,
                });
            }
            kind @ ("IC" | "Connector" | "Header" | "Resistor" | "Capacitor" | "LED") => {
                check_allowed_attrs(
                    &tag,
                    &[
                        "id",
                        "part",
                        "type",
                        "value",
                        "lcsc",
                        "package",
                        "x",
                        "y",
                        "rot",
                        "layer",
                        "w",
                        "d",
                        "h",
                        "cplVerified",
                        "dnp",
                        "nets",
                    ],
                )?;
                let id = tag.attrs.get("id").cloned().ok_or_else(|| ParseError {
                    line: tag.line,
                    message: format!("<{kind}> requires an `id` attribute"),
                })?;
                if id.trim().is_empty() || id.contains(',') {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!(
                            "Invalid component id `{id}` (cannot be empty or contain commas)"
                        ),
                    });
                }
                let part = tag
                    .attrs
                    .get("part")
                    .or_else(|| tag.attrs.get("type"))
                    .or_else(|| tag.attrs.get("value"))
                    .cloned()
                    .unwrap_or_else(|| kind.to_string());
                let lcsc = tag
                    .attrs
                    .get("lcsc")
                    .cloned()
                    .unwrap_or_else(|| "UNASSIGNED".to_string());
                let package = tag
                    .attrs
                    .get("package")
                    .cloned()
                    .unwrap_or_else(|| "SMD".to_string());
                let x_mm = parse_f64_attr(&tag.attrs, "x", 0.0, tag.line)?;
                let y_mm = parse_f64_attr(&tag.attrs, "y", 0.0, tag.line)?;
                let rot_deg = parse_f64_attr(&tag.attrs, "rot", 0.0, tag.line)?;
                let layer_raw = tag.attrs.get("layer").map(String::as_str).unwrap_or("top");
                let layer = normalize_component_layer(layer_raw, tag.line)?;
                let (dw, dd, dh) = default_dims_for_kind(kind, &part, &package);
                let width_mm = parse_f64_attr(&tag.attrs, "w", dw, tag.line)?;
                let depth_mm = parse_f64_attr(&tag.attrs, "d", dd, tag.line)?;
                let height_mm = parse_f64_attr(&tag.attrs, "h", dh, tag.line)?;
                if width_mm <= 0.0 || depth_mm <= 0.0 || height_mm <= 0.0 {
                    return Err(ParseError {
                        line: tag.line,
                        message: format!(
                            "Component `{id}` dimensions must be > 0 mm (got w={width_mm}, d={depth_mm}, h={height_mm})"
                        ),
                    });
                }
                let cpl_verified = parse_bool_attr(&tag.attrs, "cplVerified", false, tag.line)?;
                let dnp = parse_bool_attr(&tag.attrs, "dnp", false, tag.line)?;
                let nets = tag
                    .attrs
                    .get("nets")
                    .map(|raw| {
                        raw.split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToString::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                components.push(ComponentSpec {
                    id,
                    kind: kind.to_string(),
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
                    dnp,
                    nets,
                });
            }
            other => {
                return Err(ParseError {
                    line: tag.line,
                    message: format!("Unknown CircuitForge tag `<{other}>`"),
                });
            }
        }

        if !tag.is_self_closing {
            tag_stack.push(tag.name);
        }
    }

    if !saw_board {
        return Err(ParseError {
            line: 1,
            message: "Missing <Board ...> root declaration".to_string(),
        });
    }
    if let Some(unclosed) = tag_stack.pop() {
        return Err(ParseError {
            line: lexer.line,
            message: format!("Unclosed tag `<{unclosed}>`"),
        });
    }

    Ok(CircuitDoc {
        name,
        board,
        enclosure,
        components,
        traces,
        vias,
        mounting_holes,
    })
}
