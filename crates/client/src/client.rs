//! 单连接调用层。以请求标识关联结果，连接中断后由调用方核实未回执命令。
#[cfg(feature = "local")]
use crate::local::{self, LocalOwnerStream};
#[cfg(feature = "remote")]
use crate::remote::{ConnectFailure, RemoteConnection};
use crate::{
    Connected,
    state::{IdentifierBudget, IdentifierUsage, Intent, State, allowed},
};
use auriga_protocol::{
    AccessScope, ClientFrame, CommandPayload, DisconnectReason, ServerFrame, SubscriptionTarget,
    TimelineEventStamp, WelcomeFrame,
};
#[cfg(feature = "local")]
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Denied,
    Duplicate,
    /// 新编号超出显式配置的上限，未发送。
    BudgetExceeded,
    /// 编码或入队未完成，确定未发送。
    NotSent,
    /// 写入中断，命令结果未知。
    WriteInterrupted,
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
    Remote(Box<RemoteConnection>),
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
impl From<Connected<RemoteConnection>> for Client {
    fn from(c: Connected<RemoteConnection>) -> Self {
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
    /// 仅在新连接首次使用前设置限制。默认不限制。
    /// # Errors
    /// 已使用过编号的连接拒绝修改预算。
    pub fn set_identifier_budget(&mut self, budget: IdentifierBudget) -> Result<(), Error> {
        if self.state.usage.count != 0 {
            return Err(Error::Duplicate);
        }
        self.state.budget = budget;
        Ok(())
    }

    /// 包含已完成、取消和退订的编号，不含集合自身的内存开销。
    #[must_use]
    pub const fn identifier_usage(&self) -> IdentifierUsage {
        self.state.usage
    }

    /// 取走传输直至完整写入，取消或异常时禁止复用半帧连接。
    async fn send(&mut self, frame: ClientFrame) -> Result<(), Error> {
        #[cfg(feature = "remote")]
        let outgoing = if matches!(self.transport, Some(Transport::Remote(_))) {
            Some(crate::remote::encode(&frame).map_err(|_| Error::NotSent)?)
        } else {
            None
        };
        #[cfg(feature = "local")]
        let local_bytes = if matches!(self.transport, Some(Transport::Local(_))) {
            Some(auriga_protocol::codec::encode_frame_bytes(&frame).map_err(|_| Error::NotSent)?)
        } else {
            None
        };
        if matches!(self.transport, Some(Transport::Embedded(..))) {
            auriga_protocol::codec::encode_frame_bytes(&frame).map_err(|_| Error::NotSent)?;
        }
        #[cfg_attr(not(any(feature = "remote", feature = "local")), allow(unused_mut))]
        let mut transport = self.transport.take().ok_or(Error::Closed)?;
        match transport {
            Transport::Embedded(ref tx, _) => {
                tokio::time::timeout(Duration::from_secs(5), tx.send(frame))
                    .await
                    .map_err(|_| Error::NotSent)?
                    .map_err(|_| Error::NotSent)?;
            }
            #[cfg(feature = "local")]
            Transport::Local(mut stream) => {
                let cancel = CancelOnDrop(std::sync::Arc::default());
                let stop = cancel.0.clone();
                let end = std::time::Instant::now() + Duration::from_secs(5);
                transport = tokio::task::spawn_blocking(move || {
                    stream
                        .write_client_until(&local_bytes.ok_or(Error::NotSent)?, end, &stop)
                        .map_err(|_| Error::WriteInterrupted)?;
                    Ok(Transport::Local(stream))
                })
                .await
                .map_err(|_| Error::WriteInterrupted)??;
            }
            #[cfg(feature = "remote")]
            Transport::Remote(ref mut ws) => {
                ws.send_message(outgoing.ok_or(Error::NotSent)?).await?;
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
        if self.state.used_requests.contains(&id) {
            return Err(Error::Duplicate);
        }
        let usage = self.state.usage.add(&id, self.state.budget)?;
        self.send(ClientFrame::Command {
            request_id: id.clone(),
            command,
        })
        .await?;
        self.state.usage = usage;
        self.state.used_requests.insert(id.clone());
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
        if self.state.used_subscriptions.contains(&id) {
            return Err(Error::Duplicate);
        }
        let usage = self.state.usage.add(&id, self.state.budget)?;
        self.send(ClientFrame::Subscribe {
            subscription_id: id.clone(),
            target: target.clone(),
        })
        .await?;
        self.state.usage = usage;
        self.state.used_subscriptions.insert(id.clone());
        self.state.active.insert(id, Intent::new(target));
        Ok(())
    }
    /// # Errors
    /// 无此订阅或发送失败。
    pub async fn unsubscribe(&mut self, id: &str) -> Result<(), Error> {
        if !self.state.active.contains_key(id) {
            return Err(Error::Denied);
        }
        self.send(ClientFrame::Unsubscribe {
            subscription_id: id.to_owned(),
        })
        .await?;
        self.state.active.remove(id);
        Ok(())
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
            let mut projected = fresh.state.usage;
            for (id, intent) in &self.state.active {
                if allowed(welcome, &intent.target) {
                    projected = projected.add(id, fresh.state.budget)?;
                }
            }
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
                        let event = local::poll(&mut stream, Duration::from_millis(50), &stop);
                        (stream, event)
                    })
                    .await
                    .map_err(|_| Error::Closed)?;
                    transport = Transport::Local(stream);
                    let Some(event) = event.map_err(|err| match err {
                        local::ReadFailure::Protocol(_) => Error::Protocol,
                        local::ReadFailure::Closed(_) => Error::Closed,
                    })?
                    else {
                        continue;
                    };
                    event
                }
                #[cfg(feature = "remote")]
                Transport::Remote(ref mut ws) => {
                    ws.receive().await.map_err(|error| match error {
                        ConnectFailure::ProtocolIncompatible(_) => Error::Protocol,
                        _ => Error::Closed,
                    })?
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
#[cfg(test)]
mod budget_tests {
    use super::*;
    use auriga_protocol::{
        ClientKind, EmptyCommandParams, HelloFrame, PROTOCOL_VERSION, WatchTopic,
    };

    #[tokio::test]
    async fn long_connection_counts_cancelled_and_retired_ids() {
        let (tx, mut frames) = tokio::sync::mpsc::channel(4);
        let (server, rx) = tokio::sync::mpsc::channel(1);
        server
            .send(ServerFrame::Welcome {
                welcome: WelcomeFrame {
                    node_id: "n".into(),
                    protocol_version: PROTOCOL_VERSION,
                    product_version: "test".into(),
                    granted_scope: AccessScope::LocalOwner,
                    accepted_features: vec![],
                },
            })
            .await
            .expect("welcome");
        let mut client = Client::connect_in_process((tx, rx), "n")
            .await
            .expect("client");
        assert!(matches!(
            frames.recv().await,
            Some(ClientFrame::Hello {
                hello: HelloFrame {
                    client_kind: ClientKind::LocalWorkbench,
                    ..
                },
                ..
            })
        ));
        let cmd = || CommandPayload::HostStatus(EmptyCommandParams {});
        client
            .set_identifier_budget(IdentifierBudget {
                max_count: Some(20_000),
                max_bytes: None,
            })
            .expect("limit");
        for n in 0..10_000 {
            let id = n.to_string();
            client.command(id.clone(), cmd()).await.expect("command");
            assert!(client.cancel_wait(&id));
            client
                .subscribe(
                    id.clone(),
                    SubscriptionTarget::Watch {
                        topic: WatchTopic::SessionsSummary,
                    },
                )
                .await
                .expect("watch");
            client.unsubscribe(&id).await.expect("unsubscribe");
            assert!(matches!(
                frames.recv().await,
                Some(ClientFrame::Command { .. })
            ));
            assert!(matches!(
                frames.recv().await,
                Some(ClientFrame::Subscribe { .. })
            ));
            assert!(matches!(
                frames.recv().await,
                Some(ClientFrame::Unsubscribe { .. })
            ));
        }
        assert_eq!(
            client.command("0".into(), cmd()).await,
            Err(Error::Duplicate)
        );
        assert_eq!(
            client.command("new".into(), cmd()).await,
            Err(Error::BudgetExceeded)
        );
        assert_eq!(client.identifier_usage().count, 20_000);
        assert!(client.state.active.is_empty() && client.state.requests.is_empty());
        assert!(frames.try_recv().is_err());
    }
}
