//! Tauri shell for CircuitForge (Windows, macOS, Android).
//!
//! Every command returns the same JSON body `cf-server` sends for the matching
//! `/api/...` route, so `packages/ui/app.js` works unchanged in both modes.
//! OS keyring access stays strictly inside audited Rust commands; the WebView
//! has zero direct keyring permissions.

use cf_core::security;
use tauri_plugin_keyring_store::KeyringExt;
use zeroize::Zeroizing;

fn derive_account(base_url: &str, allow_local_ollama: bool) -> Result<String, String> {
    security::byok_keyring_account(base_url, allow_local_ollama)
        .map_err(|_| "{\"ok\":false,\"error\":\"DISALLOWED_BYOK_HOST\"}".to_string())
}

#[tauri::command]
fn compile_circuit(code: String) -> String {
    cf_api::compile(&code).body
}

#[tauri::command]
fn export_jlc(code: String) -> String {
    cf_api::export_jlc(&code).body
}

#[tauri::command]
fn export_jlc_zip(code: String) -> String {
    match cf_api::export_jlc_zip(&code) {
        Ok((bytes, filename)) => {
            const TBL: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut b64 = String::with_capacity(bytes.len().div_ceil(3) * 4);
            for chunk in bytes.chunks(3) {
                let b0 = chunk[0] as u32;
                let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
                let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
                let n = (b0 << 16) | (b1 << 8) | b2;
                b64.push(TBL[((n >> 18) & 63) as usize] as char);
                b64.push(TBL[((n >> 12) & 63) as usize] as char);
                b64.push(if chunk.len() > 1 {
                    TBL[((n >> 6) & 63) as usize] as char
                } else {
                    '='
                });
                b64.push(if chunk.len() > 2 {
                    TBL[(n & 63) as usize] as char
                } else {
                    '='
                });
            }
            format!(
                "{{\"ok\":true,\"filename\":\"{}\",\"zipBase64\":\"{}\"}}",
                cf_api::json_escape(&filename),
                b64
            )
        }
        Err(resp) => resp.body,
    }
}

#[tauri::command]
fn export_step(code: String) -> String {
    match cf_api::export_step(&code) {
        Ok((step, filename)) => format!(
            "{{\"ok\":true,\"filename\":\"{}\",\"step\":\"{}\"}}",
            cf_api::json_escape(&filename),
            cf_api::json_escape(&step)
        ),
        Err(resp) => resp.body,
    }
}

#[tauri::command]
fn search_parts(query: String, basic_only: bool) -> String {
    cf_api::parts(&query, basic_only).body
}

#[tauri::command]
fn save_byok_key(
    app: tauri::AppHandle,
    base_url: String,
    api_key: String,
    allow_local_ollama: bool,
) -> String {
    let key = Zeroizing::new(api_key);
    let account = match derive_account(&base_url, allow_local_ollama) {
        Ok(a) => a,
        Err(err_json) => return err_json,
    };
    let fingerprint = match cf_api::validate_key(&base_url, key.as_str(), allow_local_ollama) {
        Ok(fp) => fp,
        Err(resp) => return resp.body,
    };
    if !key.trim().is_empty() {
        if let Err(err) = cf_ai::verify_provider_key(&base_url, &key, allow_local_ollama) {
            return format!(
                "{{\"ok\":false,\"error\":\"PROVIDER_VERIFY_FAILED\",\"detail\":\"{}\"}}",
                cf_api::json_escape(&err.to_string())
            );
        }
        if app
            .keyring()
            .store
            .set_password(&account, key.as_str())
            .is_err()
        {
            return "{\"ok\":false,\"error\":\"KEYRING_WRITE_FAILED\"}".to_string();
        }
    } else if let Err(err) = cf_ai::verify_provider_key(&base_url, &key, allow_local_ollama) {
        return format!(
            "{{\"ok\":false,\"error\":\"PROVIDER_VERIFY_FAILED\",\"detail\":\"{}\"}}",
            cf_api::json_escape(&err.to_string())
        );
    }
    cf_api::key_ok_json(&fingerprint)
}

#[tauri::command]
fn delete_byok_key(app: tauri::AppHandle, base_url: String, allow_local_ollama: bool) -> String {
    let account = match derive_account(&base_url, allow_local_ollama) {
        Ok(a) => a,
        Err(err_json) => return err_json,
    };
    if app.keyring().store.delete(&account).is_err() {
        return "{\"ok\":false,\"error\":\"KEYRING_DELETE_FAILED\"}".to_string();
    }
    "{\"ok\":true}".to_string()
}

#[tauri::command]
fn ai_propose_diff(
    app: tauri::AppHandle,
    base_url: String,
    model: Option<String>,
    code: String,
    prompt: String,
    drc_summary: String,
    allow_local_ollama: bool,
) -> String {
    let account = match derive_account(&base_url, allow_local_ollama) {
        Ok(a) => a,
        Err(err_json) => return err_json,
    };
    let key = match app.keyring().store.get_password(&account) {
        Ok(Some(secret)) => Zeroizing::new(secret),
        Ok(None) if allow_local_ollama => Zeroizing::new(String::new()),
        Ok(None) => return "{\"ok\":false,\"error\":\"BYOK_KEY_NOT_FOUND\"}".to_string(),
        Err(_) => return "{\"ok\":false,\"error\":\"KEYRING_READ_FAILED\"}".to_string(),
    };
    match cf_ai::propose_circuit_diff(
        &base_url,
        &key,
        model.as_deref(),
        &code,
        &prompt,
        &drc_summary,
        allow_local_ollama,
    ) {
        Ok(prop) => format!(
            "{{\"ok\":true,\"provider\":\"{}\",\"model\":\"{}\",\"summary\":\"{}\",\"code\":\"{}\"}}",
            cf_api::json_escape(&prop.provider),
            cf_api::json_escape(&prop.model),
            cf_api::json_escape(&prop.summary),
            cf_api::json_escape(&prop.proposed_code),
        ),
        Err(err) => format!(
            "{{\"ok\":false,\"error\":\"AI_REQUEST_FAILED\",\"detail\":\"{}\"}}",
            cf_api::json_escape(&err.to_string())
        ),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_keyring_store::init())
        .invoke_handler(tauri::generate_handler![
            compile_circuit,
            export_jlc,
            export_jlc_zip,
            export_step,
            search_parts,
            save_byok_key,
            delete_byok_key,
            ai_propose_diff
        ])
        .run(tauri::generate_context!())
        .expect("error while running CircuitForge");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_account_rejects_unlisted_host_and_allows_verified_providers() {
        assert_eq!(
            derive_account("https://openrouter.ai/api/v1", false).unwrap(),
            "byok.openrouter.ai"
        );
        assert_eq!(
            derive_account("http://127.0.0.1:11434/v1", true).unwrap(),
            "byok.local-ollama"
        );
        let err = derive_account("https://evil.example/v1", false).unwrap_err();
        assert!(err.contains("DISALLOWED_BYOK_HOST"));
    }
}
