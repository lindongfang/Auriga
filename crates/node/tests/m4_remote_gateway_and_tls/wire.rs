//! 复用现有本机帧与回环网关夹具。延迟上传只发送元数据，收到服务端信号后再控制正文。
use super::*;
use auriga_protocol::sideband::{BlobIngressResponse, RemoteBlobStagedOutcome};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const DEVICE: &str = "ivl-sideband";

pub(super) enum Wire {
    Ipc,
    Https {
        addr: SocketAddr,
        spki: String,
        key: Box<SigningKey>,
        seq: u32,
    },
}

pub(super) enum Control {
    Ipc(LocalOwnerStream),
    Wss(Box<WebSocketStream<TlsStream<TcpStream>>>),
}

pub(super) enum Pending {
    Ipc(LocalOwnerStream),
    Https(Box<TlsStream<TcpStream>>),
}

fn ipc_write(stream: &mut LocalOwnerStream, bytes: &[u8]) {
    tokio::task::block_in_place(|| {
        stream
            .write_client_until(bytes, Instant::now() + WAIT, &AtomicBool::new(false))
            .unwrap();
    });
}

fn ipc_start(host: &HeadlessHost, id: &str, len: usize) -> LocalOwnerStream {
    let mut stream = LocalOwnerStream::connect(host.blob_ingress_endpoint()).unwrap();
    let meta = json!({"blobId": id, "mediaType": "image/png", "byteLen": len});
    ipc_write(
        &mut stream,
        &auriga_protocol::encode_frame_bytes(&meta).unwrap(),
    );
    stream
}

impl Wire {
    pub(super) async fn https(owner: &mut InProcessProtocolClient) -> Self {
        let (addr, spki, _) = enable_gateway_via_owner(owner, RemoteEnableParams::default()).await;
        assert!(addr.ip().is_loopback());
        let (key, public, _) = generate_p256_device_material(63);
        approve_device_via_owner(owner, DEVICE, RemotePeerRole::Client, &public).await;
        Self::Https {
            addr,
            spki,
            key: Box::new(key),
            seq: 0,
        }
    }

    pub(super) async fn replace_authorization(&mut self, owner: &mut InProcessProtocolClient) {
        let Self::Https { key, .. } = self else {
            panic!("需要远程设备");
        };
        let (next, public, _) = generate_p256_device_material(64);
        approve_device_via_owner(owner, DEVICE, RemotePeerRole::Client, &public).await;
        **key = next;
    }

    pub(super) fn owner(&self) -> &'static str {
        match self {
            Self::Ipc => "local:owner",
            Self::Https { .. } => "device:ivl-sideband",
        }
    }

    fn remote(&mut self, host: &HeadlessHost, scope: &str) -> Option<(SocketAddr, &str, String)> {
        let Self::Https {
            addr,
            spki,
            key,
            seq,
        } = self
        else {
            return None;
        };
        *seq += 1;
        let now = current_unix_secs();
        let token = sign_device_es256_jws(
            key,
            DEVICE,
            host.node_id(),
            spki,
            now,
            now + 60,
            &format!("ivl-sideband-{seq:08}"),
            scope,
        );
        Some((*addr, spki, token))
    }

    pub(super) async fn connect(&mut self, host: &HeadlessHost) -> Control {
        let (mut control, kind, scope, device_assertion) =
            if let Some((addr, spki, compact_jws)) = self.remote(host, "ws") {
                let ws = connect_remote_wss(addr, spki).await.unwrap();
                (
                    Control::Wss(Box::new(ws)),
                    ClientKind::RemoteSessionClient,
                    AccessScope::RemoteClient,
                    Some(DeviceAssertion {
                        device_id: DEVICE.into(),
                        compact_jws,
                    }),
                )
            } else {
                let ipc = LocalOwnerStream::connect(host.endpoint()).unwrap();
                (
                    Control::Ipc(ipc),
                    ClientKind::LocalWorkbench,
                    AccessScope::LocalOwner,
                    None,
                )
            };
        control
            .send(&ClientFrame::Hello {
                hello: HelloFrame::current(kind),
                device_assertion,
            })
            .await;
        assert!(
            matches!(control.receive().await, ServerFrame::Welcome { welcome }
            if welcome.granted_scope == scope && welcome.node_id == host.node_id())
        );
        control
    }

    pub(super) async fn stage(&mut self, host: &HeadlessHost, image: Image) -> i64 {
        let Image(id, bytes) = image;
        let start = current_unix_secs();
        let expires = if let Some((addr, spki, token)) = self.remote(host, "blob") {
            let (status, _, body) = http_remote_call(
                addr,
                spki,
                Method::POST,
                "/api/access/v1/blobs",
                &[
                    ("Authorization", &format!("Bearer {token}")),
                    ("X-Auriga-Device-Id", DEVICE),
                    ("X-Auriga-Blob-Id", id),
                    ("Content-Type", "image/png"),
                ],
                bytes.to_vec(),
            )
            .await;
            assert_eq!(status, 201);
            let result: RemoteBlobStagedOutcome = serde_json::from_slice(&body).unwrap();
            assert_eq!(result.blob_id, id);
            assert_eq!(result.byte_len, bytes.len() as u64);
            result.expires_at_ms
        } else {
            let mut stream = ipc_start(host, id, bytes.len());
            ipc_write(&mut stream, bytes);
            let result: BlobIngressResponse = read_ipc_frame(&mut stream);
            assert!(result.ok && result.error.is_none());
            let info = result.blob.unwrap();
            assert_eq!(info.blob_id, id);
            assert_eq!(info.owner_client_id, self.owner());
            assert_eq!(info.byte_len, bytes.len() as u64);
            assert!(info.is_ephemeral && info.root_session_id.is_none());
            assert_eq!(info.sha256_hex, sha256_hex(bytes));
            info.expires_at_ms.unwrap()
        };
        assert!(((start + 600) * 1000..(current_unix_secs() + 601) * 1000).contains(&expires));
        image.check(host, self.owner(), Some(expires), None);
        expires
    }

    pub(super) async fn pause(&mut self, host: &HeadlessHost, id: &str) -> Pending {
        if let Some((addr, spki, token)) = self.remote(host, "blob") {
            let mut stream = connect_tls13_pinned(addr, spki).await.unwrap();
            let request = format!(
                "POST /api/access/v1/blobs HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\n\
                 X-Auriga-Device-Id: {DEVICE}\r\nX-Auriga-Blob-Id: {id}\r\nContent-Type: image/png\r\n\
                 Expect: 100-continue\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                OLD.len()
            );
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut interim = [0; 25];
            stream.read_exact(&mut interim).await.unwrap();
            assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");
            Pending::Https(Box::new(stream))
        } else {
            let ready = host.watch_local_blob_body_for_test();
            let stream = ipc_start(host, id, OLD.len());
            tokio::task::block_in_place(|| ready.recv_timeout(WAIT)).expect("IPC 未进入读正文阶段");
            Pending::Ipc(stream)
        }
    }
}

impl Pending {
    pub(super) async fn reject_replaced_authorization(self) {
        let Self::Https(mut stream) = self else {
            panic!("需要远程上传");
        };
        stream.write_all(OLD).await.unwrap();
        let mut response = Vec::new();
        if let Err(error) = stream.take(8192).read_to_end(&mut response).await {
            assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
        }
        assert!(response.len() < 8192 && response.starts_with(b"HTTP/1.1 401 "));
        assert!(response.windows(4).any(|part| part == b"\r\n\r\n"));
        let marker = b"old-upload";
        assert!(!response.windows(marker.len()).any(|v| v == marker));
    }

    pub(super) async fn reject_late_body(self) {
        match self {
            Self::Ipc(mut stream) => {
                ipc_write(&mut stream, OLD);
                let result: BlobIngressResponse = read_ipc_frame(&mut stream);
                assert!(!result.ok && result.blob.is_none());
                let err = result.error.expect("missing upload error");
                assert!(err.contains("InvalidRequest") && !err.contains("old-upload"));
            }
            Self::Https(mut stream) => {
                stream.write_all(OLD).await.unwrap();
                let mut status = [0; 12];
                stream.read_exact(&mut status).await.unwrap();
                assert_eq!(&status, b"HTTP/1.1 400");
            }
        }
    }
}

impl Control {
    pub(super) async fn send(&mut self, frame: &ClientFrame) {
        match self {
            Self::Ipc(stream) => {
                ipc_write(stream, &auriga_protocol::encode_frame_bytes(frame).unwrap());
            }
            Self::Wss(ws) => ws_send_frame(ws, frame).await.unwrap(),
        }
    }

    pub(super) async fn receive(&mut self) -> ServerFrame {
        match self {
            Self::Ipc(stream) => read_owner_frame(stream),
            Self::Wss(ws) => ws_recv_server_frame(ws, WAIT)
                .await
                .expect("missing WSS frame"),
        }
    }

    pub(super) async fn command(&mut self, id: &str, command: CommandPayload) -> CommandOutcome {
        self.send(&ClientFrame::Command {
            request_id: id.into(),
            command,
        })
        .await;
        loop {
            match self.receive().await {
                ServerFrame::CommandResult {
                    request_id,
                    outcome,
                } if request_id == id => return outcome,
                ServerFrame::StreamDelta { .. } => {}
                _ => panic!("unexpected control frame"),
            }
        }
    }

    pub(super) async fn disconnect(mut self, host: &HeadlessHost) {
        // 关闭套接字并不证明旧组已回收，等待该宿主唯一主动断开的控制连接清理返回。
        let mut events = host.connection_registry().observe_frames();
        if let Self::Wss(ws) = &mut self {
            ws.as_mut().close(None).await.unwrap();
        }
        drop(self);
        let mut started = None;
        loop {
            let (_, _, stage, order, shutdown) = events.recv().await.expect("cleanup trace lost");
            match stage {
                "cleanup" => assert!(shutdown == 0 && started.replace(order).is_none()),
                "cleaned" => {
                    assert!(shutdown == 0 && started == Some(order));
                    break;
                }
                _ => {}
            }
        }
    }
}
