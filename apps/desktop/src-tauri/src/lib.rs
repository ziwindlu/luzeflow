mod bridge;
mod tailscale;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            app.manage(bridge::Bridge::new(directory)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::workbench,
            bridge::gateway,
            tailscale::tailscale_status,
            tailscale::tailscale_set_exit,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Luzeflow");
}
