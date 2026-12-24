use cf_core::{drc, export, ir, security};
use tauri_plugin_keyring_store::KeyringExt;

#[tauri::command]
fn compile_circuit(code: String) -> Result<String, String> {
    let doc = ir::parse_circuit_tsx(&code).map_err(|e| e.to_string())?;
    let report = drc::run_drc(&doc);
    Ok(format!(
        "{{\"ok\":true,\"name\":\"{}\",\"errors\":{},\"warnings\":{},\"parts\":{}}}",
        doc.name,
        report.errors,
        report.warnings,
        doc.components.len()
    ))
}

#[tauri::command]
fn save_byok_key(
    app: tauri::AppHandle,
    provider: String,
    base_url: String,
    api_key: String,
    allow_local_ollama: bool,
) -> Result<String, String> {
    security::validate_byok_base_url(&base_url, allow_local_ollama)
        .map_err(|e| e.to_string())?;
    let fp = security::fingerprint_key(&api_key);
    app.keyring()
        .store
        .set_password(&format!("byok.{}", provider), &api_key)
        .map_err(|e| e.to_string())?;
    Ok(fp)
}

#[tauri::command]
fn export_jlc(code: String) -> Result<String, String> {
    let doc = ir::parse_circuit_tsx(&code).map_err(|e| e.to_string())?;
    let bundle = export::generate_jlc_export(&doc);
    Ok(bundle.bom_csv)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_keyring_store::init())
        .invoke_handler(tauri::generate_handler![
            compile_circuit,
            save_byok_key,
            export_jlc
        ])
        .run(tauri::generate_context!())
        .expect("error while running CircuitForge");
}
