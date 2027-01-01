#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use auriga_desktop::desktop_shell_identity;

#[tauri::command]
fn read_device(key: String) -> Result<Option<String>, String> {
    auriga_platform::secrets::read(&key)
}

#[tauri::command]
fn write_device(key: String, value: Option<String>) -> Result<(), String> {
    auriga_platform::secrets::write(&key, value.as_deref())
}

fn main() {
    if std::env::args().skip(1).any(|arg| arg == "--version") {
        println!("{}", desktop_shell_identity());
        return;
    }
    tauri::Builder::default()
        .setup(|app| {
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .title("Auriga")
                .inner_size(1240.0, 850.0)
                .min_inner_size(640.0, 480.0)
                .on_navigation(|url| {
                    url.origin().ascii_serialization() == "http://tauri.localhost"
                        && matches!(url.path(), "/" | "/index.html")
                })
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![read_device, write_device])
        .run(tauri::generate_context!())
        .expect("无法启动 Auriga 桌面工作台");
}
