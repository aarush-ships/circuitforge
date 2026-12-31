use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct TestServer {
    child: Child,
    port: u16,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn pick_free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn spawn_server() -> TestServer {
    let bin = env!("CARGO_BIN_EXE_cf-server");
    for attempt in 0..8 {
        let port = pick_free_port();
        let child = Command::new(bin)
            .env("CF_PORT", port.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn cf-server");

        let mut srv = TestServer { child, port };
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = srv.child.try_wait() {
                // Port collision or early exit; retry with a new port.
                break;
            }
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return srv;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if attempt == 7 {
            drop(srv);
            panic!("cf-server failed to listen after 8 attempts (last port {port})");
        }
        drop(srv);
    }
    unreachable!()
}

fn raw_http(port: u16, req: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.write_all(req.as_bytes()).expect("write request");
    let mut out = Vec::new();
    let _ = stream.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn fetch_csrf(port: u16) -> String {
    let resp = raw_http(
        port,
        &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    let marker = "name=\"cf-csrf-token\" content=\"";
    let start = resp.find(marker).expect("csrf meta present") + marker.len();
    let end = resp[start..].find('"').expect("csrf meta end");
    resp[start..start + end].to_string()
}

#[test]
fn health_omits_key_fingerprint_and_csp_is_strict() {
    let srv = spawn_server();
    let resp = raw_http(
        srv.port,
        &format!(
            "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            srv.port
        ),
    );
    assert!(resp.starts_with("HTTP/1.1 200 OK"), "resp={resp}");
    assert!(
        !resp.contains("keyFingerprint"),
        "health must omit keyFingerprint: {resp}"
    );
    assert!(
        !resp.contains("vscode-webview:"),
        "CSP must not allow arbitrary vscode-webview: {resp}"
    );
    assert!(
        !resp.contains("'unsafe-inline'"),
        "CSP must drop unsafe-inline: {resp}"
    );
    assert!(
        resp.contains("frame-ancestors 'self'"),
        "CSP must restrict frame-ancestors: {resp}"
    );
}

#[test]
fn rejects_dns_rebinding_host_and_cross_origin_mutating_request() {
    let srv = spawn_server();
    let bad_host = raw_http(
        srv.port,
        "GET /api/health HTTP/1.1\r\nHost: evil.attacker.example\r\nConnection: close\r\n\r\n",
    );
    assert!(
        bad_host.starts_with("HTTP/1.1 403"),
        "bad host must 403: {bad_host}"
    );

    let token = fetch_csrf(srv.port);
    let bad_origin = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: https://evil.example\r\nX-CF-Token: {token}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            srv.port
        ),
    );
    assert!(
        bad_origin.starts_with("HTTP/1.1 403"),
        "bad origin must 403: {bad_origin}"
    );
}

#[test]
fn rejects_transfer_encoding_and_bad_or_duplicate_content_length() {
    let srv = spawn_server();
    let te = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n\r\n",
            srv.port
        ),
    );
    assert!(
        te.starts_with("HTTP/1.1 400") || te.starts_with("HTTP/1.1 501"),
        "TE must fail: {te}"
    );

    let dup_cl = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 2\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            srv.port
        ),
    );
    assert!(
        dup_cl.starts_with("HTTP/1.1 400"),
        "duplicate CL must 400: {dup_cl}"
    );

    let alpha_cl = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 12abc\r\nConnection: close\r\n\r\n",
            srv.port
        ),
    );
    assert!(
        alpha_cl.starts_with("HTTP/1.1 400"),
        "non-numeric CL must 400: {alpha_cl}"
    );

    let huge_cl = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 18446744073709551615\r\nConnection: close\r\n\r\n",
            srv.port
        ),
    );
    assert!(
        huge_cl.starts_with("HTTP/1.1 400") || huge_cl.starts_with("HTTP/1.1 413"),
        "huge CL must fail: {huge_cl}"
    );
}

#[test]
fn parses_valid_json_with_serde_and_rejects_malformed_json() {
    let srv = spawn_server();
    let token = fetch_csrf(srv.port);
    let body = "{\"code\":\"not a circuit\"}";
    let bad_json_body = "{code: broken}";

    let ok_req = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: http://127.0.0.1:{}\r\nX-CF-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            srv.port, srv.port, body.len()
        ),
    );
    assert!(
        ok_req.starts_with("HTTP/1.1 422"),
        "parse error should return 422: {ok_req}"
    );

    let bad_json = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: http://127.0.0.1:{}\r\nX-CF-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bad_json_body}",
            srv.port, srv.port, bad_json_body.len()
        ),
    );
    assert!(
        bad_json.starts_with("HTTP/1.1 400"),
        "malformed json must return 400: {bad_json}"
    );

    // CSRF with invalid token
    let bad_csrf = raw_http(
        srv.port,
        &format!(
            "POST /api/compile HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-CF-Token: wrong\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            srv.port, body.len()
        ),
    );
    assert!(
        bad_csrf.starts_with("HTTP/1.1 403"),
        "bad csrf must 403: {bad_csrf}"
    );
}

#[test]
fn export_zip_and_step_endpoints_return_real_artifacts() {
    let srv = spawn_server();
    let token = fetch_csrf(srv.port);
    let body = serde_json::json!({
        "code": "<Board size={[50, 40]} layers={2}><Enclosure wall={2.0} clearance={1.0} height={14.0} /><MountingHole x={4} y={4} drill={3.2} /><Resistor id=\"R1\" value=\"10k\" lcsc=\"C17414\" package=\"0805\" x={20} y={20} /></Board>"
    })
    .to_string();

    // Verify ZIP magic bytes
    let mut stream = TcpStream::connect(("127.0.0.1", srv.port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let req = format!(
        "POST /api/export-jlc-zip HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: http://127.0.0.1:{}\r\nX-CF-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        srv.port, srv.port, body.len()
    );
    stream.write_all(req.as_bytes()).unwrap();
    let mut zip_resp = Vec::new();
    stream.read_to_end(&mut zip_resp).unwrap();
    let sep = zip_resp.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&zip_resp[..sep]);
    let zip_body = &zip_resp[sep + 4..];
    assert!(head.starts_with("HTTP/1.1 200 OK"), "head={head}");
    assert!(head.contains("application/zip"), "head={head}");
    assert!(
        zip_body.starts_with(b"PK\x03\x04"),
        "expected real ZIP magic bytes"
    );

    // Verify STEP ISO-10303-21 output
    let step_resp = raw_http(
        srv.port,
        &format!(
            "POST /api/export-step HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: http://127.0.0.1:{}\r\nX-CF-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            srv.port, srv.port, body.len()
        ),
    );
    assert!(step_resp.starts_with("HTTP/1.1 200 OK"), "step={step_resp}");
    assert!(
        step_resp.contains("ISO-10303-21;"),
        "step missing ISO-10303-21 header"
    );
    assert!(
        step_resp.contains("MANIFOLD_SOLID_BREP"),
        "step missing B-Rep solid"
    );
}
