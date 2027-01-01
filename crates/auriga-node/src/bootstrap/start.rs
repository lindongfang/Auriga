use crate::{
    gateway::{GatewayConfig, Listener, WebAssetMode},
    kernel::{store::AccessStore, workspace::register_root},
};
use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

#[derive(Parser)]
#[command(
    name = "auriga-node",
    about = "Auriga Windows 节点",
    disable_version_flag = true
)]
pub struct Options {
    /// 显示节点与协议版本
    #[arg(long)]
    pub version: bool,
    /// 检查装配后退出，不创建数据库
    #[arg(long)]
    pub health_check: bool,
    /// 不托管网页
    #[arg(long, conflicts_with = "web_dir")]
    no_web: bool,
    /// 网页构建目录，默认 apps/web/dist
    #[arg(long)]
    web_dir: Option<PathBuf>,
    /// 本机回环、局域网或 VPN 地址，默认 127.0.0.1:8787
    #[arg(long)]
    bind: Option<SocketAddr>,
    /// 客户端访问源，HTTPS 须由本机反代
    #[arg(long)]
    public_url: Option<String>,
    /// 额外允许的前端源，可重复指定
    #[arg(long)]
    allow_origin: Vec<String>,
    /// 节点存储位置，默认 %LOCALAPPDATA%\Auriga
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// 本次授权的完整目录列表，可重复指定，省略时沿用上次授权
    #[arg(long)]
    workspace: Vec<PathBuf>,
    /// 取消全部工作区授权，保留设备配对与目录内容
    #[arg(long, conflicts_with = "workspace")]
    clear_workspaces: bool,
}

impl Options {
    pub fn gateway(&self) -> GatewayConfig {
        let mut config = GatewayConfig::for_mode(if self.no_web {
            WebAssetMode::Headless
        } else {
            WebAssetMode::EmbeddedOrDir
        });
        if let Some(bind) = self.bind {
            config.bind_addr = bind.to_string();
        }
        config
    }

    pub async fn start(self) -> Result<()> {
        let config = self.gateway();
        let addr: SocketAddr = config.bind_addr.parse()?;
        ensure!(private_address(addr.ip()), "请指定回环、局域网或 VPN 地址");
        let web_dir = (config.web_mode == WebAssetMode::EmbeddedOrDir)
            .then(|| self.web_dir.unwrap_or_else(|| "apps/web/dist".into()));
        let data = self
            .data_dir
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Auriga"))
            })
            .context("请通过 --data-dir 指定节点数据目录")?;
        let roots = self
            .workspace
            .iter()
            .map(|path| {
                register_root(path).with_context(|| format!("工作区不可用：{}", path.display()))
            })
            .collect::<Result<Vec<_>>>()?;
        let listener = Listener::bind(
            addr,
            self.public_url.as_deref(),
            &self.allow_origin,
            web_dir,
        )
        .await?;
        let replace = self.clear_workspaces || !roots.is_empty();
        let store = AccessStore::open(&data, replace.then_some(&roots))?;
        listener.serve(store).await
    }
}

fn private_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || matches!(ip.octets(), [100, 64..=127, _, _])
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    }
}
