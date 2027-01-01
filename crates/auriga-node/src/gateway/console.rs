use super::access::{Node, Result};
use qrcode::{QrCode, render::unicode};
use std::{
    io::{self, BufRead},
    thread,
};
use tokio::sync::mpsc;

async fn pair(node: &Node) -> Result<()> {
    let code = node.run(|a| a.new_pairing()).await?;
    let link = format!("{}/#pair={code}", node.origins.public);
    let qr = QrCode::new(&link).map_err(anyhow::Error::from)?;
    println!("PAIR {link}");
    eprintln!(
        "{}\n配对链接 3 分钟内有效，仅可使用一次。请勿分享终端输出。",
        qr.render::<unicode::Dense1x2>()
            .dark_color(unicode::Dense1x2::Light)
            .light_color(unicode::Dense1x2::Dark)
            .build()
    );
    Ok(())
}

async fn command(node: &Node, line: &str) -> Result<()> {
    match line.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["pair"] => pair(node).await?,
        ["devices"] => {
            let devices = node.run(|a| Ok(a.db.devices()?)).await?;
            println!("已登记 {} 台设备", devices.len());
            for device in devices {
                let status = if device.revoked {
                    "已吊销"
                } else {
                    "已配对"
                };
                println!("{}  {}  {:?}", device.device_id, status, device.device_name);
            }
        }
        ["revoke", id] => {
            let id = id.to_string();
            if node.run(move |a| a.revoke(id)).await? {
                println!("已吊销设备");
            } else {
                eprintln!("设备不存在或已经吊销");
            }
        }
        _ => eprintln!("可用命令：pair、devices、revoke <设备 ID>"),
    }
    Ok(())
}

pub(super) async fn start(node: Node) -> anyhow::Result<()> {
    pair(&node)
        .await
        .map_err(|_| anyhow::anyhow!("生成配对码失败"))?;
    eprintln!("输入 pair 生成新配对码，devices 查看设备，revoke <设备 ID> 吊销。按 Ctrl+C 停止。");
    let (sender, mut receiver) = mpsc::channel::<String>(8);
    thread::spawn(move || {
        for line in io::stdin()
            .lock()
            .lines()
            .map_while(std::result::Result::ok)
        {
            if sender.blocking_send(line).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Some(line) = receiver.recv().await {
            if command(&node, &line).await.is_err() {
                eprintln!("设备管理操作失败");
            }
        }
    });
    Ok(())
}
