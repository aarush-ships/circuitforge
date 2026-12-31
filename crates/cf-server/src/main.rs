//! CircuitForge Loopback Server (127.0.0.1 only, CSPRNG CSRF token, strict Host/Origin/CSP,
//! bounded worker pool, serde_json parsing, and live BYOK AI via cf-ai).

use cf_api::{percent_decode, ApiResponse};
use cf_core::security::{constant_time_eq, fingerprint_key, validate_byok_base_url};
use serde::Deserialize;
use std::env;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

const INDEX_HTML: &str = include_str!("../../../packages/ui/index.html");
const APP_JS: &str = include_str!("../../../packages/ui/app.js");
const TOKENS_CSS: &str = include_str!("../../../packages/tokens/tokens.css");
const FONT_PLEX_SANS_400: &[u8] = include_bytes!("../../../packages/ui/fonts/plex-sans-400.woff2");
const FONT_PLEX_SANS_500: &[u8] = include_bytes!("../../../packages/ui/fonts/plex-sans-500.woff2");
const FONT_PLEX_MONO_400: &[u8] = include_bytes!("../../../packages/ui/fonts/plex-mono-400.woff2");
const ICON_PNG: &[u8] = include_bytes!("../../../site/icon.png");

const MAX_REQUEST_BYTES: usize = 2_000_000;
const MAX_HEADER_BYTES: usize = 32_768;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);
const WORKER_THREADS: usize = 16;
const QUEUE_CAPACITY: usize = 64;

const CSP_HEADER: &str = "default-src 'self'; style-src 'self'; script-src 'self'; font-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'self'";

struct SessionAiKey {
    base_url: String,
    api_key: Zeroizing<String>,
    allow_local_ollama: bool,
    fingerprint: String,
}

struct AppState {
    port: u16,
    expected_host: String,
    expected_origin: String,
    csrf_token: String,
    ai_session: Mutex<Option<SessionAiKey>>,
}

#[derive(Deserialize)]
struct CodeRequest {
    code: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifyKeyRequest {
    base_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    allow_local_ollama: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProposeDiffRequest {
    code: String,
    prompt: String,
    #[serde(default)]
    drc_summary: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    allow_local_ollama: Option<bool>,
}

fn generate_session_token() -> Result<String, getrandom::Error> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed)?;
    let mut hex = String::with_capacity(64);
    for b in seed {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(hex)
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {CSP_HEADER}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if let Err(e) = stream
        .write_all(header.as_bytes())
        .and_then(|()| stream.write_all(body))
    {
        if !matches!(e.kind(), ErrorKind::BrokenPipe | ErrorKind::ConnectionReset) {
            eprintln!("cf-server write error: {e}");
        }
    }
}

struct ParsedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

fn parse_strict_content_length(headers_raw: &str) -> Result<usize, (u16, &'static str)> {
    let mut found: Option<usize> = None;
    for line in headers_raw.lines().skip(1) {
        let Some((k, v)) = line.split_once(':') else {
            return Err((400, "Malformed header line"));
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("transfer-encoding") {
            return Err((400, "Transfer-Encoding is not supported"));
        }
        if key.eq_ignore_ascii_case("content-length") {
            if found.is_some() {
                return Err((400, "Duplicate Content-Length header"));
            }
            if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
                return Err((400, "Invalid Content-Length header"));
            }
            let parsed = val
                .parse::<usize>()
                .map_err(|_| (413, "Content-Length overflows limit"))?;
            if parsed > MAX_REQUEST_BYTES {
                return Err((413, "Request payload exceeds 2 MB limit"));
            }
            found = Some(parsed);
        }
    }
    Ok(found.unwrap_or(0))
}

fn read_http_request(stream: &mut TcpStream) -> Result<ParsedRequest, (u16, &'static str)> {
    let mut buf = Vec::with_capacity(8192);
    let mut chunk = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;
    let mut total_expected: usize = 0;

    loop {
        let n = stream
            .read(&mut chunk)
            .map_err(|_| (400, "Failed to read request"))?;
        if n == 0 {
            break;
        }
        if buf
            .len()
            .checked_add(n)
            .is_none_or(|len| len > MAX_REQUEST_BYTES)
        {
            return Err((413, "Request exceeds 2 MB limit"));
        }
        buf.extend_from_slice(&chunk[..n]);

        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                if pos > MAX_HEADER_BYTES {
                    return Err((431, "Header section too large"));
                }
                let head_str = std::str::from_utf8(&buf[..pos])
                    .map_err(|_| (400, "Headers must be valid UTF-8"))?;
                let end = pos.checked_add(4).ok_or((400, "Header offset overflow"))?;
                content_len = parse_strict_content_length(head_str)?;
                total_expected = end
                    .checked_add(content_len)
                    .ok_or((413, "Request length overflow"))?;
                if total_expected > MAX_REQUEST_BYTES {
                    return Err((413, "Request payload exceeds 2 MB limit"));
                }
                header_end = Some(end);
            } else if buf.len() > MAX_HEADER_BYTES {
                return Err((431, "Header section too large"));
            }
        }

        if header_end.is_some() && buf.len() >= total_expected {
            break;
        }
    }

    let end = header_end.ok_or((400, "Incomplete HTTP headers"))?;
    if buf.len() < total_expected {
        return Err((400, "Incomplete HTTP request body"));
    }

    let head_str =
        std::str::from_utf8(&buf[..end - 4]).map_err(|_| (400, "Headers must be valid UTF-8"))?;
    let mut lines = head_str.lines();
    let req_line = lines.next().ok_or((400, "Missing request line"))?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().ok_or((400, "Missing method"))?.to_string();
    let path = parts.next().ok_or((400, "Missing path"))?.to_string();
    let version = parts.next().ok_or((400, "Missing HTTP version"))?;
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err((400, "Unsupported HTTP version"));
    }

    let mut headers = Vec::new();
    for line in lines {
        let (k, v) = line.split_once(':').ok_or((400, "Malformed header"))?;
        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
    }

    let body = String::from_utf8(buf[end..end + content_len].to_vec())
        .map_err(|_| (400, "Request body must be valid UTF-8"))?;
    Ok(ParsedRequest {
        method,
        path,
        headers,
        body,
    })
}

fn check_host_header(headers: &[(String, String)], expected_host: &str) -> bool {
    let mut seen: Option<&str> = None;
    for (k, v) in headers {
        if k == "host" {
            if seen.is_some() {
                return false;
            }
            seen = Some(v.as_str());
        }
    }
    matches!(seen, Some(h) if h == expected_host)
}

fn check_origin_header(headers: &[(String, String)], expected_origin: &str) -> bool {
    for (k, v) in headers {
        if k == "sec-fetch-site" && v.eq_ignore_ascii_case("cross-site") {
            return false;
        }
        if k == "origin" && v != expected_origin {
            return false;
        }
    }
    true
}

fn check_csrf(headers: &[(String, String)], expected: &str) -> bool {
    let mut matched = false;
    for (k, v) in headers {
        if k == "x-cf-token" && constant_time_eq(v.as_bytes(), expected.as_bytes()) {
            matched = true;
        }
    }
    matched
}

fn status_line(code: u16) -> &'static str {
    match code {
        200 => "200 OK",
        400 => "400 Bad Request",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        413 => "413 Payload Too Large",
        422 => "422 Unprocessable Entity",
        431 => "431 Request Header Fields Too Large",
        503 => "503 Service Unavailable",
        _ => "500 Internal Server Error",
    }
}

fn send_json_error(stream: &mut TcpStream, code: u16, msg: &str) {
    let body = serde_json::json!({ "ok": false, "error": msg }).to_string();
    write_response(
        stream,
        status_line(code),
        "application/json",
        body.as_bytes(),
    );
}

fn send_api(stream: &mut TcpStream, resp: &ApiResponse) {
    write_response(
        stream,
        status_line(resp.status),
        "application/json",
        resp.body.as_bytes(),
    );
}

fn require_mutating_guards(
    stream: &mut TcpStream,
    headers: &[(String, String)],
    state: &AppState,
) -> bool {
    if !check_origin_header(headers, &state.expected_origin) {
        send_json_error(stream, 403, "Forbidden cross-origin request");
        return false;
    }
    if !check_csrf(headers, &state.csrf_token) {
        send_json_error(stream, 403, "Invalid CSRF token");
        return false;
    }
    true
}

fn handle_client(mut stream: TcpStream, state: Arc<AppState>) {
    if let Err(e) = stream.set_read_timeout(Some(SOCKET_TIMEOUT)) {
        eprintln!("cf-server set_read_timeout failed: {e}");
        return;
    }
    if let Err(e) = stream.set_write_timeout(Some(SOCKET_TIMEOUT)) {
        eprintln!("cf-server set_write_timeout failed: {e}");
        return;
    }

    let req = match read_http_request(&mut stream) {
        Ok(r) => r,
        Err((code, msg)) => {
            send_json_error(&mut stream, code, msg);
            return;
        }
    };

    if !check_host_header(&req.headers, &state.expected_host) {
        send_json_error(&mut stream, 403, "Invalid Host header");
        return;
    }

    let (route, query) = req.path.split_once('?').unwrap_or((&req.path, ""));

    match (req.method.as_str(), route) {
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
        ("GET", "/fonts/plex-sans-400.woff2") => {
            write_response(&mut stream, "200 OK", "font/woff2", FONT_PLEX_SANS_400)
        }
        ("GET", "/fonts/plex-sans-500.woff2") => {
            write_response(&mut stream, "200 OK", "font/woff2", FONT_PLEX_SANS_500)
        }
        ("GET", "/fonts/plex-mono-400.woff2") => {
            write_response(&mut stream, "200 OK", "font/woff2", FONT_PLEX_MONO_400)
        }
        ("GET", "/icon.png") | ("GET", "/favicon.ico") => {
            write_response(&mut stream, "200 OK", "image/png", ICON_PNG)
        }
        ("GET", "/api/health") => {
            let body = serde_json::json!({
                "status": "ok",
                "bind": "127.0.0.1",
                "port": state.port
            })
            .to_string();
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
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            match serde_json::from_str::<CodeRequest>(&req.body) {
                Ok(payload) => send_api(&mut stream, &cf_api::compile(&payload.code)),
                Err(_) => send_json_error(
                    &mut stream,
                    400,
                    "Invalid JSON payload; expected {\"code\": string}",
                ),
            }
        }
        ("POST", "/api/export-jlc") => {
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            match serde_json::from_str::<CodeRequest>(&req.body) {
                Ok(payload) => send_api(&mut stream, &cf_api::export_jlc(&payload.code)),
                Err(_) => send_json_error(
                    &mut stream,
                    400,
                    "Invalid JSON payload; expected {\"code\": string}",
                ),
            }
        }
        ("POST", "/api/export-jlc-zip") => {
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            match serde_json::from_str::<CodeRequest>(&req.body) {
                Ok(payload) => match cf_api::export_jlc_zip(&payload.code) {
                    Ok((bytes, filename)) => {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Disposition: attachment; filename=\"{filename}\"\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {CSP_HEADER}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        );
                        if let Err(e) = stream
                            .write_all(header.as_bytes())
                            .and_then(|()| stream.write_all(&bytes))
                        {
                            if !matches!(
                                e.kind(),
                                ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
                            ) {
                                eprintln!("cf-server write zip error: {e}");
                            }
                        }
                    }
                    Err(resp) => send_api(&mut stream, &resp),
                },
                Err(_) => send_json_error(
                    &mut stream,
                    400,
                    "Invalid JSON payload; expected {\"code\": string}",
                ),
            }
        }
        ("POST", "/api/export-step") => {
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            match serde_json::from_str::<CodeRequest>(&req.body) {
                Ok(payload) => match cf_api::export_step(&payload.code) {
                    Ok((step, filename)) => {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/step; charset=utf-8\r\nContent-Disposition: attachment; filename=\"{filename}\"\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {CSP_HEADER}\r\nConnection: close\r\n\r\n",
                            step.len()
                        );
                        if let Err(e) = stream
                            .write_all(header.as_bytes())
                            .and_then(|()| stream.write_all(step.as_bytes()))
                        {
                            if !matches!(
                                e.kind(),
                                ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
                            ) {
                                eprintln!("cf-server write step error: {e}");
                            }
                        }
                    }
                    Err(resp) => send_api(&mut stream, &resp),
                },
                Err(_) => send_json_error(
                    &mut stream,
                    400,
                    "Invalid JSON payload; expected {\"code\": string}",
                ),
            }
        }
        ("POST", "/api/ai/verify-key") => {
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            let payload = match serde_json::from_str::<VerifyKeyRequest>(&req.body) {
                Ok(p) => p,
                Err(_) => {
                    return send_json_error(
                        &mut stream,
                        400,
                        "Invalid JSON payload for verify-key",
                    );
                }
            };
            let key = Zeroizing::new(payload.api_key);
            let normalized_url =
                match validate_byok_base_url(&payload.base_url, payload.allow_local_ollama) {
                    Ok(u) => u,
                    Err(e) => return send_json_error(&mut stream, 400, &e.0),
                };
            match cf_ai::verify_provider_key(&normalized_url, &key, payload.allow_local_ollama) {
                Ok(provider) => {
                    let fp = if key.trim().is_empty() {
                        "local-ollama".to_string()
                    } else {
                        fingerprint_key(key.as_str())
                    };
                    match state.ai_session.lock() {
                        Ok(mut guard) => {
                            *guard = Some(SessionAiKey {
                                base_url: normalized_url,
                                api_key: key,
                                allow_local_ollama: payload.allow_local_ollama,
                                fingerprint: fp.clone(),
                            });
                            let body = serde_json::json!({
                                "ok": true,
                                "verified": true,
                                "provider": provider.as_str(),
                                "fingerprint": fp,
                                "storage": "session-memory-only"
                            })
                            .to_string();
                            write_response(
                                &mut stream,
                                "200 OK",
                                "application/json",
                                body.as_bytes(),
                            );
                        }
                        Err(_) => send_json_error(&mut stream, 500, "Session lock poisoned"),
                    }
                }
                Err(err) => {
                    let body = serde_json::json!({
                        "ok": false,
                        "verified": false,
                        "error": err.to_string()
                    })
                    .to_string();
                    write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        body.as_bytes(),
                    );
                }
            }
        }
        ("POST", "/api/ai/clear-key") => {
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            match state.ai_session.lock() {
                Ok(mut guard) => {
                    *guard = None;
                    write_response(
                        &mut stream,
                        "200 OK",
                        "application/json",
                        b"{\"ok\":true,\"cleared\":true}",
                    );
                }
                Err(_) => send_json_error(&mut stream, 500, "Session lock poisoned"),
            }
        }
        ("POST", "/api/ai/propose-diff") => {
            if !require_mutating_guards(&mut stream, &req.headers, &state) {
                return;
            }
            let payload = match serde_json::from_str::<ProposeDiffRequest>(&req.body) {
                Ok(p) => p,
                Err(_) => {
                    return send_json_error(
                        &mut stream,
                        400,
                        "Invalid JSON payload for propose-diff",
                    );
                }
            };
            let (base_url, api_key, allow_local_ollama, fp) = {
                let guard = match state.ai_session.lock() {
                    Ok(g) => g,
                    Err(_) => return send_json_error(&mut stream, 500, "Session lock poisoned"),
                };
                if let Some(sess) = guard.as_ref() {
                    (
                        sess.base_url.clone(),
                        Zeroizing::new(sess.api_key.as_str().to_string()),
                        sess.allow_local_ollama,
                        sess.fingerprint.clone(),
                    )
                } else if payload.allow_local_ollama.unwrap_or(false) {
                    let Some(u) = payload.base_url.clone() else {
                        return send_json_error(
                            &mut stream,
                            400,
                            "No AI key configured in this session",
                        );
                    };
                    (
                        u,
                        Zeroizing::new(String::new()),
                        true,
                        "local-ollama".to_string(),
                    )
                } else {
                    return send_json_error(
                        &mut stream,
                        400,
                        "No AI key configured. Set a BYOK key or configure local Ollama (no mock fallback diffs).",
                    );
                }
            };

            match cf_ai::propose_circuit_diff(
                &base_url,
                &api_key,
                payload.model.as_deref(),
                &payload.code,
                &payload.prompt,
                &payload.drc_summary,
                allow_local_ollama,
            ) {
                Ok(prop) => {
                    let body = serde_json::json!({
                        "ok": true,
                        "provider": prop.provider,
                        "model": prop.model,
                        "summary": prop.summary,
                        "code": prop.proposed_code,
                        "fingerprint": fp
                    })
                    .to_string();
                    write_response(&mut stream, "200 OK", "application/json", body.as_bytes());
                }
                Err(err) => send_json_error(&mut stream, 502, &err.to_string()),
            }
        }
        _ => send_json_error(&mut stream, 404, "Not found"),
    }
}

fn parse_port_env() -> Result<u16, String> {
    match env::var("CF_PORT") {
        Err(env::VarError::NotPresent) => Ok(47821),
        Err(e) => Err(format!("Invalid CF_PORT environment variable: {e}")),
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!(
                    "Invalid CF_PORT `{trimmed}` (must be integer 1..=65535)"
                ));
            }
            let port = trimmed
                .parse::<u16>()
                .map_err(|_| format!("CF_PORT `{trimmed}` out of range 1..=65535"))?;
            if port == 0 {
                return Err("CF_PORT cannot be 0".to_string());
            }
            Ok(port)
        }
    }
}

fn start_worker_pool(state: Arc<AppState>) -> mpsc::SyncSender<TcpStream> {
    let (tx, rx): (mpsc::SyncSender<TcpStream>, Receiver<TcpStream>) =
        mpsc::sync_channel(QUEUE_CAPACITY);
    let shared_rx = Arc::new(Mutex::new(rx));
    for idx in 0..WORKER_THREADS {
        let rx_clone = Arc::clone(&shared_rx);
        let st = Arc::clone(&state);
        if let Err(e) = thread::Builder::new()
            .name(format!("cf-worker-{idx}"))
            .spawn(move || loop {
                let conn = match rx_clone.lock() {
                    Ok(guard) => match guard.recv() {
                        Ok(s) => s,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                handle_client(conn, Arc::clone(&st));
            })
        {
            eprintln!("Failed to spawn worker thread {idx}: {e}");
            std::process::exit(3);
        }
    }
    tx
}

fn main() {
    let port = parse_port_env().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let csrf_token = generate_session_token().unwrap_or_else(|e| {
        eprintln!("Fatal: OS CSPRNG failed during startup: {e}");
        std::process::exit(4);
    });

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("Failed to bind {addr}: {e}");
        std::process::exit(2);
    });

    let state = Arc::new(AppState {
        port,
        expected_host: addr.clone(),
        expected_origin: format!("http://{addr}"),
        csrf_token,
        ai_session: Mutex::new(None),
    });

    let tx = start_worker_pool(Arc::clone(&state));
    println!("CircuitForge listening strictly on http://{addr}");

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                if let Err(TrySendError::Full(mut rejected)) = tx.try_send(stream) {
                    send_json_error(&mut rejected, 503, "Server busy");
                }
            }
            Err(e) => {
                eprintln!("Accept error: {e}");
            }
        }
    }
}
