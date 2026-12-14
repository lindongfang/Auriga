//! 运行时管理单一远程监听器。请求进入有界队列后，即使调用方离开也要完成排空。
use super::super::transport::remote::{
    RemoteBackend, RemoteGatewayConfig, RemoteWsChannel, RunningRemoteGateway, TlsIdentitySigner,
    TlsProvisioningMode, build_self_signed_tls_config, start_remote_gateway,
};
use super::remote_gateway_adapter::{
    PlatformTlsIdentitySigner, inspect_and_build_custom_tls_config,
};
use crate::ports::remote_gateway::{
    BoxFuture, RemoteEnableRequest, RemoteGatewayPort, RemoteGatewayStatusSnapshot,
};
use auriga_platform::keyvault::PlatformSigningKey;
use auriga_protocol::{ContractErrorCategory, RemoteTlsProvisioningModeWire};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

type Reply = Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>;
enum Request {
    Enable(RemoteEnableRequest),
    Disable,
    StopAccepting,
    Shutdown(Duration),
}
pub(crate) struct Command(Request, oneshot::Sender<Reply>);

#[derive(Default)]
struct State {
    #[cfg(test)]
    gate: Mutex<Option<DrainGate>>,
    active: Mutex<Option<Arc<RunningRemoteGateway>>>,
    stopping: CancellationToken,
}
impl State {
    fn current(&self) -> Option<Arc<RunningRemoteGateway>> {
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn snapshot(&self) -> RemoteGatewayStatusSnapshot {
        self.current()
            .as_deref()
            .map(build_snapshot)
            .unwrap_or_default()
    }
    async fn drain(&self, timeout: Duration) {
        if let Some(gw) = self.current() {
            #[cfg(test)]
            {
                let gate = self.gate.lock().unwrap().take();
                if let Some((entered, release)) = gate {
                    let _ = entered.send(());
                    let _ = release.await;
                }
            }
            gw.shutdown_and_drain(timeout).await;
            self.active
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
        }
    }
}
fn unavailable() -> (ContractErrorCategory, String) {
    (
        ContractErrorCategory::InternalUnavailable,
        "远程管理通道已关闭".to_owned(),
    )
}

/// 仅运行时持有停机和任务回收能力，应用只得到 `RemoteGatewayPort`。
pub struct HostRemoteGatewayController {
    tx: mpsc::Sender<Command>,
    state: Arc<State>,
    join: Mutex<Option<tokio::task::JoinHandle<()>>>,
}
impl HostRemoteGatewayController {
    pub(crate) fn channel() -> (Arc<Self>, mpsc::Receiver<Command>) {
        let (tx, rx) = mpsc::channel(16);
        (
            Arc::new(Self {
                tx,
                state: Arc::default(),
                join: Mutex::default(),
            }),
            rx,
        )
    }
    pub(crate) fn start<B: RemoteBackend<Session = RemoteWsChannel> + 'static>(
        &self,
        rx: mpsc::Receiver<Command>,
        signing_key: Arc<PlatformSigningKey>,
        gateway_config: RemoteGatewayConfig,
        backend: Arc<B>,
    ) {
        let manager = Manager {
            state: self.state.clone(),
            signing_key,
            gateway_config,
            backend,
        };
        *self
            .join
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(tokio::spawn(manager.run(rx)));
    }
    async fn send(&self, req: Request) -> Reply {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Command(req, tx))
            .await
            .map_err(|_| unavailable())?;
        rx.await.map_err(|_| unavailable())?
    }
    pub(crate) async fn stop_accepting(&self) {
        self.state.stopping.cancel();
        let _ = self.send(Request::StopAccepting).await;
    }
    pub(crate) async fn drain_and_close(&self, timeout: Duration) {
        self.state.stopping.cancel();
        let _ = self.send(Request::Shutdown(timeout)).await;
        let handle = self
            .join
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(task) = handle {
            let _ = task.await;
        }
    }
    pub(crate) fn cancel_now(&self) {
        self.state.stopping.cancel();
        if let Some(gw) = self.state.current() {
            gw.cancel_now();
        }
        if let Some(task) = self
            .join
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            task.abort();
        }
    }
}
impl RemoteGatewayPort for HostRemoteGatewayController {
    fn current_status(&self) -> RemoteGatewayStatusSnapshot {
        self.state.snapshot()
    }
    fn enable(&self, req: RemoteEnableRequest) -> BoxFuture<'_, Reply> {
        Box::pin(self.send(Request::Enable(req)))
    }
    fn disable(&self) -> BoxFuture<'_, Reply> {
        Box::pin(self.send(Request::Disable))
    }
}

struct Manager<B> {
    state: Arc<State>,
    signing_key: Arc<PlatformSigningKey>,
    gateway_config: RemoteGatewayConfig,
    backend: Arc<B>,
}
impl<B> Drop for Manager<B> {
    fn drop(&mut self) {
        if let Some(gw) = self.state.current() {
            gw.cancel_now();
        }
    }
}
impl<B: RemoteBackend<Session = RemoteWsChannel> + 'static> Manager<B> {
    async fn run(self, mut rx: mpsc::Receiver<Command>) {
        while let Some(Command(req, reply)) = rx.recv().await {
            let result = match req {
                Request::Enable(req) => self.enable(req).await,
                Request::Disable => {
                    self.state.drain(Duration::from_secs(2)).await;
                    Ok(self.state.snapshot())
                }
                Request::StopAccepting => {
                    if let Some(gw) = self.state.current() {
                        gw.stop_accepting().await;
                    }
                    Ok(self.state.snapshot())
                }
                Request::Shutdown(timeout) => {
                    self.state.drain(timeout).await;
                    let _ = reply.send(Ok(self.state.snapshot()));
                    break;
                }
            };
            let _ = reply.send(result);
        }
    }
    async fn enable(&self, req: RemoteEnableRequest) -> Reply {
        if self.state.stopping.is_cancelled() {
            return Err(unavailable());
        }
        let custom_pair = parse_custom_cert_pair(&req)?;
        let target_addr = parse_listen_addr(req.listen_addr.as_deref())?;

        if let Some(existing) = self.state.current() {
            let requested_explicit = req
                .listen_addr
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || custom_pair.is_some();
            if requested_explicit {
                return Err((
                    ContractErrorCategory::InvalidRequest,
                    "远程网关已处于开启状态，请先关闭后再更换监听地址或证书".to_owned(),
                ));
            }
            return Ok(build_snapshot(&existing));
        }

        let tls_materials = if let Some((cert_path, key_path)) = custom_pair {
            tokio::task::spawn_blocking(move || {
                inspect_and_build_custom_tls_config(&cert_path, &key_path)
            })
            .await
            .map_err(|_| {
                (
                    ContractErrorCategory::InternalUnavailable,
                    "自定义证书加载线程异常".to_owned(),
                )
            })?
            .map_err(|err| (ContractErrorCategory::InvalidRequest, err))?
        } else {
            let signing_key = Arc::clone(&self.signing_key);
            let san_ip = non_unspecified_ip(target_addr.ip());
            tokio::task::spawn_blocking(move || {
                let signer: Arc<dyn TlsIdentitySigner> =
                    Arc::new(PlatformTlsIdentitySigner::new(signing_key));
                build_self_signed_tls_config(signer, san_ip)
            })
            .await
            .map_err(|_| {
                (
                    ContractErrorCategory::InternalUnavailable,
                    "自签名 TLS 凭证装配线程异常".to_owned(),
                )
            })?
            .map_err(|err| (ContractErrorCategory::InternalUnavailable, err))?
        };

        if self.state.stopping.is_cancelled() {
            return Err(unavailable());
        }
        let running = Arc::new(
            start_remote_gateway(
                target_addr,
                tls_materials,
                self.backend.clone(),
                self.gateway_config,
            )
            .await
            .map_err(|err| (ContractErrorCategory::InvalidRequest, err))?,
        );
        if self.state.stopping.is_cancelled() {
            running.shutdown_and_drain(Duration::from_secs(1)).await;
            return Err(unavailable());
        }
        let snap = build_snapshot(&running);
        *self
            .state
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(running);
        Ok(snap)
    }
}
fn build_snapshot(gw: &RunningRemoteGateway) -> RemoteGatewayStatusSnapshot {
    RemoteGatewayStatusSnapshot {
        enabled: true,
        listen_addr: Some(gw.listen_addr().to_string()),
        tls_mode: Some(map_tls_mode(gw.mode())),
        tls_spki_fingerprint: Some(gw.spki_fingerprint_hex().to_owned()),
        active_remote_connections: gw.active_remote_connections(),
    }
}
fn parse_custom_cert_pair(
    req: &RemoteEnableRequest,
) -> Result<Option<(PathBuf, PathBuf)>, (ContractErrorCategory, String)> {
    let cert = req
        .tls_cert_pem_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let key = req
        .tls_key_pem_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (cert, key) {
        (None, None) => Ok(None),
        (Some(c), Some(k)) => Ok(Some((
            Path::new(c).to_path_buf(),
            Path::new(k).to_path_buf(),
        ))),
        _ => Err((
            ContractErrorCategory::InvalidRequest,
            "自定义证书模式必须同时成对提供 tls_cert_pem_path 与 tls_key_pem_path".to_owned(),
        )),
    }
}

fn parse_listen_addr(raw: Option<&str>) -> Result<SocketAddr, (ContractErrorCategory, String)> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty());
    match trimmed {
        None => Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)),
        Some(text) => text.parse::<SocketAddr>().map_err(|err| {
            (
                ContractErrorCategory::InvalidRequest,
                format!("监听地址 '{text}' 不是合法 HOST:PORT：{err}"),
            )
        }),
    }
}

const fn non_unspecified_ip(ip: IpAddr) -> Option<IpAddr> {
    if ip.is_unspecified() { None } else { Some(ip) }
}

const fn map_tls_mode(mode: TlsProvisioningMode) -> RemoteTlsProvisioningModeWire {
    match mode {
        TlsProvisioningMode::SelfSignedSpkiPinned => {
            RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned
        }
        TlsProvisioningMode::CustomCertificate => RemoteTlsProvisioningModeWire::CustomCertificate,
    }
}

#[cfg(test)]
type DrainGate = (oneshot::Sender<()>, oneshot::Receiver<()>);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::{HeadlessHost, HeadlessHostConfig, host_paths::HostPaths};
    fn pause_drain(
        ctrl: &HostRemoteGatewayController,
    ) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered, waiting) = oneshot::channel();
        let (resume, release) = oneshot::channel();
        *ctrl.state.gate.lock().unwrap() = Some((entered, release));
        (waiting, resume)
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rngw_003_management_survives_cancel_and_shutdown() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("auriga-gateway-{unique}"));
        let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).unwrap();
        let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
        cfg.trusted_desktop_executables = Some(vec![]);
        cfg.keyvault_prefer_hardware = false;
        cfg.allow_linux_keyfile_fallback = true;
        cfg.keyvault_isolated_namespace = Some(format!("gateway-{unique}"));
        let host = HeadlessHost::start(cfg).unwrap();
        let ctrl = host.remote_gateway();
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = occupied.local_addr().unwrap();
        let req = RemoteEnableRequest {
            listen_addr: Some(addr.to_string()),
            ..Default::default()
        };
        assert!(ctrl.enable(req.clone()).await.is_err());
        assert_eq!(
            ctrl.current_status(),
            RemoteGatewayStatusSnapshot::default()
        );
        drop(occupied);
        let barrier = tokio::sync::Barrier::new(2);
        let start = async || {
            barrier.wait().await;
            ctrl.enable(req.clone()).await
        };
        let (a, b) = tokio::join!(start(), start());
        let (Ok(enabled), Err((ContractErrorCategory::InvalidRequest, _))) =
            (if a.is_ok() { (a, b) } else { (b, a) })
        else {
            panic!("one explicit bind")
        };
        assert_eq!(
            enabled.listen_addr.as_deref(),
            Some(addr.to_string().as_str())
        );
        assert_eq!(
            ctrl.enable(RemoteEnableRequest::default()).await.unwrap(),
            enabled
        );
        assert!(std::net::TcpListener::bind(addr).is_err());
        let (waiting, resume) = pause_drain(ctrl);
        let control = ctrl.clone();
        let waiter = tokio::spawn(async move { control.disable().await });
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .unwrap()
            .unwrap();
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
        assert_eq!(ctrl.current_status(), enabled);
        let (tx, rx) = oneshot::channel();
        ctrl.tx
            .send(Command(Request::Enable(req.clone()), tx))
            .await
            .unwrap();
        resume.send(()).unwrap();
        assert_eq!(rx.await.unwrap().unwrap(), enabled);
        assert_eq!(
            ctrl.disable().await.unwrap(),
            RemoteGatewayStatusSnapshot::default()
        );
        assert!(std::net::TcpListener::bind(addr).is_ok());
        ctrl.enable(req.clone()).await.unwrap();
        let (waiting, resume) = pause_drain(ctrl);
        let shutdown = async {
            tokio::time::timeout(Duration::from_secs(5), waiting)
                .await
                .unwrap()
                .unwrap();
            let late = async {
                ctrl.state.stopping.cancelled().await;
                resume.send(()).unwrap();
                assert!(ctrl.enable(req).await.is_err());
            };
            tokio::join!(host.shutdown(), late);
        };
        let (result, ()) = tokio::join!(ctrl.disable(), shutdown);
        assert!(!result.unwrap().enabled);
        assert!(ctrl.join.lock().unwrap().is_none());
        assert!(ctrl.tx.is_closed());
        assert_eq!(
            ctrl.current_status(),
            RemoteGatewayStatusSnapshot::default()
        );
        assert!(std::net::TcpListener::bind(addr).is_ok());
        drop(host);
        let _ = std::fs::remove_dir_all(root);
    }
}
