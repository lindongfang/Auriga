//! Windows real-node HTTPS/WSS acceptance tests for `deliver-native-session-import`
//! covering `NSI-004`..`NSI-012`.

use super::*;
use crate::domain::EntityId;
use crate::domain::native::NativeSessionKey;
use crate::domain::native_catalog::{CatalogDraft, CatalogResult, SourceSelection};
use crate::domain::source_sessions::SourceLaunchSelection;
use crate::node::import_session::ImportTestFault;
use sqlx::Row as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_NSI_REQ: AtomicU64 = AtomicU64::new(10_000);

const fn nsi_id(n: u8) -> EntityId {
    EntityId::from_bytes([0xB0, n, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, n])
}

fn nsi_deadline() -> crate::application::request_registry::RegistryDeadline {
    crate::application::request_registry::RegistryDeadline::new(
        tokio::time::Instant::now() + Duration::from_secs(30),
    )
}

fn utf16le_b64(value: &str) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(
        value
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

fn subagent_sid(root: &str, bare: &str) -> String {
    let enc_root: String = url::form_urlencoded::byte_serialize(root.as_bytes()).collect();
    let enc_bare: String = url::form_urlencoded::byte_serialize(bare.as_bytes()).collect();
    format!("{enc_root}:subagent:{enc_bare}")
}

fn find_node_executable() -> PathBuf {
    for candidate in [
        r"D:\Application\Node\nodejs\node.exe",
        r"C:\Program Files\nodejs\node.exe",
    ] {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return p;
        }
    }
    if let Ok(output) = std::process::Command::new("where.exe").arg("node").output()
        && output.status.success()
        && let Some(line) = String::from_utf8_lossy(&output.stdout).lines().next()
    {
        let trimmed = PathBuf::from(line.trim());
        if trimmed.is_file() {
            return trimmed;
        }
    }
    panic!("node.exe executable not found for ACP test peer");
}

fn write_import_acp_peer(dir: &std::path::Path) -> PathBuf {
    let script = dir.join("import-acp-peer.mjs");
    let source = r#"
import fs from "node:fs";
import readline from "node:readline";

const cfgPath = process.env.ACP_PEER_CONFIG_FILE;
const logPath = process.env.ACP_PEER_LOG_FILE;

function readCfg() {
  return JSON.parse(fs.readFileSync(cfgPath, "utf8"));
}
function logEvent(entry) {
  if (logPath) {
    fs.appendFileSync(logPath, JSON.stringify({ pid: process.pid, ...entry }) + "\n");
  }
}
function send(msg) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
}
function subagentSid(rootSid, bare) {
  return `${encodeURIComponent(rootSid)}:subagent:${encodeURIComponent(bare)}`;
}

async function handleRequest(msg) {
  const cfg = readCfg();
  const { id, method, params } = msg;
  logEvent({ method, params });

  if (method === "initialize") {
    const version = Number(cfg.protocolVersion ?? 2);
    const mode = cfg.capabilityMode ?? "replay_capable";
    const includeList = cfg.disableList !== true;
    const includeClose = cfg.disableClose !== true;
    const occupancyDetection = cfg.occupancyDetection === true;
    if (version === 2) {
      let capabilities = {};
      if (mode !== "pure_memory") {
        const session = {};
        if (includeList) session.list = {};
        if (includeClose) session.close = {};
        session.resume = mode === "resume_only" ? { replayFrom: false } : { replayFrom: true };
        capabilities = { session };
        if (occupancyDetection) {
          capabilities.occupancyDetection = true;
        }
      }
      send({
        id,
        result: {
          protocolVersion: 2,
          info: { name: "import-acp-peer", version: "2.0.0" },
          capabilities,
        },
      });
      return;
    }
    const loadSession =
      mode === "replay_capable" || mode === "replay_and_resume" || mode === "v1_load_only";
    const sessionCapabilities = {};
    if (includeClose) sessionCapabilities.close = {};
    if (includeList) sessionCapabilities.list = {};
    if (mode !== "pure_memory" && mode !== "v1_load_only") {
      sessionCapabilities.resume = {};
    }
    const agentCapabilities = { loadSession, sessionCapabilities };
    if (occupancyDetection) {
      agentCapabilities.occupancyDetection = true;
    }
    send({
      id,
      result: {
        protocolVersion: 1,
        agentInfo: { name: "import-acp-peer", version: "1.0.0" },
        agentCapabilities,
      },
    });
    return;
  }

  if (method === "session/resume" || method === "session/load") {
    if (cfg.occupiedError) {
      send({
        id,
        error: {
          code: cfg.occupiedCode ?? -32042,
          message: "session occupied by external writer",
          data: cfg.occupiedData ?? { reason: "session_occupied" },
        },
      });
      return;
    }
    if (Array.isArray(cfg.rejectSessionIds) && cfg.rejectSessionIds.includes(params.sessionId)) {
      send({
        id,
        error: {
          code: -32001,
          message: `unknown session ${params.sessionId}`,
        },
      });
      return;
    }
    if (!params?.replayFrom && cfg.loadBarrierEnteredFile) {
      fs.writeFileSync(cfg.loadBarrierEnteredFile, "entered");
    }
    if (!params?.replayFrom && cfg.loadBarrierReleaseFile) {
      while (!fs.existsSync(cfg.loadBarrierReleaseFile)) {
        await new Promise((r) => setTimeout(r, 15));
      }
    }
    const latest = readCfg();
    const version = Number(latest.protocolVersion ?? 2);
    const texts = Array.isArray(latest.replayTexts) ? latest.replayTexts : ["imported-turn-1"];
    const childId =
      latest.replayChildId && !String(params.sessionId).includes(":subagent:")
        ? subagentSid(params.sessionId, latest.replayChildId)
        : null;

    if (childId && !params?.replayFrom) {
      send({
        method: "session/update",
        params: {
          sessionId: params.sessionId,
          update: {
            sessionUpdate: "subagent_update",
            sessionId: childId,
            title: "Imported Worker",
            description: "worker",
            state: { state: "idle", background: [] },
          },
        },
      });
    }

    if (method === "session/load" || params?.replayFrom) {
      for (let i = 0; i < texts.length; i++) {
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: `imp-u-${i + 1}`,
              content: { type: "text", text: `user-${texts[i]}` },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: `imp-a-${i + 1}`,
              content: { type: "text", text: texts[i] },
            },
          },
        });
      }
      if (childId) {
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "subagent_update",
              sessionId: childId,
              title: "Imported Worker",
              description: "worker",
              state: { state: "idle", background: [] },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: childId,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: "child-u-1",
              content: { type: "text", text: "child-user-turn-1" },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: childId,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: "child-a-1",
              content: { type: "text", text: "child-agent-turn-1" },
            },
          },
        });
      }
      if (version === 2) {
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: { sessionUpdate: "replay_complete" },
          },
        });
      }
    }
    if (version === 2) {
      send({
        method: "session/update",
        params: {
          sessionId: params.sessionId,
          update: { sessionUpdate: "state_update", state: "idle" },
        },
      });
    }
    send({ id, result: { sessionId: params.sessionId } });
    return;
  }

  if (method === "session/close") {
    send({ id, result: {} });
    return;
  }

  send({ id, error: { code: -32601, message: `unknown method ${method}` } });
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  void handleRequest(JSON.parse(line));
});
"#;
    std::fs::write(&script, source).expect("write import acp peer script");
    script
}

struct ImportWssFixture {
    area: TestArea,
    cfg_path: PathBuf,
    log_path: PathBuf,
    script_path: PathBuf,
    node_exe: PathBuf,
    workspace_path: String,
    source_id: EntityId,
    workspace_id: EntityId,
}

impl ImportWssFixture {
    fn new(seed: u8) -> Self {
        let area = TestArea::new();
        let ws = area.directory.join("workspace");
        std::fs::create_dir_all(&ws).expect("create workspace");
        let cfg_path = area.directory.join("peer-config.json");
        let log_path = area.directory.join("peer-log.jsonl");
        let script_path = write_import_acp_peer(&area.directory);
        let node_exe = find_node_executable();
        let workspace_path = std::fs::canonicalize(&ws)
            .expect("canonical workspace")
            .to_string_lossy()
            .into_owned();
        Self {
            area,
            cfg_path,
            log_path,
            script_path,
            node_exe,
            workspace_path,
            source_id: nsi_id(seed),
            workspace_id: nsi_id(seed.wrapping_add(1)),
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "Ergonomic inline json! fixture helper"
    )]
    fn write_peer_cfg(&self, value: serde_json::Value) {
        std::fs::write(
            &self.cfg_path,
            serde_json::to_vec(&value).expect("serialize peer cfg"),
        )
        .expect("write peer cfg");
    }

    fn read_peer_logs(&self) -> Vec<serde_json::Value> {
        let Ok(raw) = std::fs::read_to_string(&self.log_path) else {
            return Vec::new();
        };
        raw.lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .collect()
    }

    async fn pair_client(
        &self,
        node: &NodeRuntime,
        name: &str,
        key_seed: u8,
    ) -> (String, SigningKey) {
        let key = SigningKey::from_slice(&[key_seed; 32]).expect("signing key");
        let client_id = pair_browser(node, &key, name).await;
        (client_id, key)
    }

    async fn install_profile(
        &self,
        node: &NodeRuntime,
        name: &str,
        wire_version: u8,
        key_seed: u8,
    ) -> (String, SigningKey, SourceLaunchSelection) {
        let pool = node
            .storage
            .as_ref()
            .expect("storage")
            .pool_for_test()
            .clone();
        sqlx::query("INSERT OR IGNORE INTO product_sources VALUES(?,?)")
            .bind(self.source_id.encode())
            .bind(name)
            .execute(&pool)
            .await
            .expect("insert source");
        sqlx::query("INSERT OR IGNORE INTO workspaces VALUES(?,?)")
            .bind(self.workspace_id.encode())
            .bind(&self.workspace_path)
            .execute(&pool)
            .await
            .expect("insert workspace");

        let (client_id, key) = self.pair_client(node, "NSI Client", key_seed).await;
        let selection = self
            .add_harness_profile(node, &key, &client_id, name, wire_version)
            .await;
        (client_id, key, selection)
    }

    async fn add_harness_profile(
        &self,
        node: &NodeRuntime,
        key: &SigningKey,
        client_id: &str,
        harness_name: &str,
        wire_version: u8,
    ) -> SourceLaunchSelection {
        let observed = node
            .management
            .as_ref()
            .expect("management")
            .observe_next_document_socket_for_test()
            .expect("observe socket");
        let mut ctrl_keep = authenticate_socket(
            valid_management_socket(&self.area, node.listen_addr()).await,
            key,
            client_id,
            node_public_key(node),
        )
        .await;
        let endpoint = observed.await.expect("endpoint");
        let endpoint_client = endpoint.client();
        let actor = endpoint_client.context.actor();
        let raw_profile = format!(
            r#"{{"format":1,"launch":{{"executable_utf16le_base64":"{}","arguments_utf16le_base64":["{}"],"environment":[{{"name_utf16le_base64":"{}","value_utf16le_base64":"{}"}},{{"name_utf16le_base64":"{}","value_utf16le_base64":"{}"}}]}},"recipes":[{{"wire":{wire_version},"mcp_servers":[],"additional_directories":[],"extra":{{}}}}]}}"#,
            utf16le_b64(&self.node_exe.to_string_lossy()),
            utf16le_b64(&self.script_path.to_string_lossy()),
            utf16le_b64("ACP_PEER_CONFIG_FILE"),
            utf16le_b64(&self.cfg_path.to_string_lossy()),
            utf16le_b64("ACP_PEER_LOG_FILE"),
            utf16le_b64(&self.log_path.to_string_lossy()),
        );
        let parsed = crate::adapters::acp::node_configuration_profile::parse_profile(
            raw_profile.into_bytes(),
        )
        .expect("parse profile");
        let draft = CatalogDraft::install_harness(
            format!("NSI Harness {harness_name}"),
            SourceSelection::Existing(self.source_id),
            parsed,
        )
        .expect("install harness draft");
        let services = node.session_services.as_ref().expect("session services");
        let reg = services
            .catalog
            .register(actor, draft, &nsi_deadline())
            .await
            .expect("catalog register");
        let applied = services
            .catalog
            .apply(actor, reg, &nsi_deadline())
            .await
            .expect("catalog apply");
        let (harness, profile) = match applied.fact().result().expect("catalog result") {
            CatalogResult::Harness {
                harness, profile, ..
            } => (*harness, *profile),
            other => panic!("unexpected catalog result: {other:?}"),
        };
        let _ = ctrl_keep.close(None).await;
        SourceLaunchSelection {
            source: self.source_id,
            harness,
            profile,
            workspace: self.workspace_id,
            launch_path: self.workspace_path.clone(),
        }
    }
}

fn nsi_selection_json(sel: &SourceLaunchSelection) -> serde_json::Value {
    serde_json::json!({
        "sourceId": sel.source.encode(),
        "harnessId": sel.harness.encode(),
        "profileId": sel.profile.id().encode(),
        "profileRevision": sel.profile.revision().to_string(),
        "workspaceId": sel.workspace.encode(),
        "launchPath": sel.launch_path,
    })
}

async fn send_cmd(
    socket: &mut ManagementSocket,
    action: &str,
    payload: serde_json::Value,
) -> serde_json::Value {
    let seq = NEXT_NSI_REQ.fetch_add(1, Ordering::Relaxed);
    let request_id = Id128::new(u128::from(seq).to_be_bytes());
    let request_id_str = request_id.to_base64url();
    send_json(
        socket,
        &serde_json::json!({
            "v": 1,
            "type": "command",
            "requestId": request_id_str,
            "action": action,
            "payload": payload,
        }),
    )
    .await;
    timeout(Duration::from_secs(30), async {
        loop {
            match socket.next().await.expect("ws frame").expect("ws ok") {
                Message::Text(text) => {
                    let value: serde_json::Value =
                        serde_json::from_str(text.as_str()).expect("json frame");
                    if value.get("requestId").and_then(|v| v.as_str())
                        == Some(request_id_str.as_str())
                    {
                        return value;
                    }
                }
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) | Message::Binary(_) => {}
                Message::Close(frame) => panic!("unexpected close waiting for {action}: {frame:?}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for response to {action}"))
}

async fn count_active_capacity(node: &NodeRuntime, source_id: EntityId, native_id: &str) -> i64 {
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_session_capacity WHERE source_id=? AND native_id=? AND released=0",
    )
    .bind(source_id.encode())
    .bind(native_id)
    .fetch_one(pool)
    .await
    .expect("count active capacity")
}

async fn count_total_active_capacity(node: &NodeRuntime) -> i64 {
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    sqlx::query_scalar("SELECT COUNT(*) FROM node_session_capacity WHERE released=0")
        .fetch_one(pool)
        .await
        .expect("count total active capacity")
}

async fn count_imported_roots(node: &NodeRuntime, source_id: EntityId, native_id: &str) -> i64 {
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_imported_native_roots WHERE source_id=? AND native_id=?",
    )
    .bind(source_id.encode())
    .bind(native_id)
    .fetch_one(pool)
    .await
    .expect("count imported roots")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_004_explicit_import_v2_replay_resync_and_non_hijack_control() {
    let fx = ImportWssFixture::new(10);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "capabilityMode": "replay_capable",
        "occupancyDetection": true,
        "replayTexts": ["secret-external-replay-marker"]
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI V2 Source", 2, 71).await;
    let (client_b, key_b) = fx.pair_client(&node, "NSI Client B", 72).await;

    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;
    let mut sock_b = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_b,
        &client_b,
        node_public_key(&node),
    )
    .await;

    let res_a = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-v2-session-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(
        res_a["ok"], true,
        "expected session.import ok, got: {res_a}"
    );
    assert_eq!(res_a["result"]["loadState"], "loaded_replayable");
    assert_eq!(res_a["result"]["syncOutcome"], "snapshot_resynced");
    assert_eq!(res_a["result"]["historyGap"], false);
    assert_eq!(
        res_a["result"]["concurrencyAdvisory"],
        "occupancy_detection_available"
    );
    assert_eq!(res_a["result"]["singleflightJoined"], false);
    assert_eq!(res_a["result"]["isChild"], false);
    assert_eq!(res_a["result"]["control"]["controllerClientId"], client_a);
    assert_eq!(res_a["result"]["control"]["controlEpoch"], "1");
    let target_a = res_a["result"]["targetId"]
        .as_str()
        .expect("targetId")
        .to_owned();

    assert_eq!(
        count_imported_roots(&node, sel.source, "ext-v2-session-1").await,
        1
    );

    // Client B imports same session with takeControl=true -> must NOT hijack A's control
    let res_b = send_cmd(
        &mut sock_b,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-v2-session-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(res_b["ok"], true, "second import ok: {res_b}");
    assert_eq!(res_b["result"]["targetId"], target_a);
    assert_eq!(res_b["result"]["control"]["controllerClientId"], client_a);
    assert_eq!(res_b["result"]["control"]["controlEpoch"], "1");

    // Verify metadata-only security audit with zero replay/prompt plaintext
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    let audits: Vec<String> =
        sqlx::query_scalar("SELECT outcome FROM security_audit WHERE action='session.import'")
            .fetch_all(pool)
            .await
            .expect("fetch audit rows");
    assert!(!audits.is_empty(), "expected session.import audit rows");
    for row in &audits {
        assert!(
            !row.contains("secret-external-replay-marker"),
            "audit row leaked transcript text: {row}"
        );
    }

    // Verify imported transcript is readable via history.page
    let page = send_cmd(
        &mut sock_a,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_a },
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(page["ok"], true, "expected history.page ok: {page}");
    assert!(
        page["result"]["page"]["totalTurns"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
            >= 1,
        "expected imported turns in history.page: {page}"
    );
    let _ = send_cmd(
        &mut sock_a,
        "view.close",
        serde_json::json!({ "streamId": page["result"]["streamId"] }),
    )
    .await;

    let _ = sock_a.close(None).await;
    let _ = sock_b.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_005_manual_native_id_import_without_list_capability() {
    let fx = ImportWssFixture::new(14);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "capabilityMode": "replay_capable",
        "disableList": true,
        "occupancyDetection": true,
        "rejectSessionIds": ["ext-unknown-v1"],
        "replayTexts": ["v1-no-list-line"]
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI V1 NoList", 1, 73).await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;

    let ok_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-manual-v1",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(ok_res["ok"], true, "manual import ok: {ok_res}");
    assert_eq!(ok_res["result"]["loadState"], "loaded_replayable");
    assert_eq!(ok_res["result"]["syncOutcome"], "snapshot_resynced");

    // Non-existent native ID rejected by peer must fail cleanly with zero leaked capacity/root
    let err_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-unknown-v1",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(err_res["ok"], false, "unknown ID must fail: {err_res}");
    assert_eq!(err_res["error"]["code"], "protocol_failure");
    assert_eq!(
        count_active_capacity(&node, sel.source, "ext-unknown-v1").await,
        0
    );
    assert_eq!(
        count_imported_roots(&node, sel.source, "ext-unknown-v1").await,
        0
    );

    let _ = sock_a.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_006_v1_load_session_without_resume_capability() {
    let fx = ImportWssFixture::new(18);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "capabilityMode": "v1_load_only",
        "occupancyDetection": true,
        "replayTexts": ["v1-load-only-history"]
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI V1 LoadOnly", 1, 74).await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;

    let res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-v1-load-only",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(res["ok"], true, "V1 loadSession import ok: {res}");
    assert_eq!(res["result"]["loadState"], "loaded_replayable");
    assert_eq!(res["result"]["syncOutcome"], "snapshot_resynced");

    let logs = fx.read_peer_logs();
    assert!(
        logs.iter().any(|e| e["method"] == "session/load"),
        "expected session/load call in peer logs: {logs:?}"
    );
    assert!(
        !logs.iter().any(|e| e["method"] == "session/resume"),
        "unexpected session/resume when resume unsupported: {logs:?}"
    );

    let _ = sock_a.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_007_resume_only_import_preserves_cache_and_marks_gap() {
    use crate::adapters::acp::{RawMessage, Version};
    use crate::transcript_cache::CapabilityProfile;

    let fx = ImportWssFixture::new(22);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "capabilityMode": "resume_only",
        "occupancyDetection": true
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI V1 ResumeOnly", 1, 75).await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;

    // 1. No existing cache -> CacheUninitialized + historyGap = true
    let uncached = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-resume-nocache",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(uncached["ok"], true, "resume_only uncached ok: {uncached}");
    assert_eq!(uncached["result"]["loadState"], "loaded_resume_only");
    assert_eq!(uncached["result"]["syncOutcome"], "cache_uninitialized");
    assert_eq!(uncached["result"]["historyGap"], true);

    // 2. Seed pre-existing cached snapshot -> SnapshotPreservedWithGap + snapshot preserved intact
    let cached_key = NativeSessionKey::from_config(Some(sel.source), "ext-resume-cached").unwrap();
    let frame = RawMessage::parse(
        serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "ext-resume-cached",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": "cached-msg-1",
                    "content": { "type": "text", "text": "preserved-local-cache-line" }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let store = node
        .session_services
        .as_ref()
        .expect("services")
        .transcript_cache
        .store();
    store
        .replace_with_replay(
            &cached_key,
            Version::V1,
            CapabilityProfile::ReplayCapable,
            vec![(frame, 1)],
        )
        .await
        .expect("seed snapshot");

    let cached_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-resume-cached",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(
        cached_res["ok"], true,
        "resume_only cached ok: {cached_res}"
    );
    assert_eq!(cached_res["result"]["loadState"], "loaded_resume_only");
    assert_eq!(
        cached_res["result"]["syncOutcome"],
        "snapshot_preserved_with_gap"
    );
    assert_eq!(cached_res["result"]["historyGap"], true);

    let snap = store
        .load_snapshot(&cached_key)
        .await
        .expect("load snapshot")
        .expect("snapshot preserved");
    assert_eq!(snap.frames().len(), 1);

    let _ = sock_a.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_008_pure_memory_precheck_zero_slot_rejection() {
    let fx = ImportWssFixture::new(26);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "capabilityMode": "pure_memory",
        "occupancyDetection": false
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI PureMemory", 1, 76).await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;

    let err_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-pure-mem-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(err_res["ok"], false, "pure_memory must fail: {err_res}");
    assert_eq!(err_res["error"]["code"], "pure_memory_unimportable");

    assert_eq!(count_total_active_capacity(&node).await, 0);
    assert_eq!(
        count_imported_roots(&node, sel.source, "ext-pure-mem-1").await,
        0
    );
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    let targets: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM product_targets WHERE source_id=? AND native_id='ext-pure-mem-1'",
    )
    .bind(sel.source.encode())
    .fetch_one(pool)
    .await
    .expect("count targets");
    assert_eq!(targets, 0, "pure_memory must create 0 product_targets rows");

    let logs = fx.read_peer_logs();
    assert!(
        !logs
            .iter()
            .any(|e| e["method"] == "session/resume" || e["method"] == "session/load"),
        "Phase 1 pure_memory check must not issue resume/load: {logs:?}"
    );

    let _ = sock_a.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_009_singleflight_multi_profile_reuse_and_mismatch_rejection() {
    let fx = ImportWssFixture::new(30);
    let barrier_entered = fx.area.directory.join("sf-entered");
    let barrier_release = fx.area.directory.join("sf-release");
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "capabilityMode": "replay_capable",
        "occupancyDetection": true,
        "loadBarrierEnteredFile": barrier_entered,
        "loadBarrierReleaseFile": barrier_release,
        "replayTexts": ["singleflight-turn-1"]
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel_p1) = fx.install_profile(&node, "NSI P1", 2, 77).await;
    let (client_b, key_b) = fx.pair_client(&node, "NSI Client B", 78).await;
    let sel_p2 = fx
        .add_harness_profile(&node, &key_a, &client_a, "NSI P2", 2)
        .await;

    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;
    let mut sock_b = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_b,
        &client_b,
        node_public_key(&node),
    )
    .await;

    let payload_a = serde_json::json!({
        "selection": nsi_selection_json(&sel_p1),
        "nativeSessionId": "ext-sf-1",
        "takeControl": true,
    });
    let payload_b = serde_json::json!({
        "selection": nsi_selection_json(&sel_p1),
        "nativeSessionId": "ext-sf-1",
        "takeControl": true,
    });

    let task_a = tokio::spawn(async move {
        let r = send_cmd(&mut sock_a, "session.import", payload_a).await;
        (r, sock_a)
    });
    timeout(Duration::from_secs(10), async {
        while !barrier_entered.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("leader entered session/resume barrier");

    let task_b = tokio::spawn(async move {
        let r = send_cmd(&mut sock_b, "session.import", payload_b).await;
        (r, sock_b)
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    std::fs::write(&barrier_release, "go").expect("release barrier");

    let (res_a, mut sock_a) = task_a.await.expect("join a");
    let (res_b, mut sock_b) = task_b.await.expect("join b");
    assert_eq!(res_a["ok"], true, "leader ok: {res_a}");
    assert_eq!(res_b["ok"], true, "follower ok: {res_b}");
    assert_eq!(res_a["result"]["targetId"], res_b["result"]["targetId"]);
    assert_eq!(res_a["result"]["singleflightJoined"], false);
    assert_eq!(res_b["result"]["singleflightJoined"], true);
    assert_eq!(
        count_active_capacity(&node, sel_p1.source, "ext-sf-1").await,
        1
    );

    let logs = fx.read_peer_logs();
    let initial_resumes = logs
        .iter()
        .filter(|e| {
            e["method"] == "session/resume"
                && e["params"]["sessionId"] == "ext-sf-1"
                && e["params"].get("replayFrom").is_none()
        })
        .count();
    assert_eq!(
        initial_resumes, 1,
        "singleflight must issue 1 resume: {logs:?}"
    );

    // Multi-profile P2 reuses exact same target_id & 1 capacity slot
    let res_p2 = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_p2),
            "nativeSessionId": "ext-sf-1",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(res_p2["ok"], true, "P2 reuse ok: {res_p2}");
    assert_eq!(res_p2["result"]["targetId"], res_a["result"]["targetId"]);
    assert_eq!(
        count_active_capacity(&node, sel_p1.source, "ext-sf-1").await,
        1
    );

    // Invalid harness/profile selection -> invalid_selection
    let bad_harness = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": {
                "sourceId": sel_p1.source.encode(),
                "harnessId": nsi_id(200).encode(),
                "profileId": sel_p1.profile.id().encode(),
                "profileRevision": sel_p1.profile.revision().to_string(),
                "workspaceId": sel_p1.workspace.encode(),
                "launchPath": sel_p1.launch_path,
            },
            "nativeSessionId": "ext-sf-1",
        }),
    )
    .await;
    assert_eq!(bad_harness["ok"], false);
    assert_eq!(bad_harness["error"]["code"], "invalid_selection");

    // Wrong workspace on same target -> insert another valid workspace and install second profile targeting it?
    // Wait: a profile validates workspace registered in workspaces table. Register ws_other + launch_path:
    let ws2_dir = fx.area.directory.join("workspace2");
    std::fs::create_dir_all(&ws2_dir).expect("create ws2");
    let ws2_path = std::fs::canonicalize(&ws2_dir)
        .expect("canonical ws2")
        .to_string_lossy()
        .into_owned();
    let ws2_id = nsi_id(35);
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    sqlx::query("INSERT INTO workspaces VALUES(?,?)")
        .bind(ws2_id.encode())
        .bind(&ws2_path)
        .execute(pool)
        .await
        .expect("insert ws2");
    let mismatch_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": {
                "sourceId": sel_p1.source.encode(),
                "harnessId": sel_p1.harness.encode(),
                "profileId": sel_p1.profile.id().encode(),
                "profileRevision": sel_p1.profile.revision().to_string(),
                "workspaceId": ws2_id.encode(),
                "launchPath": ws2_path,
            },
            "nativeSessionId": "ext-sf-1",
        }),
    )
    .await;
    assert_eq!(
        mismatch_res["ok"], false,
        "workspace mismatch: {mismatch_res}"
    );
    assert_eq!(mismatch_res["error"]["code"], "request_conflict");

    let _ = sock_a.close(None).await;
    let _ = sock_b.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_010_child_session_verification_and_zero_slot_inheritance() {
    let fx = ImportWssFixture::new(40);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "capabilityMode": "replay_capable",
        "occupancyDetection": true,
        "replayChildId": "worker-1",
        "replayTexts": ["tree-root-turn-1"]
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI Tree", 2, 79).await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;

    // First import root so we have an active verified instance + root in DB
    let root_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-tree-root",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(root_res["ok"], true, "root import ok: {root_res}");
    let root_target_id = root_res["result"]["targetId"]
        .as_str()
        .expect("root targetId")
        .to_owned();
    let root_epoch = root_res["result"]["control"]["controlEpoch"]
        .as_str()
        .expect("root epoch")
        .to_owned();

    // Seed an orphan child edge ("ext-orphan-root" -> "ext-orphan-child") where "ext-orphan-root"
    // has never been created or imported -> must fail with session_tree_unverified + 0 slots
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    let inst_row = sqlx::query(
        "SELECT instance_id, runtime_epoch, connection_epoch FROM node_native_source_instances WHERE source_id=? AND lifecycle != 'closed' ORDER BY created_at_ms DESC LIMIT 1",
    )
    .bind(sel.source.encode())
    .fetch_one(pool)
    .await
    .expect("instance row");
    let inst_id: String = inst_row.get("instance_id");
    let rt_epoch: String = inst_row.get("runtime_epoch");
    let conn_epoch: String = inst_row.get("connection_epoch");
    sqlx::query(
        "INSERT INTO node_session_parents(source_id,child_native_id,parent_native_id,observed_instance,runtime_epoch,connection_epoch,sequence,receipt,fingerprint,observed_at_ms) VALUES(?,?,?,?,?,?,X'0000000000000001',X'0000000000000001',randomblob(32),1)",
    )
    .bind(sel.source.encode())
    .bind("ext-orphan-child")
    .bind("ext-orphan-root")
    .bind(&inst_id)
    .bind(&rt_epoch)
    .bind(&conn_epoch)
    .execute(pool)
    .await
    .expect("insert orphan parent edge");

    let orphan_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-orphan-child",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(
        orphan_res["ok"], false,
        "orphan child must fail: {orphan_res}"
    );
    assert_eq!(orphan_res["error"]["code"], "session_tree_unverified");

    // Verified child emitted by ACP peer during root import must succeed with 0 extra capacity slots
    let child_sid = subagent_sid("ext-tree-root", "worker-1");
    let child_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": child_sid,
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(
        child_res["ok"], true,
        "verified child import ok: {child_res}"
    );
    assert_eq!(child_res["result"]["isChild"], true);
    assert_eq!(child_res["result"]["rootTargetId"], root_target_id);
    assert_eq!(child_res["result"]["parentTargetId"], root_target_id);
    assert_eq!(child_res["result"]["control"]["controlEpoch"], root_epoch);
    assert_eq!(count_total_active_capacity(&node).await, 1);

    let _ = sock_a.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_011_external_occupation_cleanup_retry_and_no_occupancy_advisory() {
    let fx = ImportWssFixture::new(50);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "capabilityMode": "replay_capable",
        "occupancyDetection": true,
        "occupiedError": true,
        "occupiedCode": -32042,
        "occupiedData": { "reason": "session_occupied" }
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node ready");
    let (client_a, key_a, sel) = fx.install_profile(&node, "NSI Occupied", 2, 80).await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;

    let occ_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-occ-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(
        occ_res["ok"], false,
        "expected external occupation error: {occ_res}"
    );
    assert_eq!(occ_res["error"]["code"], "external_session_occupied");

    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    let live_bindings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_native_resource_bindings WHERE lifecycle!='released'",
    )
    .fetch_one(pool)
    .await
    .expect("count live bindings");
    assert_eq!(live_bindings, 0, "NB5 must release unloaded binding");
    assert_eq!(
        count_active_capacity(&node, sel.source, "ext-occ-1").await,
        0
    );
    assert_eq!(
        count_imported_roots(&node, sel.source, "ext-occ-1").await,
        0
    );

    // Clear external occupation -> retry must succeed cleanly
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "capabilityMode": "replay_capable",
        "occupancyDetection": true,
        "occupiedError": false,
        "replayTexts": ["recovered-after-occupation"]
    }));
    let retry_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel),
            "nativeSessionId": "ext-occ-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(
        retry_res["ok"], true,
        "retry after occupation cleared ok: {retry_res}"
    );
    assert_eq!(
        retry_res["result"]["concurrencyAdvisory"],
        "occupancy_detection_available"
    );

    // Also verify no_occupancy_detection advisory on second fixture without occupancyDetection
    let fx2 = ImportWssFixture::new(54);
    fx2.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "capabilityMode": "replay_capable",
        "occupancyDetection": false,
        "replayTexts": ["no-occ-line"]
    }));
    let node2 = NodeRuntime::start(
        fx2.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node2 ready");
    let (c2, k2, sel2) = fx2.install_profile(&node2, "NSI NoOcc", 1, 81).await;
    let mut sock2 = authenticate_socket(
        valid_management_socket(&fx2.area, node2.listen_addr()).await,
        &k2,
        &c2,
        node_public_key(&node2),
    )
    .await;
    let no_occ_res = send_cmd(
        &mut sock2,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel2),
            "nativeSessionId": "ext-no-occ-1",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(no_occ_res["ok"], true);
    assert_eq!(
        no_occ_res["result"]["concurrencyAdvisory"],
        "no_occupancy_detection"
    );

    let _ = sock2.close(None).await;
    node2.shutdown(None).await.expect("node2 shutdown");
    let _ = sock_a.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsi_012_phase2_rollback_close_unsupported_and_fail_closed() {
    // A: capabilities.close == true -> Phase 2 FailReplaySync rolls back via session/close + releases capacity/root, then retry succeeds
    let fx_a = ImportWssFixture::new(60);
    fx_a.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "capabilityMode": "replay_capable",
        "occupancyDetection": true
    }));
    let node_a = NodeRuntime::start(
        fx_a.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node_a ready");
    let (ca, ka, sel_a) = fx_a
        .install_profile(&node_a, "NSI Rollback Close", 2, 82)
        .await;
    let mut sock_a = authenticate_socket(
        valid_management_socket(&fx_a.area, node_a.listen_addr()).await,
        &ka,
        &ca,
        node_public_key(&node_a),
    )
    .await;

    node_a
        .session_services
        .as_ref()
        .expect("services")
        .import_session
        .arm_test_fault(ImportTestFault::FailReplaySync);
    let rb_res = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_a),
            "nativeSessionId": "ext-rb-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(rb_res["ok"], false, "rollback error expected: {rb_res}");
    assert_eq!(rb_res["error"]["code"], "protocol_failure");
    assert_eq!(
        count_active_capacity(&node_a, sel_a.source, "ext-rb-1").await,
        0
    );
    assert_eq!(
        count_imported_roots(&node_a, sel_a.source, "ext-rb-1").await,
        0
    );
    assert!(
        fx_a.read_peer_logs()
            .iter()
            .any(|e| e["method"] == "session/close"),
        "expected session/close on rollback"
    );

    // Retry must succeed cleanly
    let retry_a = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_a),
            "nativeSessionId": "ext-rb-1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(retry_a["ok"], true, "retry after rollback ok: {retry_a}");

    // D: FailReplaySync + FailRollback -> fail-closed import_cleanup_unconfirmed
    let svc_a = &node_a
        .session_services
        .as_ref()
        .expect("services")
        .import_session;
    svc_a.arm_test_fault(ImportTestFault::FailReplaySync);
    svc_a.arm_test_fault(ImportTestFault::FailRollback);
    let fail_closed = send_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_a),
            "nativeSessionId": "ext-rb-fail-closed",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(fail_closed["ok"], false);
    assert_eq!(fail_closed["error"]["code"], "import_cleanup_unconfirmed");
    let _ = sock_a.close(None).await;
    node_a.shutdown(None).await.expect("node_a shutdown");

    // B: V1 !capabilities.close solo source -> tears down solo source, releases capacity + deletes tentative root
    let fx_b = ImportWssFixture::new(64);
    fx_b.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "capabilityMode": "replay_capable",
        "disableClose": true
    }));
    let node_b = NodeRuntime::start(
        fx_b.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node_b ready");
    let (cb, kb, sel_b) = fx_b.install_profile(&node_b, "NSI V1 Solo", 1, 83).await;
    let mut sock_b = authenticate_socket(
        valid_management_socket(&fx_b.area, node_b.listen_addr()).await,
        &kb,
        &cb,
        node_public_key(&node_b),
    )
    .await;
    node_b
        .session_services
        .as_ref()
        .expect("services")
        .import_session
        .arm_test_fault(ImportTestFault::FailReplaySync);
    let solo_rb = send_cmd(
        &mut sock_b,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_b),
            "nativeSessionId": "ext-v1-solo-fail",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(
        solo_rb["ok"], false,
        "solo !close rollback error: {solo_rb}"
    );
    assert_eq!(solo_rb["error"]["code"], "protocol_failure");
    assert_eq!(
        count_active_capacity(&node_b, sel_b.source, "ext-v1-solo-fail").await,
        0
    );
    assert_eq!(
        count_imported_roots(&node_b, sel_b.source, "ext-v1-solo-fail").await,
        0
    );

    // C: V1 !capabilities.close shared source -> import S1 cleanly, then S2 fails Phase 2 -> must NOT tear down S1
    let s1_ok = send_cmd(
        &mut sock_b,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_b),
            "nativeSessionId": "ext-v1-shared-s1",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(s1_ok["ok"], true, "shared S1 healthy ok: {s1_ok}");
    let s1_target = s1_ok["result"]["targetId"].as_str().unwrap().to_owned();

    node_b
        .session_services
        .as_ref()
        .expect("services")
        .import_session
        .arm_test_fault(ImportTestFault::FailReplaySync);
    let s2_fail = send_cmd(
        &mut sock_b,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_b),
            "nativeSessionId": "ext-v1-shared-s2",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(s2_fail["ok"], false);
    assert_eq!(s2_fail["error"]["code"], "import_cleanup_unconfirmed");

    // Pre-existing healthy S1 remains usable and alive
    let s1_recheck = send_cmd(
        &mut sock_b,
        "session.import",
        serde_json::json!({
            "selection": nsi_selection_json(&sel_b),
            "nativeSessionId": "ext-v1-shared-s1",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(s1_recheck["ok"], true, "S1 must stay alive: {s1_recheck}");
    assert_eq!(s1_recheck["result"]["targetId"], s1_target);
    assert_eq!(
        count_active_capacity(&node_b, sel_b.source, "ext-v1-shared-s1").await,
        1
    );

    let _ = sock_b.close(None).await;
    node_b.shutdown(None).await.expect("node_b shutdown");
}
