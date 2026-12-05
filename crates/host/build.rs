#[cfg_attr(not(feature = "desktop-shell"), allow(clippy::unnecessary_wraps))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "desktop-shell")]
    {
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "desktop_bootstrap_state",
                "desktop_send_frame",
                "desktop_stage_ephemeral_blob",
                "desktop_query_close_guard",
                "desktop_pick_directory",
                "desktop_confirm_close_window",
                "desktop_reconnect_host",
                "desktop_select_startup_mode",
                "desktop_enable_local_host",
                "desktop_remote_send_frame",
                "desktop_remote_nodes_list",
                "desktop_preview_pairing_code",
                "desktop_submit_pairing",
                "desktop_poll_pairing",
                "desktop_connect_remote_node",
                "desktop_disconnect_remote_node",
                "desktop_remove_remote_node",
                "desktop_probe_remote_connections",
                "desktop_inspect_tls_cert",
            ]),
        ))?;
    }
    Ok(())
}
