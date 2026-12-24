//! Tauri shell for CircuitForge (Windows, macOS, Android).
//!
//! Every command returns the same JSON body `cf-server` sends for the matching
//! `/api/...` route, so `packages/ui/app.js` works unchanged in both modes.

use tauri_plugin_keyring_store::KeyringExt;

#[tauri::command]
fn compile_circuit(code: String) -> String {
    cf_api::compile(&code).body
}

#[tauri::command]
fn export_jlc(code: String) -> String {
    cf_api::export_jlc(&code).body
}

#[tauri::command]
fn search_parts(query: String, basic_only: bool) -> String {
    cf_api::parts(&query, basic_only).body
}

#[tauri::command]
fn save_byok_key(
    app: tauri::AppHandle,
    provider: String,
    base_url: String,
    api_key: String,
    allow_local_ollama: bool,
) -> String {
    let fingerprint = match cf_api::validate_key(&base_url, &api_key, allow_local_ollama) {
        Ok(fp) => fp,
        Err(resp) => return resp.body,
    };
    if !api_key.trim().is_empty() {
        if let Err(e) = app
            .keyring()
            .store
            .set_password(&format!("byok.{}", provider), &api_key)
        {
            return format!(
                "{{\"ok\":false,\"error\":\"Could not save key to the OS keyring: {}\"}}",
                cf_api::json_escape(&e.to_string())
            );
        }
    }
    cf_api::key_ok_json(&fingerprint)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_keyring_store::init())
        .invoke_handler(tauri::generate_handler![
            compile_circuit,
            export_jlc,
            search_parts,
            save_byok_key
        ])
        .run(tauri::generate_context!())
        .expect("error while running CircuitForge");
}
