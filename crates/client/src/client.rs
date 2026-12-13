//! 单连接调用层。以请求标识关联结果，连接中断后由调用方核实未回执命令。
#[cfg(feature = "local")]
use crate::local::{self, LocalOwnerStream};
#[cfg(feature = "remote")]
use crate::remote::{self, Socket};
use crate::{
    Connected,
    state::{Intent, State, allowed},
};
#[cfg(feature = "remote")]
use auriga_protocol::MAX_CONTROL_FRAME_BYTES;
use auriga_protocol::{
    AccessScope, ClientFrame, CommandPayload, DisconnectReason, ServerFrame, SubscriptionTarget,
    TimelineEventStamp, WelcomeFrame,
};
#[cfg(feature = "remote")]
use futures_util::SinkExt as _;
#[cfg(feature = "local")]
use std::sync::atomic::AtomicBool;
use std::time::Duration;
#[cfg(feature = "remote")]
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Denied,
    Duplicate,
    Closed,
    Protocol,
    Goodbye(DisconnectReason),
}

#[cfg(feature = "local")]
struct CancelOnDrop(std::sync::Arc<AtomicBool>);
#[cfg(feature = "local")]
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

enum Transport {
    Embedded(
        tokio::sync::mpsc::Sender<ClientFrame>,
        tokio::sync::mpsc::Receiver<ServerFrame>,
    ),
    #[cfg(feature = "local")]
    Local(LocalOwnerStream),
    #[cfg(feature = "remote")]
    Remote(Box<Socket>),
}
/// 每个实例只服务一个已验证的连接。出站后未收到回执的命令执行结果未知。
pub struct Client {
    transport: Option<Transport>,
    welcome: WelcomeFrame,
    state: State,
    sent: u64,
}

#[cfg(feature = "local")]
impl From<Connected<LocalOwnerStream>> for Client {
    fn from(c: Connected<LocalOwnerStream>) -> Self {
        Self::new(Transport::Local(c.transport), c.welcome)
    }
}
#[cfg(feature = "remote")]
impl From<Connected<Socket>> for Client {
    fn from(c: Connected<Socket>) -> Self {
        Self::new(Transport::Remote(Box::new(c.transport)), c.welcome)
    }
}

impl Client {
    /// 在新的进程内通道发送一次 Hello，核对节点身份及本机工作台授权。
    /// # Errors
    /// 对端拒绝、协议不符、节点不匹配或超时即丢弃本通道。
    pub async fn connect_in_process(
        channel: (
            tokio::sync::mpsc::Sender<ClientFrame>,
            tokio::sync::mpsc::Receiver<ServerFrame>,
        ),
        expected_node: &str,
    ) -> Result<Self, Error> {
        let (tx, mut rx) = channel;
        let kind = auriga_protocol::ClientKind::LocalWorkbench;
        let welcome = tokio::time::timeout(Duration::from_secs(5), async {
            tx.send(ClientFrame::Hello {
                hello: auriga_protocol::HelloFrame {
                    features: vec![auriga_protocol::FEATURE_READ_ONLY_EXTENSIONS_V1.to_owned()],
                    ..auriga_protocol::HelloFrame::current(kind)
                },
                device_assertion: None,
            })
            .await
            .map_err(|_| Error::Closed)?;
            match rx.recv().await {
                Some(ServerFrame::Welcome { welcome }) => Ok(welcome),
                Some(ServerFrame::Goodbye { reason }) => Err(Error::Goodbye(reason)),
                _ => Err(Error::Protocol),
            }
        })
        .await
        .map_err(|_| Error::Closed)??;
        let c = Connected::verify(
            Transport::Embedded(tx, rx),
            welcome,
            kind,
            Some(expected_node),
        )
        .map_err(|_| Error::Protocol)?;
        Ok(Self::new(c.transport, c.welcome))
    }
    fn new(transport: Transport, welcome: WelcomeFrame) -> Self {
        Self {
            transport: Some(transport),
            welcome,
            state: State::default(),
            sent: 0,
        }
    }
    #[must_use]
    pub fn welcome(&self) -> Option<&WelcomeFrame> {
        self.transport.as_ref().map(|_| &self.welcome)
    }

    /// 握手后完整写出的业务帧数，不含心跳。
    #[must_use]
    pub fn sent_frames(&self) -> u64 {
        self.sent
    }
    /// 取走传输直至完整写入，取消或异常时禁止复用半帧连接。
    async fn send(&mut self, frame: ClientFrame) -> Result<(), Error> {
        #[cfg_attr(not(any(feature = "remote", feature = "local")), allow(unused_mut))]
        let mut transport = self.transport.take().ok_or(Error::Closed)?;
        match transport {
            Transport::Embedded(ref tx, _) => {
                tokio::time::timeout(Duration::from_secs(5), tx.send(frame))
                    .await
                    .map_err(|_| Error::Closed)?
                    .map_err(|_| Error::Closed)?;
            }
            #[cfg(feature = "local")]
            Transport::Local(mut stream) => {
                let cancel = CancelOnDrop(std::sync::Arc::default());
                let stop = cancel.0.clone();
                let end = std::time::Instant::now() + Duration::from_secs(5);
                transport = tokio::task::spawn_blocking(move || {
                    local::write_until(&mut stream, &frame, end, &stop)
                        .map_err(|_| Error::Closed)?;
                    Ok(Transport::Local(stream))
                })
                .await
                .map_err(|_| Error::Closed)??;
            }
            #[cfg(feature = "remote")]
            Transport::Remote(ref mut ws) => {
                let text = serde_json::to_string(&frame).map_err(|_| Error::Protocol)?;
                if text.len() > MAX_CONTROL_FRAME_BYTES {
                    return Err(Error::Protocol);
                }
                ws.send(Message::Text(text.into()))
                    .await
                    .map_err(|_| Error::Closed)?;
            }
        }
        self.transport = Some(transport);
        self.sent = self.sent.saturating_add(1);
        Ok(())
    }
    /// # Errors
    /// 失效连接、重复标识、受限中继或发送失败时返回错误。
    pub async fn command(&mut self, id: String, command: CommandPayload) -> Result<(), Error> {
        if self.welcome().ok_or(Error::Closed)?.granted_scope == AccessScope::RemoteNotifier {
            return Err(Error::Denied);
        }
        if !self.state.used_requests.insert(id.clone()) {
            return Err(Error::Duplicate);
        }
        self.send(ClientFrame::Command {
            request_id: id.clone(),
            command,
        })
        .await?;
        self.state.requests.insert(id);
        Ok(())
    }
    /// 仅撤销本地等待，不推断远端执行状态。
    pub fn cancel_wait(&mut self, id: &str) -> bool {
        self.transport.is_some() && self.state.requests.remove(id)
    }
    /// # Errors
    /// 拒绝重复标识和无授权的订阅。分页补齐时使用新标识与实际应用游标。
    pub async fn subscribe(&mut self, id: String, target: SubscriptionTarget) -> Result<(), Error> {
        if !allowed(self.welcome().ok_or(Error::Closed)?, &target) {
            return Err(Error::Denied);
        }
        if !self.state.used_subscriptions.insert(id.clone()) {
            return Err(Error::Duplicate);
        }
        self.send(ClientFrame::Subscribe {
            subscription_id: id.clone(),
            target: target.clone(),
        })
        .await?;
        self.state.active.insert(id, Intent::new(target));
        Ok(())
    }
    /// # Errors
    /// 无此订阅或发送失败。
    pub async fn unsubscribe(&mut self, id: &str) -> Result<(), Error> {
        self.state.active.remove(id).ok_or(Error::Denied)?;
        self.send(ClientFrame::Unsubscribe {
            subscription_id: id.to_owned(),
        })
        .await
    }
    /// 确认本订阅实际应用到的事件，拒绝旧代及未投递位置。
    pub fn applied(&mut self, id: &str, stamp: TimelineEventStamp) -> bool {
        self.state
            .active
            .get_mut(id)
            .is_some_and(|i| i.applied(stamp))
    }
    /// # Errors
    /// 新连接恢复订阅失败。仅继承同节点且仍有权限的订阅，不重发命令。
    pub async fn reconnect(self, mut fresh: Self) -> Result<Self, Error> {
        if !fresh.state.used_requests.is_empty() || !fresh.state.used_subscriptions.is_empty() {
            return Err(Error::Duplicate);
        }
        let welcome = fresh.welcome().ok_or(Error::Closed)?;
        if self.welcome.node_id == welcome.node_id {
            drop(self.transport);
            for (id, intent) in self.state.active {
                if allowed(&fresh.welcome, &intent.target) {
                    fresh.subscribe(id, intent.target).await?;
                }
            }
        }
        Ok(fresh)
    }
    /// 等待匹配事件，过滤迟到帧。取消正在读取的 future 将关闭旧连接。
    /// # Errors
    /// 撤权、协议错误与断线都使旧连接失效，未确认命令结果未知。
    pub async fn next(&mut self) -> Result<ServerFrame, Error> {
        let mut transport = self.transport.take().ok_or(Error::Closed)?;

        loop {
            let event = match transport {
                Transport::Embedded(_, ref mut rx) => rx.recv().await.ok_or(Error::Closed)?,
                #[cfg(feature = "local")]
                Transport::Local(mut stream) => {
                    let cancel = CancelOnDrop(std::sync::Arc::default());
                    let stop = cancel.0.clone();
                    let (stream, event) = tokio::task::spawn_blocking(move || {
                        let event = local::read_server_frame_poll(
                            &mut stream,
                            Duration::from_millis(50),
                            &stop,
                        );
                        (stream, event)
                    })
                    .await
                    .map_err(|_| Error::Closed)?;
                    transport = Transport::Local(stream);
                    let Some(event) = event.map_err(|_| Error::Closed)? else {
                        continue;
                    };
                    event
                }
                #[cfg(feature = "remote")]
                Transport::Remote(ref mut ws) => {
                    remote::receive(ws).await.map_err(|_| Error::Closed)?
                }
            };
            if let ServerFrame::Goodbye { reason } = event {
                if matches!(
                    reason,
                    DisconnectReason::DeviceRevoked
                        | DisconnectReason::Unauthorized
                        | DisconnectReason::RepairingInvalidated
                ) {
                    self.state.active.clear();
                }
                return Err(Error::Goodbye(reason));
            }
            if self.state.route(&event).map_err(|()| Error::Protocol)? {
                self.transport = Some(transport);
                return Ok(event);
            }
        }
    }
}
