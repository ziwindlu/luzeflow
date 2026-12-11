use std::net::Ipv4Addr;

use luzeflow_tailscale::TailscaleStatus;

#[tauri::command]
pub(crate) async fn tailscale_status() -> TailscaleStatus {
    luzeflow_tailscale::status().await
}

#[tauri::command]
pub(crate) async fn tailscale_set_exit(ip: Option<String>) -> Result<TailscaleStatus, String> {
    luzeflow_tailscale::set_exit(ip).await
}

pub(crate) async fn gateway_ip() -> Result<Ipv4Addr, &'static str> {
    luzeflow_tailscale::gateway_exit()
        .await
        .map(|(local, _)| local)
}
