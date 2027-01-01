use super::{access::Node, console, direct, http_api, origin::Origins, socket};
use crate::kernel::store::AccessStore;
use anyhow::{Context, Result};
use axum::{
    Router,
    extract::{ConnectInfo, DefaultBodyLimit, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::{net::SocketAddr, path::PathBuf};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;

async fn guard(
    State(node): State<Node>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if !node.origins.accepts(request.headers(), peer) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(module) = request.uri().path().strip_prefix("/client/")
        && !module.strip_suffix(".js").is_some_and(|path| {
            path.split('/').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        })
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY, node.origins.csp.clone());
    response
}

fn router(node: Node, web_dir: Option<PathBuf>) -> Router {
    let mut router = Router::new()
        .merge(direct::routes())
        .route("/api/v1/node", get(http_api::identity))
        .route("/api/v1/auth/pair", post(http_api::pair))
        .route("/api/v1/auth/refresh", post(http_api::refresh))
        .route("/api/v1/auth/ws-ticket", post(http_api::ticket))
        .route("/api/v1/events/ws", get(socket::upgrade))
        .route("/api/v1/snapshot", get(http_api::snapshot))
        .route("/api/v1/workspaces", get(http_api::workspaces))
        .route("/api/v1/workspaces/{id}", get(http_api::workspace));
    if let Some(dir) = web_dir {
        let files = ServeDir::new(dir);
        for path in [
            "/",
            "/index.html",
            "/pairing.css",
            "/pairing.js",
            "/auriga.svg",
            "/sky.svg",
            "/manifest.webmanifest",
            "/sw.js",
        ] {
            router = router.route_service(path, files.clone());
        }
        router = router.route_service("/client/{*module}", files);
    }
    router
        .layer(DefaultBodyLimit::max(4096))
        .layer(node.origins.cors())
        .layer(middleware::from_fn_with_state(node.clone(), guard))
        .with_state(node)
}

pub struct Listener {
    tcp: TcpListener,
    origins: Origins,
    web_dir: Option<PathBuf>,
}

impl Listener {
    pub async fn bind(
        addr: SocketAddr,
        public_url: Option<&str>,
        extra: &[String],
        web_dir: Option<PathBuf>,
    ) -> Result<Self> {
        if let Some(dir) = &web_dir {
            for asset in ["index.html", "pairing.js", "client/index.js"] {
                anyhow::ensure!(
                    dir.join(asset).is_file(),
                    "{} 缺失，请运行 npm run build 或使用 --no-web",
                    dir.join(asset).display()
                );
            }
        }
        let tcp = TcpListener::bind(addr).await.context("无法监听节点地址")?;
        let origins = Origins::new(tcp.local_addr()?, public_url, extra)?;
        Ok(Self {
            tcp,
            origins,
            web_dir,
        })
    }

    pub async fn serve(
        self,
        store: AccessStore,
        domain: crate::domains::direct::DirectChatDomain,
        policy: super::DirectPolicy,
    ) -> Result<()> {
        let node = Node::new(store, self.origins, domain, policy);
        direct::schedule_expiry(node.clone());
        if self.web_dir.is_none() {
            eprintln!("无头模式仅提供 API。请在独立客户端中使用配对码。");
        } else if self.tcp.local_addr()?.ip().is_loopback()
            && node.origins.public.starts_with("http://")
        {
            eprintln!(
                "当前仅本机可用。手机扫码请通过 --bind 指定本机局域网地址，或使用本机 HTTPS 反向代理。"
            );
        }
        let app = router(node.clone(), self.web_dir);
        println!("LISTENING http://{}", self.tcp.local_addr()?);
        console::start(node).await?;
        let service = app.into_make_service_with_connect_info::<SocketAddr>();
        tokio::select! {
            result = axum::serve(self.tcp, service).into_future() => result?,
            result = tokio::signal::ctrl_c() => result?,
        }
        Ok(())
    }
}
