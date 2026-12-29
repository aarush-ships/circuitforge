//! Security guards: SSRF-safe BYOK baseURL validator, DNS pinning & redirect
//! revalidation, canonical path traversal confinement, keyring host allowlist,
//! constant-time comparison, and pure-Rust SHA-256 key fingerprinting.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};
use url::{Host, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityError(pub String);

impl std::fmt::Display for SecurityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for SecurityError {}

/// Strict allowlist of cloud BYOK hostnames allowed to store credentials in the OS keyring.
const KEYRING_HOST_ALLOWLIST: &[&str] = &[
    "openrouter.ai",
    "api.openai.com",
    "api.anthropic.com",
    "generativelanguage.googleapis.com",
];

/// Returns true for non-global / internal / metadata / reserved IP addresses.
/// Loopback (`127.0.0.0/8`, `::1`, or `::ffff:127.x.x.x` only if unmapped explicitly
/// before calling) is permitted strictly when `allow_loopback` is true.
pub fn is_blocked_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4, allow_loopback),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(mapped, allow_loopback);
            }
            // Deprecated IPv4-compatible IPv6 (::a.b.c.d), excluding :: and ::1.
            let segs = v6.segments();
            if segs[..6] == [0, 0, 0, 0, 0, 0]
                && v6 != Ipv6Addr::UNSPECIFIED
                && v6 != Ipv6Addr::LOCALHOST
            {
                let compat = Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                return is_blocked_ipv4(compat, allow_loopback);
            }
            if v6.is_loopback() {
                return !allow_loopback;
            }
            // :: (unspecified), fc00::/7 (ULA incl. fd00:ec2::254), fe80::/10 (link-local), ff00::/8 (multicast)
            v6.is_unspecified()
                || v6.is_multicast()
                || (segs[0] & 0xfe00) == 0xfc00
                || (segs[0] & 0xffc0) == 0xfe80
        }
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr, allow_loopback: bool) -> bool {
    let o = v4.octets();
    // 127.0.0.0/8 loopback
    if o[0] == 127 {
        return !allow_loopback;
    }
    // 0.0.0.0/8 (this-network / unspecified)
    if o[0] == 0 {
        return true;
    }
    // 10.0.0.0/8 RFC1918
    if o[0] == 10 {
        return true;
    }
    // 172.16.0.0/12 RFC1918
    if o[0] == 172 && (16..=31).contains(&o[1]) {
        return true;
    }
    // 192.168.0.0/16 RFC1918
    if o[0] == 192 && o[1] == 168 {
        return true;
    }
    // 169.254.0.0/16 link-local & cloud metadata
    if o[0] == 169 && o[1] == 254 {
        return true;
    }
    // 100.64.0.0/10 CGNAT / shared address space (also covers 100.100.100.200)
    if o[0] == 100 && (64..=127).contains(&o[1]) {
        return true;
    }
    // Multicast (224.0.0.0/4), reserved (240.0.0.0/4), broadcast
    o[0] >= 224 || v4.is_broadcast()
}

/// Extract the raw authority host string before `url::Url` normalizes decimal/octal/hex/short IPv4.
fn extract_raw_host(trimmed: &str) -> Result<&str, SecurityError> {
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .ok_or_else(|| SecurityError("Missing URL scheme separator `://`".to_string()))?;
    let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
    if authority.is_empty() || authority.contains('@') {
        return Err(SecurityError(
            "Malformed host or embedded credentials in URL".to_string(),
        ));
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let end = after_open
            .find(']')
            .ok_or_else(|| SecurityError("Unclosed IPv6 bracket in URL host".to_string()))?;
        return Ok(&authority[..=end + 1]);
    }
    Ok(authority.split(':').next().unwrap_or(authority))
}

/// Reject decimal (`2130706433`), hex (`0x7f000001`), octal (`0177.0.0.1`), and short (`127.1`) IPv4.
fn is_non_canonical_ipv4_literal(raw_host: &str) -> bool {
    if raw_host.starts_with('[') {
        return false;
    }
    let stripped = raw_host.trim_end_matches('.');
    if stripped.is_empty() {
        return false;
    }
    let labels: Vec<&str> = stripped.split('.').collect();
    if labels.iter().all(|l| {
        !l.is_empty()
            && (l.chars().all(|c| c.is_ascii_digit())
                || ((l.starts_with("0x") || l.starts_with("0X"))
                    && l.len() > 2
                    && l[2..].chars().all(|c| c.is_ascii_hexdigit())))
    }) {
        // Must have exactly 4 labels, no hex prefix, and no leading-zero multi-digit octal labels.
        if labels.len() != 4 {
            return true;
        }
        for l in &labels {
            if l.starts_with("0x") || l.starts_with("0X") {
                return true;
            }
            if l.len() > 1 && l.starts_with('0') {
                return true;
            }
        }
        // Reject canonical IPv4 written with trailing dot (e.g., `127.0.0.1.`).
        if raw_host.ends_with('.') {
            return true;
        }
    }
    false
}

fn is_loopback_domain(norm_host: &str) -> bool {
    norm_host == "localhost" || norm_host.ends_with(".localhost")
}

fn is_blocked_metadata_domain(norm_host: &str) -> bool {
    norm_host == "metadata.google.internal"
        || norm_host == "metadata.goog"
        || norm_host == "instance-data"
        || norm_host.ends_with(".internal")
}

/// Validate a user-supplied BYOK LLM endpoint URL against SSRF, scheme downgrade,
/// alternate IPv4 encodings, IPv6-mapped IPv4, query/fragment/backslash tricks,
/// and private/metadata address ranges.
pub fn validate_byok_base_url(
    raw_url: &str,
    allow_local_ollama: bool,
) -> Result<String, SecurityError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(SecurityError(
            "Base URL must be between 1 and 256 characters".to_string(),
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(SecurityError(
            "Base URL contains forbidden control, whitespace, backslash, query, or fragment characters"
                .to_string(),
        ));
    }

    let raw_host = extract_raw_host(trimmed)?;
    if is_non_canonical_ipv4_literal(raw_host) {
        return Err(SecurityError(
            "Non-canonical IPv4 host literal is forbidden".to_string(),
        ));
    }

    let parsed =
        Url::parse(trimmed).map_err(|e| SecurityError(format!("Invalid URL syntax: {e}")))?;

    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return Err(SecurityError(
            "Only https:// endpoints (or explicit local Ollama http://localhost) are allowed"
                .to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityError(
            "Embedded credentials in BYOK URL are forbidden".to_string(),
        ));
    }
    if parsed.port() == Some(0) {
        return Err(SecurityError("Port 0 is forbidden".to_string()));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(SecurityError(
            "Query strings and fragments are forbidden in BYOK base URL".to_string(),
        ));
    }

    // Explicitly check trailing dot on IP literals / loopback.
    let raw_host_lower = raw_host.to_ascii_lowercase();
    let is_loopback_target = match parsed.host() {
        None => return Err(SecurityError("Missing host in BYOK URL".to_string())),
        Some(Host::Ipv4(v4)) => {
            if is_blocked_ip(IpAddr::V4(v4), allow_local_ollama) {
                return Err(SecurityError(
                    "Blocked private, loopback, or metadata IPv4 address".to_string(),
                ));
            }
            v4.is_loopback()
        }
        Some(Host::Ipv6(v6)) => {
            // Never permit IPv4-mapped IPv6 even with allow_local_ollama.
            if v6.to_ipv4_mapped().is_some() {
                return Err(SecurityError(
                    "IPv4-mapped IPv6 literals are forbidden".to_string(),
                ));
            }
            if is_blocked_ip(IpAddr::V6(v6), allow_local_ollama) {
                return Err(SecurityError(
                    "Blocked private, loopback, or metadata IPv6 address".to_string(),
                ));
            }
            v6.is_loopback()
        }
        Some(Host::Domain(domain)) => {
            let norm = domain.to_ascii_lowercase();
            let norm = norm.trim_end_matches('.');
            if norm.is_empty() {
                return Err(SecurityError("Empty normalized host".to_string()));
            }
            if is_blocked_metadata_domain(norm) {
                return Err(SecurityError(
                    "Blocked metadata or internal domain".to_string(),
                ));
            }
            // Reject trailing-dot localhost tricks explicitly (e.g. `localhost.`).
            if raw_host_lower.ends_with('.') && is_loopback_domain(norm) {
                return Err(SecurityError(
                    "Trailing-dot loopback hostname is forbidden".to_string(),
                ));
            }
            // Reject raw numeric strings parsed as domain.
            if let Ok(ip) = norm.parse::<IpAddr>() {
                if is_blocked_ip(ip, allow_local_ollama) {
                    return Err(SecurityError(
                        "Blocked IP address in domain slot".to_string(),
                    ));
                }
                ip.is_loopback()
            } else {
                is_loopback_domain(norm)
            }
        }
    };

    if scheme == "http" && !(allow_local_ollama && is_loopback_target) {
        return Err(SecurityError(
            "Plaintext http:// is blocked except for opt-in local Ollama loopback".to_string(),
        ));
    }
    if scheme == "https" && is_loopback_target && !allow_local_ollama {
        return Err(SecurityError(
            "Loopback host requires explicit local-Ollama opt-in".to_string(),
        ));
    }

    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

/// Validate a BYOK endpoint URL, resolve DNS, ensure ALL resolved IPs pass SSRF checks,
/// and return the validated `Url` plus the pinned `SocketAddr` to connect to directly.
pub fn resolve_and_pin_endpoint(
    raw_url: &str,
    allow_local_ollama: bool,
) -> Result<(Url, SocketAddr), SecurityError> {
    let normalized = validate_byok_base_url(raw_url, allow_local_ollama)?;
    let parsed = Url::parse(&normalized)
        .map_err(|e| SecurityError(format!("Invalid normalized URL: {e}")))?;
    let host_str = parsed
        .host_str()
        .ok_or_else(|| SecurityError("Missing host".to_string()))?
        .trim_end_matches('.');
    let port = parsed
        .port_or_known_default()
        .filter(|p| *p != 0)
        .ok_or_else(|| SecurityError("Missing or invalid port".to_string()))?;

    let is_loopback_host = match parsed.host() {
        Some(Host::Ipv4(v4)) => v4.is_loopback(),
        Some(Host::Ipv6(v6)) => v6.is_loopback() && v6.to_ipv4_mapped().is_none(),
        Some(Host::Domain(d)) => is_loopback_domain(d.to_ascii_lowercase().trim_end_matches('.')),
        None => false,
    };
    let permit_loopback = allow_local_ollama && is_loopback_host;

    let clean_host = host_str.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = (clean_host, port)
        .to_socket_addrs()
        .map_err(|e| SecurityError(format!("DNS resolution failed for {clean_host}: {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(SecurityError(format!(
            "DNS resolution returned no addresses for {clean_host}"
        )));
    }
    for addr in &addrs {
        if is_blocked_ip(addr.ip(), permit_loopback) {
            return Err(SecurityError(format!(
                "Resolved IP {} is blocked by SSRF policy",
                addr.ip()
            )));
        }
    }
    Ok((parsed, addrs[0]))
}

/// Revalidate an HTTP redirect target against SSRF policy and forbid HTTPS -> HTTP downgrade.
pub fn validate_redirect_target(
    current: &Url,
    location: &str,
    allow_local_ollama: bool,
) -> Result<(Url, SocketAddr), SecurityError> {
    let joined = current
        .join(location.trim())
        .map_err(|e| SecurityError(format!("Invalid redirect Location URL: {e}")))?;
    if current.scheme() == "https" && joined.scheme() != "https" {
        return Err(SecurityError(
            "Redirect scheme downgrade from https:// is forbidden".to_string(),
        ));
    }
    // Strip query/fragment validation rule only if base URL validation passes; redirects
    // must still pass full host/IP/DNS validation.
    resolve_and_pin_endpoint(joined.as_str(), allow_local_ollama)
}

/// Derive a safe OS keyring account name strictly from a validated allowlisted BYOK host.
pub fn byok_keyring_account(
    base_url: &str,
    allow_local_ollama: bool,
) -> Result<String, SecurityError> {
    let normalized = validate_byok_base_url(base_url, allow_local_ollama)?;
    let parsed = Url::parse(&normalized).map_err(|e| SecurityError(format!("Invalid URL: {e}")))?;
    match parsed.host() {
        Some(Host::Domain(d)) => {
            let host = d.to_ascii_lowercase();
            let host = host.trim_end_matches('.');
            if KEYRING_HOST_ALLOWLIST.contains(&host) {
                return Ok(format!("byok.{host}"));
            }
            if allow_local_ollama && is_loopback_domain(host) {
                return Ok("byok.local-ollama".to_string());
            }
            Err(SecurityError(
                "Host is not in the BYOK keyring allowlist".to_string(),
            ))
        }
        Some(Host::Ipv4(v4)) if allow_local_ollama && v4.is_loopback() => {
            Ok("byok.local-ollama".to_string())
        }
        Some(Host::Ipv6(v6))
            if allow_local_ollama && v6.is_loopback() && v6.to_ipv4_mapped().is_none() =>
        {
            Ok("byok.local-ollama".to_string())
        }
        _ => Err(SecurityError(
            "Host is not in the BYOK keyring allowlist".to_string(),
        )),
    }
}

fn is_windows_reserved_name(segment: &str) -> bool {
    let trimmed = segment.trim_end_matches([' ', '.']);
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Strictly confine a relative project path inside canonicalized `root`.
/// Blocks `..`, absolute paths, `\`, null bytes, control chars, reserved Windows device names,
/// and symlink escapes outside `root`.
pub fn sanitize_project_path(root: &Path, rel: &str) -> Result<PathBuf, SecurityError> {
    if rel.is_empty()
        || rel.contains('\0')
        || rel.contains('\\')
        || rel.chars().any(|c| c.is_control())
    {
        return Err(SecurityError(
            "Empty, backslash, control, or null-containing path".to_string(),
        ));
    }
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return Err(SecurityError("Absolute paths are forbidden".to_string()));
    }
    let mut clean = PathBuf::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(part) => {
                let s = part
                    .to_str()
                    .ok_or_else(|| SecurityError("Non-UTF-8 path segment".to_string()))?;
                if is_windows_reserved_name(s) {
                    return Err(SecurityError(format!(
                        "Reserved Windows device name `{s}` is forbidden"
                    )));
                }
                clean.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(SecurityError(
                    "Path traversal outside project root is forbidden".to_string(),
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(SecurityError("Resolved path is empty".to_string()));
    }

    let canon_root = root
        .canonicalize()
        .map_err(|e| SecurityError(format!("Project root cannot be canonicalized: {e}")))?;
    let joined = canon_root.join(&clean);

    // If target already exists (including symlinks), canonicalize the full path.
    if joined.symlink_metadata().is_ok() {
        let canon_target = joined
            .canonicalize()
            .map_err(|e| SecurityError(format!("Target path cannot be canonicalized: {e}")))?;
        if !canon_target.starts_with(&canon_root) {
            return Err(SecurityError(
                "Resolved symlink escapes project root".to_string(),
            ));
        }
        return Ok(canon_target);
    }

    // Otherwise verify the deepest existing ancestor stays inside `canon_root`.
    let mut ancestor = joined.as_path();
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    while ancestor.symlink_metadata().is_err() {
        let name = ancestor
            .file_name()
            .ok_or_else(|| SecurityError("Path has no valid ancestor".to_string()))?;
        tail.push(name);
        ancestor = ancestor
            .parent()
            .ok_or_else(|| SecurityError("Path escaped root while resolving".to_string()))?;
    }
    let mut canon_out = ancestor
        .canonicalize()
        .map_err(|e| SecurityError(format!("Ancestor cannot be canonicalized: {e}")))?;
    if !canon_out.starts_with(&canon_root) {
        return Err(SecurityError(
            "Parent directory symlink escapes project root".to_string(),
        ));
    }
    for name in tail.into_iter().rev() {
        canon_out.push(name);
    }
    if !canon_out.starts_with(&canon_root) {
        return Err(SecurityError(
            "Resolved path escapes project root".to_string(),
        ));
    }
    Ok(canon_out)
}

/// Constant-time byte slice equality (no early exit on mismatching byte content).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let av = if i < a.len() { a[i] } else { 0 };
        let bv = if i < b.len() { b[i] } else { 0 };
        diff |= av ^ bv;
    }
    diff == 0
}

/// Minimal pure-Rust SHA-256 (FIPS 180-4) so API keys are fingerprinted with zero extra crypto deps.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Returns a safe, non-reversible truncated SHA-256 fingerprint for logging/UI display.
pub fn fingerprint_key(raw_key: &str) -> String {
    let digest = sha256_bytes(raw_key.as_bytes());
    let mut hex = String::with_capacity(19);
    hex.push_str("sha256:");
    for b in &digest[..6] {
        hex.push_str(&format!("{:02x}", b));
    }
    hex
}
