//! Security guards: SSRF-safe BYOK baseURL validator, path traversal confinement,
//! and pure-Rust SHA-256 key fingerprinting (zero raw key logging).

use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct SecurityError(pub String);

impl std::fmt::Display for SecurityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for SecurityError {}

/// Validate a user-supplied BYOK LLM endpoint URL against SSRF and scheme downgrade attacks.
pub fn validate_byok_base_url(
    url: &str,
    allow_local_ollama: bool,
) -> Result<String, SecurityError> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(SecurityError(
            "Base URL must be between 1 and 256 characters".to_string(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(SecurityError(
            "Base URL contains illegal control or whitespace characters".to_string(),
        ));
    }

    let lower = trimmed.to_ascii_lowercase();
    let is_https = lower.starts_with("https://");
    let is_http = lower.starts_with("http://");

    if !is_https && !is_http {
        return Err(SecurityError(
            "Only https:// endpoints (or explicit local Ollama http://localhost) are allowed"
                .to_string(),
        ));
    }

    let after_scheme = if is_https { &lower[8..] } else { &lower[7..] };
    let authority = after_scheme.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(SecurityError(
            "Malformed host or embedded credentials in URL".to_string(),
        ));
    }
    let host = authority.split(':').next().unwrap_or("");

    // Block cloud metadata & link-local SSRF targets unconditionally
    if host == "169.254.169.254"
        || host == "100.100.100.200"
        || host == "metadata.google.internal"
        || host.starts_with("169.254.")
        || host == "0.0.0.0"
        || host == "[::]"
    {
        return Err(SecurityError(
            "Blocked SSRF/metadata host in BYOK endpoint".to_string(),
        ));
    }

    let is_loopback = host == "localhost" || host == "127.0.0.1" || host == "[::1]";
    if is_http {
        if !(allow_local_ollama && is_loopback) {
            return Err(SecurityError(
                "Plaintext http:// is blocked except for opt-in local Ollama (localhost/127.0.0.1)"
                    .to_string(),
            ));
        }
    } else if is_loopback && !allow_local_ollama {
        return Err(SecurityError(
            "Loopback host requires explicit local-Ollama opt-in".to_string(),
        ));
    }

    Ok(trimmed.trim_end_matches('/').to_string())
}

/// Strictly confine a relative project path inside `root` (blocks `..`, absolute paths, null bytes).
pub fn sanitize_project_path(root: &Path, rel: &str) -> Result<PathBuf, SecurityError> {
    if rel.is_empty() || rel.contains('\0') {
        return Err(SecurityError("Empty or null-containing path".to_string()));
    }
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return Err(SecurityError("Absolute paths are forbidden".to_string()));
    }
    let mut clean = PathBuf::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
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
    Ok(root.join(clean))
}

/// Minimal pure-Rust SHA-256 (FIPS 180-4) so API keys are fingerprinted with zero dependencies.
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
