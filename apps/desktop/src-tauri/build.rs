#![forbid(unsafe_code)]

use std::{fs, io::Write, path::Path, process::Command};

fn main() -> std::io::Result<()> {
    if !Path::new("../dist/index.html").is_file() {
        let status = Command::new("node")
            .current_dir("../../..")
            .args([
                "--input-type=module",
                "-e",
                "import { buildFrontends } from './scripts/build.mjs'; await buildFrontends();",
            ])
            .status()?;
        assert!(status.success(), "无法构建桌面资源。请先运行 npm ci");
    }
    println!("cargo:rerun-if-changed=../dist");
    tauri_build::build();
    for file in fs::read_dir("gen/schemas")? {
        let path = file?.path();
        if path.extension().is_some_and(|ext| ext == "json") && !fs::read(&path)?.ends_with(b"\n") {
            fs::OpenOptions::new()
                .append(true)
                .open(path)?
                .write_all(b"\n")?;
        }
    }
    Ok(())
}
