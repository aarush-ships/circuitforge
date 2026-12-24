//! CircuitForge Loopback Server (Pure Rust stdlib, 127.0.0.1 only, per-session CSRF token).

use cf_core::{drc, export, ir, security};
use cf_parts::search_parts;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

struct AppState {
    csrf_token: String,
    ui_dir: PathBuf,
    tokens_dir: PathBuf,
    key_fingerprint: Mutex<Option<String>>,
}

fn generate_session_token() -> String {
    let mut seed = [0u8; 24];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut seed);
    } else {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let bytes = nanos.to_le_bytes();
        for (i, b) in seed.iter_mut().enumerate() {
            *b = bytes[i % bytes.len()] ^ ((i as u8).wrapping_mul(37));
        }
    }
    let digest = security::sha256_bytes(&seed);
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        hex.push_str(&format!("{:02x}", b));
    }
    hex
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Extract a JSON string value by key from a flat JSON object body (fail-fast).
fn extract_json_string(body: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = body.find(&needle)?;
    let rest = &body[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let mut chars = after_colon[1..].chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    other => out.push(other),
                }
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_json_bool(body: &str, key: &str) -> bool {
    let needle = format!("\"{}\"", key);
    if let Some(idx) = body.find(&needle) {
        let rest = &body[idx + needle.len()..];
        if let Some(colon) = rest.find(':') {
            let val = rest[colon + 1..].trim_start();
            return val.starts_with("true");
        }
    }
    false
}

fn serialize_compile_json(doc: &ir::CircuitDoc, report: &drc::DrcReport) -> String {
    let mut comps = String::from("[");
    for (i, c) in doc.components.iter().enumerate() {
        if i > 0 {
            comps.push(',');
        }
        comps.push_str(&format!(
            "{{\"id\":\"{}\",\"kind\":\"{}\",\"part\":\"{}\",\"lcsc\":\"{}\",\"package\":\"{}\",\"x\":{:.3},\"y\":{:.3},\"rot\":{:.1},\"layer\":\"{}\",\"w\":{:.2},\"d\":{:.2},\"h\":{:.2},\"cplVerified\":{}}}",
            json_escape(&c.id), json_escape(&c.kind), json_escape(&c.part), json_escape(&c.lcsc),
            json_escape(&c.package), c.x_mm, c.y_mm, c.rot_deg, json_escape(&c.layer),
            c.width_mm, c.depth_mm, c.height_mm, c.cpl_verified
        ));
    }
    comps.push(']');

    let mut traces = String::from("[");
    for (i, t) in doc.traces.iter().enumerate() {
        if i > 0 {
            traces.push(',');
        }
        traces.push_str(&format!(
            "{{\"net\":\"{}\",\"x1\":{:.3},\"y1\":{:.3},\"x2\":{:.3},\"y2\":{:.3},\"width\":{:.3},\"layer\":\"{}\"}}",
            json_escape(&t.net), t.x1, t.y1, t.x2, t.y2, t.width_mm, json_escape(&t.layer)
        ));
    }
    traces.push(']');

    let mut vias = String::from("[");
    for (i, v) in doc.vias.iter().enumerate() {
        if i > 0 {
            vias.push(',');
        }
        vias.push_str(&format!(
            "{{\"net\":\"{}\",\"x\":{:.3},\"y\":{:.3},\"drill\":{:.3},\"pad\":{:.3}}}",
            json_escape(&v.net),
            v.x_mm,
            v.y_mm,
            v.drill_mm,
            v.pad_mm
        ));
    }
    vias.push(']');

    let mut issues = String::from("[");
    for (i, iss) in report.issues.iter().enumerate() {
        if i > 0 {
            issues.push(',');
        }
        let sev = match iss.severity {
            drc::Severity::Error => "error",
            drc::Severity::Warning => "warning",
        };
        issues.push_str(&format!(
            "{{\"code\":\"{}\",\"severity\":\"{}\",\"target\":\"{}\",\"message\":\"{}\"}}",
            json_escape(&iss.code),
            sev,
            json_escape(&iss.target),
            json_escape(&iss.message)
        ));
    }
    issues.push(']');

    format!(
        "{{\"ok\":true,\"name\":\"{}\",\"board\":{{\"w\":{:.2},\"h\":{:.2},\"thickness\":{:.2},\"layers\":{},\"mask\":\"{}\"}},\"enclosure\":{{\"enabled\":{},\"wall\":{:.2},\"clearance\":{:.2},\"height\":{:.2},\"style\":\"{}\"}},\"components\":{},\"traces\":{},\"vias\":{},\"drc\":{{\"errors\":{},\"warnings\":{},\"issues\":{}}}}}",
        json_escape(&doc.name),
        doc.board.width_mm, doc.board.height_mm, doc.board.thickness_mm, doc.board.layers,
        json_escape(&doc.board.mask_color),
        doc.enclosure.enabled, doc.enclosure.wall_mm, doc.enclosure.clearance_mm, doc.enclosure.height_mm,
        json_escape(&doc.enclosure.style),
        comps, traces, vias, report.errors, report.warnings, issues
    )
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'; img-src 'self' data:; connect-src 'self'\r\nConnection: close\r\n\r\n",
        status, content_type, body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
}

/// Method, path, headers and body of a parsed HTTP request.
type ParsedRequest = (String, String, Vec<(String, String)>, String);

fn read_http_request(stream: &mut TcpStream) -> Option<ParsedRequest> {
    let mut buf = Vec::with_capacity(8192);
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;

    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > 2_000_000 {
            return None; // Hard 2 MB request limit against memory exhaustion
        }
        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let head_str = String::from_utf8_lossy(&buf[..pos]);
                for line in head_str.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse::<usize>().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(end) = header_end {
            if buf.len() >= end + content_len {
                break;
            }
        }
    }

    let end = header_end?;
    let head_str = String::from_utf8_lossy(&buf[..end - 4]);
    let mut lines = head_str.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    let body_bytes = &buf[end..buf.len().min(end + content_len)];
    let body = String::from_utf8_lossy(body_bytes).to_string();
    Some((method, path, headers, body))
}

fn check_csrf(headers: &[(String, String)], expected: &str) -> bool {
    headers
        .iter()
        .any(|(k, v)| k == "x-cf-token" && v == expected)
}

fn handle_client(mut stream: TcpStream, state: Arc<AppState>) {
    let (method, path, headers, body) = match read_http_request(&mut stream) {
        Some(req) => req,
        None => {
            write_response(
                &mut stream,
                "400 Bad Request",
                "application/json",
                b"{\"error\":\"Malformed request\"}",
            );
            return;
        }
    };

    let (route, query) = path.split_once('?').unwrap_or((&path, ""));

    match (method.as_str(), route) {
        ("GET", "/") | ("GET", "/index.html") => {
            let html_path = state.ui_dir.join("index.html");
            match fs::read_to_string(&html_path) {
                Ok(html) => {
                    let injected = html.replace("__CF_CSRF_TOKEN__", &state.csrf_token);
                    write_response(
                        &mut stream,
                        "200 OK",
                        "text/html; charset=utf-8",
                        injected.as_bytes(),
                    );
                }
                Err(_) => write_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "text/plain",
                    b"UI bundle missing",
                ),
            }
        }
        ("GET", "/tokens.css") => match fs::read(state.tokens_dir.join("tokens.css")) {
            Ok(bytes) => write_response(&mut stream, "200 OK", "text/css; charset=utf-8", &bytes),
            Err(_) => write_response(&mut stream, "404 Not Found", "text/plain", b"Not found"),
        },
        ("GET", "/app.js") => match fs::read(state.ui_dir.join("app.js")) {
            Ok(bytes) => write_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                &bytes,
            ),
            Err(_) => write_response(&mut stream, "404 Not Found", "text/plain", b"Not found"),
        },
        ("GET", "/api/health") => {
            let fp = state.key_fingerprint.lock().ok().and_then(|g| g.clone());
            let body = format!(
                "{{\"status\":\"ok\",\"bind\":\"127.0.0.1\",\"keyFingerprint\":{}}}",
                fp.map(|s| format!("\"{}\"", json_escape(&s)))
                    .unwrap_or_else(|| "null".to_string())
            );
            write_response(&mut stream, "200 OK", "application/json", body.as_bytes());
        }
        ("GET", "/api/parts") => {
            let mut q = "";
            let mut basic_only = false;
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k == "q" {
                        q = v;
                    } else if k == "basic" && v == "1" {
                        basic_only = true;
                    }
                }
            }
            let decoded_q = q.replace("%20", " ").replace('+', " ");
            let hits = search_parts(&decoded_q, basic_only);
            let mut out = String::from("{\"parts\":[");
            for (i, p) in hits.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "{{\"lcsc\":\"{}\",\"mpn\":\"{}\",\"category\":\"{}\",\"package\":\"{}\",\"feeder\":\"{}\",\"jlcStock\":{},\"lcscStock\":{},\"priceUsd\":{:.4},\"cplOffset\":{:.1}}}",
                    p.lcsc, json_escape(p.mpn), p.category, p.package, p.feeder_type,
                    p.jlc_smt_stock, p.lcsc_retail_stock, p.unit_price_usd, p.cpl_offset_deg
                ));
            }
            out.push_str("]}");
            write_response(&mut stream, "200 OK", "application/json", out.as_bytes());
        }
        ("POST", "/api/compile") => {
            if !check_csrf(&headers, &state.csrf_token) {
                write_response(
                    &mut stream,
                    "403 Forbidden",
                    "application/json",
                    b"{\"error\":\"Invalid CSRF token\"}",
                );
                return;
            }
            let code = match extract_json_string(&body, "code") {
                Some(c) => c,
                None => {
                    write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        b"{\"error\":\"Missing `code` field\"}",
                    );
                    return;
                }
            };
            match ir::parse_circuit_tsx(&code) {
                Ok(doc) => {
                    let report = drc::run_drc(&doc);
                    let resp = serialize_compile_json(&doc, &report);
                    write_response(&mut stream, "200 OK", "application/json", resp.as_bytes());
                }
                Err(err) => {
                    let resp = format!(
                        "{{\"ok\":false,\"line\":{},\"error\":\"{}\"}}",
                        err.line,
                        json_escape(&err.message)
                    );
                    write_response(
                        &mut stream,
                        "422 Unprocessable Entity",
                        "application/json",
                        resp.as_bytes(),
                    );
                }
            }
        }
        ("POST", "/api/export-jlc") => {
            if !check_csrf(&headers, &state.csrf_token) {
                write_response(
                    &mut stream,
                    "403 Forbidden",
                    "application/json",
                    b"{\"error\":\"Invalid CSRF token\"}",
                );
                return;
            }
            let code = match extract_json_string(&body, "code") {
                Some(c) => c,
                None => {
                    write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        b"{\"error\":\"Missing `code` field\"}",
                    );
                    return;
                }
            };
            match ir::parse_circuit_tsx(&code) {
                Ok(doc) => {
                    let report = drc::run_drc(&doc);
                    let bundle = export::generate_jlc_export(&doc);
                    let resp = format!(
                        "{{\"ok\":true,\"drcErrors\":{},\"files\":{{\"Edge.Cuts.gbr\":\"{}\",\"F.Cu.gbr\":\"{}\",\"B.Cu.gbr\":\"{}\",\"drill.drl\":\"{}\",\"BOM.csv\":\"{}\",\"CPL.csv\":\"{}\"}}}}",
                        report.errors,
                        json_escape(&bundle.edge_cuts_gbr),
                        json_escape(&bundle.f_cu_gbr),
                        json_escape(&bundle.b_cu_gbr),
                        json_escape(&bundle.drill_drl),
                        json_escape(&bundle.bom_csv),
                        json_escape(&bundle.cpl_csv)
                    );
                    write_response(&mut stream, "200 OK", "application/json", resp.as_bytes());
                }
                Err(err) => {
                    let resp = format!(
                        "{{\"ok\":false,\"error\":\"{}\"}}",
                        json_escape(&err.message)
                    );
                    write_response(
                        &mut stream,
                        "422 Unprocessable Entity",
                        "application/json",
                        resp.as_bytes(),
                    );
                }
            }
        }
        ("POST", "/api/ai/validate-key") => {
            if !check_csrf(&headers, &state.csrf_token) {
                write_response(
                    &mut stream,
                    "403 Forbidden",
                    "application/json",
                    b"{\"error\":\"Invalid CSRF token\"}",
                );
                return;
            }
            let base_url = extract_json_string(&body, "baseUrl").unwrap_or_default();
            let raw_key = extract_json_string(&body, "apiKey").unwrap_or_default();
            let allow_ollama = extract_json_bool(&body, "allowLocalOllama");

            if let Err(err) = security::validate_byok_base_url(&base_url, allow_ollama) {
                let resp = format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape(&err.0));
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    resp.as_bytes(),
                );
                return;
            }
            if raw_key.trim().is_empty() && !allow_ollama {
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    b"{\"ok\":false,\"error\":\"API key cannot be empty\"}",
                );
                return;
            }
            let fp = if raw_key.trim().is_empty() {
                "local-ollama".to_string()
            } else {
                security::fingerprint_key(&raw_key)
            };
            if let Ok(mut guard) = state.key_fingerprint.lock() {
                *guard = Some(fp.clone());
            }
            let resp = format!("{{\"ok\":true,\"fingerprint\":\"{}\"}}", json_escape(&fp));
            write_response(&mut stream, "200 OK", "application/json", resp.as_bytes());
        }
        _ => write_response(
            &mut stream,
            "404 Not Found",
            "application/json",
            b"{\"error\":\"Not found\"}",
        ),
    }
}

fn resolve_asset_dirs() -> (PathBuf, PathBuf) {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let ui = cwd.join("packages").join("ui");
    let tokens = cwd.join("packages").join("tokens");
    if ui.exists() && tokens.exists() {
        return (ui, tokens);
    }
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or(cwd);
    (exe_dir.join("ui"), exe_dir.join("tokens"))
}

fn main() {
    let port: u16 = env::var("CF_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(47821);
    let addr = format!("127.0.0.1:{}", port);
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("Failed to bind {}: {}", addr, e);
        std::process::exit(2);
    });

    let (ui_dir, tokens_dir) = resolve_asset_dirs();
    let state = Arc::new(AppState {
        csrf_token: generate_session_token(),
        ui_dir,
        tokens_dir,
        key_fingerprint: Mutex::new(None),
    });

    println!("CircuitForge listening strictly on http://{}", addr);

    for stream in listener.incoming().flatten() {
        let st = Arc::clone(&state);
        thread::spawn(move || handle_client(stream, st));
    }
}
