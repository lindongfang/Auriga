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
            ]),
        ))?;
    }
    Ok(())
}
