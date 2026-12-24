//! CircuitForge Loopback Server (Pure Rust stdlib, 127.0.0.1 only, per-session CSRF token).

use cf_api::{json_escape, percent_decode, ApiResponse};
use std::collections::hash_map::RandomState;
use std::env;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

// The UI is compiled into the binary, so `cf-server` works from any directory
// (including when the VS Code extension launches it).
const INDEX_HTML: &str = include_str!("../../../packages/ui/index.html");
const APP_JS: &str = include_str!("../../../packages/ui/app.js");
const TOKENS_CSS: &str = include_str!("../../../packages/tokens/tokens.css");

struct AppState {
    csrf_token: String,
    key_fingerprint: Mutex<Option<String>>,
}

fn generate_session_token() -> String {
    let mut seed = [0u8; 24];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut seed);
    } else {
        // No /dev/urandom (Windows): RandomState keys come from the OS CSPRNG
        // (BCryptGenRandom), so mix several fresh hashers with the clock.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (i, chunk) in seed.chunks_mut(8).enumerate() {
            let mut h = RandomState::new().build_hasher();
            h.write_u128(nanos);
            h.write_usize(i);
            h.write_u32(std::process::id());
            let v = h.finish().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
    let digest = cf_core::security::sha256_bytes(&seed);
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        hex.push_str(&format!("{:02x}", b));
    }
    hex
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

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'self' vscode-webview: vscode-file:\r\nConnection: close\r\n\r\n",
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

fn status_line(code: u16) -> &'static str {
    match code {
        200 => "200 OK",
        400 => "400 Bad Request",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        422 => "422 Unprocessable Entity",
        _ => "500 Internal Server Error",
    }
}

fn send_api(stream: &mut TcpStream, resp: &ApiResponse) {
    write_response(
        stream,
        status_line(resp.status),
        "application/json",
        resp.body.as_bytes(),
    );
}

fn reject_csrf(stream: &mut TcpStream) {
    write_response(
        stream,
        "403 Forbidden",
        "application/json",
        b"{\"error\":\"Invalid CSRF token\"}",
    );
}

fn missing_code(stream: &mut TcpStream) {
    write_response(
        stream,
        "400 Bad Request",
        "application/json",
        b"{\"error\":\"Missing `code` field\"}",
    );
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
            let injected = INDEX_HTML.replace("__CF_CSRF_TOKEN__", &state.csrf_token);
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                injected.as_bytes(),
            );
        }
        ("GET", "/tokens.css") => write_response(
            &mut stream,
            "200 OK",
            "text/css; charset=utf-8",
            TOKENS_CSS.as_bytes(),
        ),
        ("GET", "/app.js") => write_response(
            &mut stream,
            "200 OK",
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes(),
        ),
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
            let mut q = String::new();
            let mut basic_only = false;
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k == "q" {
                        q = percent_decode(v);
                    } else if k == "basic" && v == "1" {
                        basic_only = true;
                    }
                }
            }
            send_api(&mut stream, &cf_api::parts(&q, basic_only));
        }
        ("POST", "/api/compile") => {
            if !check_csrf(&headers, &state.csrf_token) {
                return reject_csrf(&mut stream);
            }
            match extract_json_string(&body, "code") {
                Some(code) => send_api(&mut stream, &cf_api::compile(&code)),
                None => missing_code(&mut stream),
            }
        }
        ("POST", "/api/export-jlc") => {
            if !check_csrf(&headers, &state.csrf_token) {
                return reject_csrf(&mut stream);
            }
            match extract_json_string(&body, "code") {
                Some(code) => send_api(&mut stream, &cf_api::export_jlc(&code)),
                None => missing_code(&mut stream),
            }
        }
        ("POST", "/api/ai/validate-key") => {
            if !check_csrf(&headers, &state.csrf_token) {
                return reject_csrf(&mut stream);
            }
            let base_url = extract_json_string(&body, "baseUrl").unwrap_or_default();
            let raw_key = extract_json_string(&body, "apiKey").unwrap_or_default();
            let allow_ollama = extract_json_bool(&body, "allowLocalOllama");
            match cf_api::validate_key(&base_url, &raw_key, allow_ollama) {
                Ok(fp) => {
                    if let Ok(mut guard) = state.key_fingerprint.lock() {
                        *guard = Some(fp.clone());
                    }
                    write_response(
                        &mut stream,
                        "200 OK",
                        "application/json",
                        cf_api::key_ok_json(&fp).as_bytes(),
                    );
                }
                Err(resp) => send_api(&mut stream, &resp),
            }
        }
        _ => write_response(
            &mut stream,
            "404 Not Found",
            "application/json",
            b"{\"error\":\"Not found\"}",
        ),
    }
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

    let state = Arc::new(AppState {
        csrf_token: generate_session_token(),
        key_fingerprint: Mutex::new(None),
    });

    println!("CircuitForge listening strictly on http://{}", addr);

    for stream in listener.incoming().flatten() {
        let st = Arc::clone(&state);
        thread::spawn(move || handle_client(stream, st));
    }
}
