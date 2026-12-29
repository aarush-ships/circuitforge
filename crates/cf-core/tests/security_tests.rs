use cf_core::security::{
    byok_keyring_account, constant_time_eq, is_blocked_ip, resolve_and_pin_endpoint,
    sanitize_project_path, validate_byok_base_url, validate_redirect_target,
};
use std::fs;
use std::net::IpAddr;
use std::str::FromStr;

#[test]
fn blocks_ipv6_mapped_v4_private_ranges_and_tricks() {
    let blocked = [
        // IPv6 loopback / unspecified / ULA / link-local
        "https://[::1]/v1",
        "https://[::]/v1",
        "http://[::1]:11434/v1",
        "https://[fc00::1]/v1",
        "https://[fd00:ec2::254]/latest/meta-data",
        "https://[fe80::1]/v1",
        // IPv4-mapped IPv6
        "https://[::ffff:127.0.0.1]/v1",
        "https://[::ffff:169.254.169.254]/latest",
        "https://[::ffff:10.0.0.1]/v1",
        "https://[::ffff:192.168.1.1]/v1",
        "https://[::ffff:172.16.0.1]/v1",
        "https://[::ffff:100.64.0.1]/v1",
        // Private / CGNAT / metadata / 0.0.0.0/8 IPv4
        "https://0.0.0.0/v1",
        "https://0.1.2.3/v1",
        "https://10.0.0.5/v1",
        "https://172.16.0.1/v1",
        "https://172.31.255.254/v1",
        "https://192.168.0.1/v1",
        "https://169.254.169.254/latest",
        "https://100.64.0.1/v1",
        "https://100.100.100.200/latest",
        // Decimal / octal / hex / short IPv4
        "http://2130706433/v1",
        "https://2130706433/v1",
        "https://0x7f000001/v1",
        "https://0177.0.0.1/v1",
        "https://127.1/v1",
        "https://0xa9fea9fe/latest",
        // Query / fragment / backslash / credentials tricks
        "https://openrouter.ai?@169.254.169.254",
        "https://openrouter.ai#@169.254.169.254",
        "https://openrouter.ai\\@169.254.169.254",
        "https://user:pass@openrouter.ai/api/v1",
        // Trailing dot metadata / localhost without opt-in
        "https://metadata.google.internal./computeMetadata/v1",
        "https://localhost./v1",
        "http://127.0.0.1.:11434/v1",
        // Invalid port 0
        "https://openrouter.ai:0/api/v1",
        // Non-http schemes
        "file:///etc/passwd",
        "gopher://127.0.0.1:6379/_INFO",
    ];
    for url in blocked {
        assert!(
            validate_byok_base_url(url, false).is_err(),
            "Expected blocked (allow_local=false): {url}"
        );
    }

    // Even with allow_local_ollama=true, non-loopback private/metadata/alt-IPv4 must stay blocked
    for url in [
        "http://169.254.169.254/latest",
        "http://[::ffff:127.0.0.1]:11434/v1",
        "http://2130706433:11434/v1",
        "http://0x7f000001:11434/v1",
        "http://0177.0.0.1:11434/v1",
        "http://127.1:11434/v1",
        "http://10.0.0.1:11434/v1",
        "http://[::]:11434/v1",
        "http://127.0.0.1:0/v1",
        "http://127.0.0.1/v1?x=1",
    ] {
        assert!(
            validate_byok_base_url(url, true).is_err(),
            "Expected blocked even with allow_local=true: {url}"
        );
    }

    // Valid endpoints
    assert!(validate_byok_base_url("https://openrouter.ai/api/v1", false).is_ok());
    assert!(validate_byok_base_url("https://openrouter.ai./api/v1", false).is_ok());
    assert!(validate_byok_base_url("http://127.0.0.1:11434/v1", true).is_ok());
    assert!(validate_byok_base_url("http://localhost:11434/v1", true).is_ok());
    assert!(validate_byok_base_url("http://[::1]:11434/v1", true).is_ok());
}

#[test]
fn is_blocked_ip_checks_all_ranges_and_mapped_v6() {
    assert!(is_blocked_ip(IpAddr::from_str("127.0.0.1").unwrap(), false));
    assert!(!is_blocked_ip(IpAddr::from_str("127.0.0.1").unwrap(), true));
    assert!(is_blocked_ip(IpAddr::from_str("100.64.0.1").unwrap(), true));
    assert!(is_blocked_ip(
        IpAddr::from_str("::ffff:10.0.0.1").unwrap(),
        true
    ));
    assert!(!is_blocked_ip(IpAddr::from_str("1.1.1.1").unwrap(), false));
    assert!(is_blocked_ip(
        IpAddr::from_str("172.20.1.1").unwrap(),
        false
    ));
    assert!(!is_blocked_ip(
        IpAddr::from_str("172.32.0.1").unwrap(),
        false
    ));
}

#[test]
fn dns_pinning_and_redirect_revalidation() {
    let (u, addr) = resolve_and_pin_endpoint("http://127.0.0.1:11434/v1", true).unwrap();
    assert_eq!(u.scheme(), "http");
    assert_eq!(addr.port(), 11434);
    assert!(addr.ip().is_loopback());

    // Redirect downgrade from https to http must fail
    let cur = url::Url::parse("https://openrouter.ai/api/v1").unwrap();
    assert!(validate_redirect_target(&cur, "http://openrouter.ai/api/v1", false).is_err());
    // Redirect to metadata IP must fail
    assert!(validate_redirect_target(&cur, "https://169.254.169.254/latest", false).is_err());
    // Redirect to loopback without opt-in must fail
    assert!(validate_redirect_target(&cur, "https://127.0.0.1:11434/v1", false).is_err());
}

#[test]
fn sanitize_project_path_canonicalizes_and_blocks_windows_devices_and_symlinks() {
    let base = std::env::temp_dir().join(format!("cf_sec_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("boards")).unwrap();
    let target = base.join("boards/main.tsx");
    fs::write(&target, "<Board />").unwrap();

    assert!(sanitize_project_path(&base, "boards/main.tsx").is_ok());
    assert!(sanitize_project_path(&base, "boards/new_file.tsx").is_ok());
    assert!(sanitize_project_path(&base, "boards\\main.tsx").is_err());
    assert!(sanitize_project_path(&base, "CON").is_err());
    assert!(sanitize_project_path(&base, "boards/nul.tsx").is_err());
    assert!(sanitize_project_path(&base, "COM1.txt").is_err());
    assert!(sanitize_project_path(&base, "lpt9").is_err());
    assert!(sanitize_project_path(&base, "boards/main.tsx\0.jpg").is_err());
    assert!(sanitize_project_path(&base, "../outside.tsx").is_err());

    #[cfg(unix)]
    {
        let escape_link = base.join("boards/escape.tsx");
        std::os::unix::fs::symlink("/etc/passwd", &escape_link).unwrap();
        assert!(sanitize_project_path(&base, "boards/escape.tsx").is_err());
    }

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn byok_keyring_account_enforces_strict_host_allowlist() {
    assert_eq!(
        byok_keyring_account("https://openrouter.ai/api/v1", false).unwrap(),
        "byok.openrouter.ai"
    );
    assert_eq!(
        byok_keyring_account("https://api.openai.com/v1", false).unwrap(),
        "byok.api.openai.com"
    );
    assert_eq!(
        byok_keyring_account("https://api.anthropic.com/v1", false).unwrap(),
        "byok.api.anthropic.com"
    );
    assert_eq!(
        byok_keyring_account("https://generativelanguage.googleapis.com/v1beta", false).unwrap(),
        "byok.generativelanguage.googleapis.com"
    );
    assert_eq!(
        byok_keyring_account("http://127.0.0.1:11434/v1", true).unwrap(),
        "byok.local-ollama"
    );
    assert!(byok_keyring_account("https://evil.example.com/v1", false).is_err());
}

#[test]
fn constant_time_eq_works() {
    assert!(constant_time_eq(b"abcdef", b"abcdef"));
    assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
    assert!(!constant_time_eq(b"abcdef", b"abcde"));
}
