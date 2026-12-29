//! Real BYOK HTTPS AI client for CircuitForge.
//!
//! Supports OpenRouter, OpenAI, Anthropic, Google Gemini, and local Ollama.
//! Every outbound request enforces:
//! - Strict SSRF URL validation (`cf_core::security::resolve_and_pin_endpoint`)
//! - Socket-level DNS IP pinning via custom `ureq::unversioned::resolver::Resolver`
//! - `max_redirects(0)` with manual hop-by-hop redirect revalidation (max 3 hops)
//! - Explicit connect + global request timeouts and bounded response size
//! - `Zeroizing<String>` handling so raw API keys are never echoed or logged

use cf_core::security::{resolve_and_pin_endpoint, validate_redirect_target};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::Agent;
use url::{Host, Url};
use zeroize::Zeroizing;

const MAX_REDIRECT_HOPS: usize = 3;
const MAX_RESPONSE_BYTES: u64 = 1_000_000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderKind {
    OpenRouter,
    OpenAi,
    Anthropic,
    Gemini,
    Ollama,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::OpenRouter => "openrouter",
            ProviderKind::OpenAi => "openai",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Ollama => "ollama",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            ProviderKind::OpenRouter => "google/gemini-2.5-flash",
            ProviderKind::OpenAi => "gpt-4o-mini",
            ProviderKind::Anthropic => "claude-3-5-sonnet-latest",
            ProviderKind::Gemini => "gemini-2.5-flash",
            ProviderKind::Ollama => "qwen2.5-coder:7b",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    BlockedUrl(String),
    MissingKey,
    HttpStatus { status: u16, message: String },
    Network(String),
    TooManyRedirects,
    InvalidResponse(String),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiError::BlockedUrl(msg) => write!(f, "Blocked endpoint URL: {msg}"),
            AiError::MissingKey => write!(f, "API key is required for cloud providers"),
            AiError::HttpStatus { status, message } => {
                write!(f, "Provider returned HTTP {status}: {message}")
            }
            AiError::Network(msg) => write!(f, "Network error: {msg}"),
            AiError::TooManyRedirects => {
                write!(f, "Exceeded maximum redirect hops ({MAX_REDIRECT_HOPS})")
            }
            AiError::InvalidResponse(msg) => write!(f, "Invalid provider response: {msg}"),
        }
    }
}

impl std::error::Error for AiError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiProposal {
    pub provider: String,
    pub model: String,
    pub summary: String,
    pub proposed_code: String,
}

#[derive(Debug)]
struct PinnedResolver {
    addr: SocketAddr,
}

impl Resolver for PinnedResolver {
    fn resolve(
        &self,
        _uri: &Uri,
        _config: &Config,
        _timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut addrs = self.empty();
        addrs.push(self.addr);
        Ok(addrs)
    }
}

fn build_pinned_agent(pinned_addr: SocketAddr) -> Agent {
    let config = Config::builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build();
    Agent::with_parts(
        config,
        DefaultConnector::default(),
        PinnedResolver { addr: pinned_addr },
    )
}

fn redact_secret(text: &str, api_key: &str) -> String {
    let key = api_key.trim();
    if key.is_empty() {
        return text.chars().take(240).collect();
    }
    text.replace(key, "[REDACTED]").chars().take(240).collect()
}

pub fn detect_provider(url: &Url) -> ProviderKind {
    match url.host() {
        Some(Host::Domain(d)) => {
            let h = d.to_ascii_lowercase();
            let h = h.trim_end_matches('.');
            if h.contains("openrouter.ai") {
                ProviderKind::OpenRouter
            } else if h.contains("anthropic.com") {
                ProviderKind::Anthropic
            } else if h.contains("googleapis.com") {
                ProviderKind::Gemini
            } else if h == "localhost" || h.ends_with(".localhost") {
                ProviderKind::Ollama
            } else {
                ProviderKind::OpenAi
            }
        }
        Some(Host::Ipv4(v4)) if v4.is_loopback() => ProviderKind::Ollama,
        Some(Host::Ipv6(v6)) if v6.is_loopback() => ProviderKind::Ollama,
        _ => ProviderKind::OpenAi,
    }
}

fn send_pinned_request(
    method: &str,
    start_url: &str,
    headers: &[(&str, &str)],
    json_body: Option<&str>,
    api_key_for_redaction: &str,
    allow_local_ollama: bool,
) -> Result<(u16, String), AiError> {
    let (mut current_url, mut pinned_addr) =
        resolve_and_pin_endpoint(start_url, allow_local_ollama)
            .map_err(|e| AiError::BlockedUrl(e.0))?;

    for hop in 0..=MAX_REDIRECT_HOPS {
        let agent = build_pinned_agent(pinned_addr);
        let url_str = current_url.as_str().to_string();
        let response_res = if method == "POST" {
            let mut req = agent.post(&url_str);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            req = req.header("Content-Type", "application/json");
            req.send(json_body.unwrap_or("{}"))
        } else {
            let mut req = agent.get(&url_str);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            req.call()
        };

        let mut resp = response_res
            .map_err(|e| AiError::Network(redact_secret(&e.to_string(), api_key_for_redaction)))?;
        let status = resp.status().as_u16();

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECT_HOPS {
                return Err(AiError::TooManyRedirects);
            }
            let location = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    AiError::InvalidResponse("Redirect missing Location header".to_string())
                })?;
            let (next_url, next_addr) =
                validate_redirect_target(&current_url, location, allow_local_ollama)
                    .map_err(|e| AiError::BlockedUrl(e.0))?;
            current_url = next_url;
            pinned_addr = next_addr;
            continue;
        }

        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|e| AiError::Network(redact_secret(&e.to_string(), api_key_for_redaction)))?;
        return Ok((status, body));
    }

    Err(AiError::TooManyRedirects)
}

fn auth_headers(provider: ProviderKind, api_key: &str) -> Vec<(&'static str, String)> {
    let trimmed = api_key.trim();
    match provider {
        ProviderKind::Anthropic => vec![
            ("x-api-key", trimmed.to_string()),
            ("anthropic-version", "2023-06-01".to_string()),
        ],
        ProviderKind::Gemini => vec![("x-goog-api-key", trimmed.to_string())],
        ProviderKind::Ollama => {
            if trimmed.is_empty() {
                Vec::new()
            } else {
                vec![("Authorization", format!("Bearer {trimmed}"))]
            }
        }
        ProviderKind::OpenRouter | ProviderKind::OpenAi => {
            vec![("Authorization", format!("Bearer {trimmed}"))]
        }
    }
}

/// Live credential / connectivity check against the real configured provider endpoint.
pub fn verify_provider_key(
    base_url: &str,
    api_key: &Zeroizing<String>,
    allow_local_ollama: bool,
) -> Result<ProviderKind, AiError> {
    let (parsed, _) = resolve_and_pin_endpoint(base_url, allow_local_ollama)
        .map_err(|e| AiError::BlockedUrl(e.0))?;
    let provider = detect_provider(&parsed);

    if api_key.trim().is_empty() && provider != ProviderKind::Ollama {
        return Err(AiError::MissingKey);
    }

    let base = parsed.as_str().trim_end_matches('/');
    let probe_url = match provider {
        ProviderKind::Ollama => {
            let root = base.strip_suffix("/v1").unwrap_or(base);
            format!("{root}/api/tags")
        }
        ProviderKind::OpenRouter
        | ProviderKind::OpenAi
        | ProviderKind::Anthropic
        | ProviderKind::Gemini => {
            format!("{base}/models")
        }
    };

    let owned_headers = auth_headers(provider, api_key.as_str());
    let header_refs: Vec<(&str, &str)> = owned_headers
        .iter()
        .map(|(k, v)| (*k, v.as_str()))
        .collect();

    let (status, body) = send_pinned_request(
        "GET",
        &probe_url,
        &header_refs,
        None,
        api_key.as_str(),
        allow_local_ollama,
    )?;

    if !(200..300).contains(&status) {
        return Err(AiError::HttpStatus {
            status,
            message: redact_secret(&body, api_key.as_str()),
        });
    }
    Ok(provider)
}

fn system_prompt() -> &'static str {
    "You are CircuitForge AI. Return ONLY a strict JSON object with keys \"summary\" and \"code\". \
The \"code\" field must contain the complete updated CircuitForge TSX starting with <Board ...> and ending with </Board> (or full export default function). \
Never set cplVerified=\"true\" on newly inserted parts."
}

fn extract_proposal_from_text(
    raw: &str,
    provider: ProviderKind,
    model: String,
) -> Result<AiProposal, AiError> {
    let trimmed = raw.trim();
    let candidate = if let Some(start) = trimmed.find("```json") {
        let rest = &trimmed[start + 7..];
        rest.split("```").next().unwrap_or(rest).trim()
    } else if let Some(start) = trimmed.find("```") {
        let rest = &trimmed[start + 3..];
        rest.split("```").next().unwrap_or(rest).trim()
    } else {
        trimmed
    };

    #[derive(Deserialize)]
    struct WireProposal {
        summary: Option<String>,
        code: String,
    }

    if let Ok(p) = serde_json::from_str::<WireProposal>(candidate) {
        if !p.code.contains("<Board") {
            return Err(AiError::InvalidResponse(
                "Model JSON `code` field did not include a <Board> declaration".to_string(),
            ));
        }
        return Ok(AiProposal {
            provider: provider.as_str().to_string(),
            model,
            summary: p
                .summary
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Proposed circuit update".to_string()),
            proposed_code: p.code,
        });
    }

    Err(AiError::InvalidResponse(
        "Model did not return valid JSON {\"summary\", \"code\"}".to_string(),
    ))
}

/// Send a live BYOK request proposing a CircuitForge TSX diff. Zero hardcoded fallbacks.
pub fn propose_circuit_diff(
    base_url: &str,
    api_key: &Zeroizing<String>,
    model: Option<&str>,
    current_code: &str,
    user_prompt: &str,
    drc_summary: &str,
    allow_local_ollama: bool,
) -> Result<AiProposal, AiError> {
    let (parsed, _) = resolve_and_pin_endpoint(base_url, allow_local_ollama)
        .map_err(|e| AiError::BlockedUrl(e.0))?;
    let provider = detect_provider(&parsed);

    if api_key.trim().is_empty() && provider != ProviderKind::Ollama {
        return Err(AiError::MissingKey);
    }

    let model_name = model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| provider.default_model())
        .to_string();

    let combined_user = format!(
        "User request:\n{user_prompt}\n\nCurrent DRC summary:\n{drc_summary}\n\nCurrent TSX:\n{current_code}"
    );

    let base = parsed.as_str().trim_end_matches('/');
    let (endpoint, payload) = match provider {
        ProviderKind::Anthropic => (
            format!("{base}/messages"),
            serde_json::json!({
                "model": model_name,
                "max_tokens": 2048,
                "system": system_prompt(),
                "messages": [{ "role": "user", "content": combined_user }]
            }),
        ),
        ProviderKind::Gemini => (
            format!("{base}/models/{model_name}:generateContent"),
            serde_json::json!({
                "systemInstruction": { "parts": [{ "text": system_prompt() }] },
                "contents": [{ "role": "user", "parts": [{ "text": combined_user }] }],
                "generationConfig": { "temperature": 0.1 }
            }),
        ),
        ProviderKind::OpenRouter | ProviderKind::OpenAi | ProviderKind::Ollama => (
            format!("{base}/chat/completions"),
            serde_json::json!({
                "model": model_name,
                "temperature": 0.1,
                "messages": [
                    { "role": "system", "content": system_prompt() },
                    { "role": "user", "content": combined_user }
                ]
            }),
        ),
    };

    let owned_headers = auth_headers(provider, api_key.as_str());
    let header_refs: Vec<(&str, &str)> = owned_headers
        .iter()
        .map(|(k, v)| (*k, v.as_str()))
        .collect();
    let payload_str =
        serde_json::to_string(&payload).map_err(|e| AiError::InvalidResponse(e.to_string()))?;

    let (status, body) = send_pinned_request(
        "POST",
        &endpoint,
        &header_refs,
        Some(&payload_str),
        api_key.as_str(),
        allow_local_ollama,
    )?;

    if !(200..300).contains(&status) {
        return Err(AiError::HttpStatus {
            status,
            message: redact_secret(&body, api_key.as_str()),
        });
    }

    let val: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| AiError::InvalidResponse(format!("Non-JSON response from provider: {e}")))?;

    let text = match provider {
        ProviderKind::Anthropic => val
            .pointer("/content/0/text")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AiError::InvalidResponse("Missing /content/0/text".to_string()))?,
        ProviderKind::Gemini => val
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AiError::InvalidResponse("Missing Gemini candidate text".to_string()))?,
        ProviderKind::OpenRouter | ProviderKind::OpenAi | ProviderKind::Ollama => val
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                AiError::InvalidResponse("Missing /choices/0/message/content".to_string())
            })?,
    };

    extract_proposal_from_text(text, provider, model_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_mock_server(response: String) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n > 0 {
                    stream.write_all(response.as_bytes()).unwrap();
                }
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), handle)
    }

    #[test]
    fn verifies_local_ollama_against_real_http_endpoint() {
        let body = "{\"models\":[]}";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let (base, h) = spawn_mock_server(resp);
        let key = Zeroizing::new(String::new());
        let p = verify_provider_key(&format!("{base}/v1"), &key, true).expect("local ollama probe");
        assert_eq!(p, ProviderKind::Ollama);
        h.join().unwrap();
    }

    #[test]
    fn reports_401_and_redacts_secret_key() {
        let secret = "sk-secret-CANARY-123456";
        let body = format!("{{\"error\":\"bad key {secret}\"}}");
        let resp = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let (base, h) = spawn_mock_server(resp);
        let key = Zeroizing::new(secret.to_string());
        let err = verify_provider_key(&format!("{base}/v1"), &key, true).unwrap_err();
        let rendered = err.to_string();
        assert!(rendered.contains("401"));
        assert!(!rendered.contains("CANARY"), "raw key leaked: {rendered}");
        assert!(rendered.contains("[REDACTED]"));
        h.join().unwrap();
    }

    #[test]
    fn blocks_redirect_to_metadata_ip() {
        let resp = "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
        let (base, h) = spawn_mock_server(resp);
        let key = Zeroizing::new(String::new());
        let err = verify_provider_key(&format!("{base}/v1"), &key, true).unwrap_err();
        assert!(matches!(err, AiError::BlockedUrl(_)), "got {err:?}");
        h.join().unwrap();
    }

    #[test]
    fn parses_real_chat_completion_json_proposal() {
        let inner = serde_json::json!({
            "summary": "Add 10k pull-up R2",
            "code": "<Board size={[72, 48]} layers={2}><Resistor id=\"R2\" value=\"10k\" lcsc=\"C17414\" package=\"0805\" x={20} y={20} /></Board>"
        })
        .to_string();
        let body = serde_json::json!({
            "choices": [{ "message": { "content": inner } }]
        })
        .to_string();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let (base, h) = spawn_mock_server(resp);
        let key = Zeroizing::new(String::new());
        let prop = propose_circuit_diff(
            &format!("{base}/v1"),
            &key,
            Some("test-model"),
            "<Board size={[72, 48]} layers={2}></Board>",
            "Add R2",
            "0 errors",
            true,
        )
        .expect("proposal should parse");
        assert_eq!(prop.summary, "Add 10k pull-up R2");
        assert!(prop.proposed_code.contains("R2"));
        h.join().unwrap();
    }

    #[test]
    fn cloud_endpoint_without_key_errors_instead_of_faking_diff() {
        let key = Zeroizing::new("   ".to_string());
        let err = propose_circuit_diff(
            "https://openrouter.ai/api/v1",
            &key,
            None,
            "<Board size={[40, 30]} layers={2}></Board>",
            "Add LED",
            "0 errors",
            false,
        )
        .unwrap_err();
        assert_eq!(err, AiError::MissingKey);
    }
}
