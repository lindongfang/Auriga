//! Windows real-node HTTPS/WSS acceptance tests for `deliver-session-data-lifecycle`
//! covering `SDL-004`..`SDL-013`.
#![expect(
    clippy::too_many_lines,
    reason = "End-to-end lifecycle scenarios assert full WSS/SQLite/WAL state invariants sequentially"
)]

use super::*;
use crate::application::shared_views::wire::TransferHeader;
use crate::domain::EntityId;
use crate::domain::native_catalog::{CatalogDraft, CatalogResult, SourceSelection};
use crate::domain::source_sessions::SourceLaunchSelection;
use crate::session_storage::data_lifecycle::LifecycleFaultPoint;
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SDL_REQ: AtomicU64 = AtomicU64::new(90_000);

const fn sdl_id(seed: u8, tail: u8) -> EntityId {
    EntityId::from_bytes([0xD0, seed, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, tail])
}

fn sdl_deadline() -> crate::application::request_registry::RegistryDeadline {
    crate::application::request_registry::RegistryDeadline::new(
        tokio::time::Instant::now() + Duration::from_secs(30),
    )
}

fn next_sdl_req_id() -> String {
    let seq = NEXT_SDL_REQ.fetch_add(1, Ordering::Relaxed);
    Id128::new(u128::from(seq).to_be_bytes()).to_base64url()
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

fn encode_acpi_upload(upload_id: Id128, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(32 + payload.len());
    frame.extend_from_slice(b"ACPI");
    frame.push(1);
    frame.push(1);
    frame.push(0);
    frame.push(0);
    frame.extend_from_slice(upload_id.as_bytes());
    frame.extend_from_slice(&0_u64.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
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

fn write_sdl_acp_peer(dir: &std::path::Path) -> PathBuf {
    let script = dir.join("sdl-acp-peer.mjs");
    let source = r#"
import fs from "node:fs";
import readline from "node:readline";

const cfgPath = process.env.ACP_PEER_CONFIG_FILE;
const logPath = process.env.ACP_PEER_LOG_FILE;
let createdSeq = 0;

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
    const deleteMode = cfg.deleteMode ?? "verified_fixed_scope";
    const includeClose = cfg.disableClose !== true;
    const includeList = cfg.disableList !== true;
    if (version === 2) {
      const session = {};
      if (includeList) session.list = {};
      if (includeClose) session.close = {};
      session.resume = { replayFrom: true };
      if (deleteMode === "unverified") session.delete = {};
      if (deleteMode === "verified_fixed_scope") {
        session.delete = { scopeGuard: true, fixedScope: true };
      }
      const capabilities = { session };
      if (cfg.occupancyDetection !== false) {
        capabilities.occupancyDetection = true;
      }
      send({
        id,
        result: {
          protocolVersion: 2,
          info: { name: "sdl-acp-peer", version: "2.0.0" },
          capabilities,
        },
      });
      return;
    }
    const sessionCapabilities = {};
    if (includeList) sessionCapabilities.list = {};
    if (includeClose) sessionCapabilities.close = {};
    sessionCapabilities.resume = {};
    if (deleteMode === "unverified") sessionCapabilities.delete = {};
    if (deleteMode === "verified_fixed_scope") {
      sessionCapabilities.delete = { scopeGuard: true, fixedScope: true };
    }
    const agentCapabilities = {
      loadSession: true,
      sessionCapabilities,
      occupancyDetection: cfg.occupancyDetection !== false,
    };
    send({
      id,
      result: {
        protocolVersion: 1,
        agentInfo: { name: "sdl-acp-peer", version: "1.0.0" },
        agentCapabilities,
      },
    });
    return;
  }

  if (method === "session/list") {
    const sessions = Array.isArray(cfg.listedSessions)
      ? cfg.listedSessions
      : [];
    send({ id, result: { sessions } });
    return;
  }

  if (method === "session/new") {
    createdSeq += 1;
    const sid = String(cfg.fixedNewSessionId ?? `sdl-session-${createdSeq}`);
    const latest = readCfg();
    const childBare = latest.childOnNew ?? null;
    if (childBare) {
      const childId = subagentSid(sid, childBare);
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "subagent_update",
            sessionId: childId,
            title: "Child Agent",
            description: "worker",
            state: { state: "idle", background: [] },
          },
        },
      });
    }
    send({
      method: "session/update",
      params: {
        sessionId: sid,
        update: { sessionUpdate: "state_update", state: "idle" },
      },
    });
    send({ id, result: { sessionId: sid } });
    return;
  }

  if (method === "session/resume" || method === "session/load") {
    if (Array.isArray(cfg.deletedSessionIds) && cfg.deletedSessionIds.includes(params.sessionId)) {
      send({
        id,
        error: {
          code: -32004,
          message: `session deleted ${params.sessionId}`,
          data: { notFound: true },
        },
      });
      return;
    }
    if (Array.isArray(cfg.rejectSessionIds) && cfg.rejectSessionIds.includes(params.sessionId)) {
      send({
        id,
        error: {
          code: -32001,
          message: `session temporarily unreachable ${params.sessionId}`,
        },
      });
      return;
    }
    const texts = Array.isArray(cfg.replayTexts) ? cfg.replayTexts : ["sdl-replay-turn-1"];
    const children = Array.isArray(cfg.replayChildren) ? cfg.replayChildren : [];
    if (!params?.replayFrom) {
      for (const bare of children) {
        const cid = subagentSid(params.sessionId, bare);
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "subagent_update",
              sessionId: cid,
              title: `Child ${bare}`,
              description: "child",
              state: { state: "idle", background: [] },
            },
          },
        });
      }
    }
    if (method === "session/load" || params?.replayFrom) {
      for (let i = 0; i < texts.length; i++) {
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: `u-${i}`,
              content: { type: "text", text: `q-${texts[i]}` },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: `a-${i}`,
              content: { type: "text", text: texts[i] },
            },
          },
        });
      }
      for (const bare of children) {
        const cid = subagentSid(params.sessionId, bare);
        send({
          method: "session/update",
          params: {
            sessionId: params.sessionId,
            update: {
              sessionUpdate: "subagent_update",
              sessionId: cid,
              title: `Child ${bare}`,
              description: "child",
              state: { state: "idle", background: [] },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: cid,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: `cu-${bare}`,
              content: { type: "text", text: `q-${texts[0]}-child-${bare}` },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: cid,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: `ca-${bare}`,
              content: { type: "text", text: `${texts[0]}-child-${bare}` },
            },
          },
        });
      }
      send({
        method: "session/update",
        params: {
          sessionId: params.sessionId,
          update: { sessionUpdate: "replay_complete" },
        },
      });
    }
    send({
      method: "session/update",
      params: {
        sessionId: params.sessionId,
        update: { sessionUpdate: "state_update", state: "idle" },
      },
    });
    send({ id, result: { sessionId: params.sessionId } });
    return;
  }

  if (method === "session/prompt") {
    if (cfg.emitApprovalOnPrompt) {
      send({
        id: Number(cfg.approvalRpcId ?? 7701),
        method: "session/request_permission",
        params: {
          sessionId: params.sessionId,
          toolCall: { toolCallId: "tc-sdl-1", title: "Confirm edit", kind: "edit" },
          options: [
            { optionId: "allow_once", name: "Allow once", kind: "allow_once" },
            { optionId: "reject_once", name: "Reject once", kind: "reject_once" },
          ],
        },
      });
    }
    if (cfg.promptHoldFile) {
      while (fs.existsSync(cfg.promptHoldFile)) {
        await new Promise((r) => setTimeout(r, 20));
      }
    }
    const promptText = params?.prompt?.[0]?.text ?? "prompt";
    send({
      method: "session/update",
      params: {
        sessionId: params.sessionId,
        update: {
          sessionUpdate: "agent_message_chunk",
          messageId: "reply-1",
          content: { type: "text", text: `reply:${promptText}` },
        },
      },
    });
    send({
      method: "session/update",
      params: {
        sessionId: params.sessionId,
        update: { sessionUpdate: "state_update", state: "idle" },
      },
    });
    send({ id, result: { stopReason: "end_turn" } });
    return;
  }

  if (method === "session/cancel") {
    send({ id, result: {} });
    return;
  }

  if (method === "session/close") {
    if (cfg.closeError) {
      send({ id, error: { code: -32000, message: "close blocked by active workload" } });
      return;
    }
    send({ id, result: {} });
    return;
  }

  if (method === "session/delete") {
    if (cfg.deleteBarrierEnteredFile) {
      fs.writeFileSync(cfg.deleteBarrierEnteredFile, "entered");
    }
    if (cfg.deleteBarrierReleaseFile) {
      while (!fs.existsSync(cfg.deleteBarrierReleaseFile)) {
        await new Promise((r) => setTimeout(r, 15));
      }
    }
    const latest = readCfg();
    const outcome = latest.deleteOutcome ?? "ok";
    if (outcome === "exit") {
      logEvent({ event: "delete_exit_disconnect", sessionId: params?.sessionId });
      process.exit(1);
    }
    if (outcome === "scope_changed") {
      send({
        id,
        error: {
          code: -32043,
          message: "delete scope changed externally",
          data: { scopeChanged: true },
        },
      });
      return;
    }
    if (outcome === "not_found") {
      send({
        id,
        error: {
          code: -32004,
          message: "already deleted externally",
          data: { notFound: true },
        },
      });
      return;
    }
    send({ id, result: { sessionId: params?.sessionId, deleted: true } });
    return;
  }

  send({ id, error: { code: -32601, message: `unknown method ${method}` } });
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  const parsed = JSON.parse(line);
  if (parsed.method) {
    void handleRequest(parsed);
  }
});
"#;
    std::fs::write(&script, source).expect("write sdl acp peer script");
    script
}

struct SdlFixture {
    area: TestArea,
    cfg_path: PathBuf,
    log_path: PathBuf,
    script_path: PathBuf,
    node_exe: PathBuf,
    workspace_path: String,
    source_id: EntityId,
    workspace_id: EntityId,
}

impl SdlFixture {
    fn new(seed: u8) -> Self {
        let area = TestArea::new();
        let ws = area.directory.join("workspace");
        std::fs::create_dir_all(&ws).expect("create workspace");
        let cfg_path = area.directory.join("peer-config.json");
        let log_path = area.directory.join("peer-log.jsonl");
        let script_path = write_sdl_acp_peer(&area.directory);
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
            source_id: sdl_id(seed, 1),
            workspace_id: sdl_id(seed, 2),
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "Convenient json! macro literal test helper"
    )]
    fn write_peer_cfg(&self, value: serde_json::Value) {
        std::fs::write(
            &self.cfg_path,
            serde_json::to_vec(&value).expect("serialize peer cfg"),
        )
        .expect("write peer cfg");
    }

    fn peer_logs(&self) -> Vec<serde_json::Value> {
        let Ok(raw) = std::fs::read_to_string(&self.log_path) else {
            return Vec::new();
        };
        raw.lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .collect()
    }

    fn count_peer_method(&self, method: &str) -> usize {
        self.peer_logs()
            .iter()
            .filter(|entry| entry.get("method").and_then(|v| v.as_str()) == Some(method))
            .count()
    }

    fn has_peer_prompt_containing(&self, needle: &str) -> bool {
        self.peer_logs().iter().any(|entry| {
            entry.get("method").and_then(|v| v.as_str()) == Some("session/prompt")
                && entry
                    .get("params")
                    .is_some_and(|params| params.to_string().contains(needle))
        })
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

        let (client_id, key) = self.pair_client(node, "SDL Primary Client", key_seed).await;
        let observed = node
            .management
            .as_ref()
            .expect("management")
            .observe_next_document_socket_for_test()
            .expect("observe socket");
        let mut ctrl_keep = authenticate_socket(
            valid_management_socket(&self.area, node.listen_addr()).await,
            &key,
            &client_id,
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
            format!("SDL Harness {name}"),
            SourceSelection::Existing(self.source_id),
            parsed,
        )
        .expect("install harness draft");
        let services = node.session_services.as_ref().expect("session services");
        let reg = services
            .catalog
            .register(actor, draft, &sdl_deadline())
            .await
            .expect("catalog register");
        let applied = services
            .catalog
            .apply(actor, reg, &sdl_deadline())
            .await
            .expect("catalog apply");
        let (harness, profile) = match applied.fact().result().expect("catalog result") {
            CatalogResult::Harness {
                harness, profile, ..
            } => (*harness, *profile),
            other => panic!("unexpected catalog result: {other:?}"),
        };
        let _ = ctrl_keep.close(None).await;
        (
            client_id,
            key,
            SourceLaunchSelection {
                source: self.source_id,
                harness,
                profile,
                workspace: self.workspace_id,
                launch_path: self.workspace_path.clone(),
            },
        )
    }

    async fn install_extra_source_profile(
        &self,
        node: &NodeRuntime,
        source_id: EntityId,
        name: &str,
        wire_version: u8,
        key: &SigningKey,
        client_id: &str,
    ) -> SourceLaunchSelection {
        let pool = node
            .storage
            .as_ref()
            .expect("storage")
            .pool_for_test()
            .clone();
        sqlx::query("INSERT OR IGNORE INTO product_sources VALUES(?,?)")
            .bind(source_id.encode())
            .bind(name)
            .execute(&pool)
            .await
            .expect("insert extra source");
        let observed = node
            .management
            .as_ref()
            .expect("mgmt")
            .observe_next_document_socket_for_test()
            .expect("obs");
        let mut keep = authenticate_socket(
            valid_management_socket(&self.area, node.listen_addr()).await,
            key,
            client_id,
            node_public_key(node),
        )
        .await;
        let endpoint = observed.await.expect("ep");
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
        let draft = CatalogDraft::install_harness(
            name.to_owned(),
            SourceSelection::Existing(source_id),
            crate::adapters::acp::node_configuration_profile::parse_profile(
                raw_profile.into_bytes(),
            )
            .expect("parse"),
        )
        .expect("draft");
        let svcs = node.session_services.as_ref().expect("svcs");
        let reg = svcs
            .catalog
            .register(actor, draft, &sdl_deadline())
            .await
            .expect("reg");
        let applied = svcs
            .catalog
            .apply(actor, reg, &sdl_deadline())
            .await
            .expect("apply");
        let (harness, profile) = match applied.fact().result().expect("res") {
            CatalogResult::Harness {
                harness, profile, ..
            } => (*harness, *profile),
            other => panic!("{other:?}"),
        };
        let _ = keep.close(None).await;
        SourceLaunchSelection {
            source: source_id,
            harness,
            profile,
            workspace: self.workspace_id,
            launch_path: self.workspace_path.clone(),
        }
    }

    async fn create_and_bind_target(
        &self,
        node: &NodeRuntime,
        sock: &mut ManagementSocket,
        key: &SigningKey,
        client_id: &str,
        selection: &SourceLaunchSelection,
    ) -> (EntityId, String) {
        let reg = sdl_cmd(
            sock,
            "source.session.register",
            serde_json::json!({
                "selection": sdl_selection_json(selection),
                "operation": { "kind": "create" },
            }),
        )
        .await;
        assert_eq!(reg["ok"], true, "source.session.register failed: {reg}");
        let exec = sdl_cmd(
            sock,
            "source.session.execute",
            serde_json::json!({ "sourceOperationId": reg["result"]["sourceOperationId"] }),
        )
        .await;
        assert_eq!(exec["ok"], true, "source.session.execute failed: {exec}");
        assert_eq!(exec["result"]["outcome"], "succeeded");
        let native_session_id = exec["result"]["response"]["nativeSessionId"]
            .as_str()
            .expect("nativeSessionId")
            .to_owned();
        let target_id = self
            .register_and_bind_target(node, key, client_id, selection, &native_session_id)
            .await;
        (target_id, native_session_id)
    }

    async fn register_and_bind_target(
        &self,
        node: &NodeRuntime,
        key: &SigningKey,
        client_id: &str,
        selection: &SourceLaunchSelection,
        native_session_id: &str,
    ) -> EntityId {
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
        let services = node.session_services.as_ref().expect("session services");

        let target = services
            .management_services()
            .register_target(
                actor,
                selection.source,
                native_session_id,
                selection.workspace,
            )
            .await
            .expect("register target");

        let observation = services
            .catalog
            .observe_workspace(
                actor,
                target.target_id,
                selection.source,
                selection.workspace,
                &sdl_deadline(),
            )
            .await
            .expect("observe workspace");
        let bind_reg = services
            .catalog
            .register(
                actor,
                observation
                    .bind(
                        selection.harness,
                        selection.profile,
                        selection.launch_path.clone(),
                    )
                    .expect("bind target draft"),
                &sdl_deadline(),
            )
            .await
            .expect("register target bind");
        services
            .catalog
            .apply(actor, bind_reg, &sdl_deadline())
            .await
            .expect("apply target bind");
        let _ = ctrl_keep.close(None).await;
        target.target_id
    }
}

fn sdl_selection_json(sel: &SourceLaunchSelection) -> serde_json::Value {
    serde_json::json!({
        "sourceId": sel.source.encode(),
        "harnessId": sel.harness.encode(),
        "profileId": sel.profile.id().encode(),
        "profileRevision": sel.profile.revision().to_string(),
        "workspaceId": sel.workspace.encode(),
        "launchPath": sel.launch_path,
    })
}

async fn sdl_cmd(
    socket: &mut ManagementSocket,
    action: &str,
    payload: serde_json::Value,
) -> serde_json::Value {
    let req_id = next_sdl_req_id();
    sdl_cmd_with_id(socket, &req_id, action, payload, None).await
}

async fn sdl_cmd_with_id(
    socket: &mut ManagementSocket,
    request_id_str: &str,
    action: &str,
    payload: serde_json::Value,
    mut events_out: Option<&mut Vec<serde_json::Value>>,
) -> serde_json::Value {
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
                    if value.get("requestId").and_then(|v| v.as_str()) == Some(request_id_str) {
                        return value;
                    }
                    if let Some(buf) = events_out.as_deref_mut() {
                        buf.push(value);
                    }
                }
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
                Message::Binary(bytes) => {
                    if let Ok((hdr, _)) = TransferHeader::decode(&bytes) {
                        let credit = TransferHeader::credit(hdr.stream(), hdr.packet())
                            .encode(&[])
                            .expect("credit");
                        socket
                            .send(Message::Binary(credit.into()))
                            .await
                            .expect("send credit");
                    }
                }
                Message::Close(frame) => {
                    panic!("unexpected close while waiting for {action}: {frame:?}");
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for response to {action}"))
}

async fn sdl_takeover(sock: &mut ManagementSocket, target_id: &str) {
    let take = sdl_cmd(
        sock,
        "session.control.takeover",
        serde_json::json!({ "targetId": target_id }),
    )
    .await;
    assert_eq!(take["ok"], true, "takeover failed: {take}");
}

async fn sdl_submit_prompt(
    sock: &mut ManagementSocket,
    target_id: &str,
    prompt_text: &str,
) -> serde_json::Value {
    let begin = sdl_cmd(
        sock,
        "input.upload.begin",
        serde_json::json!({ "targetId": target_id, "purpose": "submit" }),
    )
    .await;
    assert_eq!(begin["ok"], true, "input.upload.begin failed: {begin}");
    let upload_id_str = begin["result"]["uploadId"].as_str().expect("uploadId");
    let upload_id = Id128::parse_base64url(upload_id_str).expect("id128");
    let body_json =
        serde_json::to_vec(&serde_json::json!([{ "type": "text", "text": prompt_text }]))
            .expect("prompt json");
    socket_send_acpi(sock, upload_id, &body_json).await;

    let finish = sdl_cmd(
        sock,
        "input.upload.finish",
        serde_json::json!({
            "uploadId": upload_id_str,
            "totalBytes": body_json.len().to_string(),
        }),
    )
    .await;
    assert_eq!(finish["ok"], true, "input.upload.finish failed: {finish}");

    let body_id_str = timeout(Duration::from_secs(5), async {
        loop {
            let status = sdl_cmd(
                sock,
                "input.upload.status",
                serde_json::json!({ "uploadId": upload_id_str }),
            )
            .await;
            assert_eq!(status["ok"], true);
            if status["result"]["phase"] == "ready"
                && let Some(body) = status["result"]["bodyId"].as_str()
            {
                return body.to_owned();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("upload ready timeout");

    let reg = sdl_cmd(
        sock,
        "input.register",
        serde_json::json!({
            "targetId": target_id,
            "operation": { "kind": "submit", "bodyId": body_id_str },
        }),
    )
    .await;
    assert_eq!(reg["ok"], true, "input.register failed: {reg}");
    let reg_id = reg["result"]["registrationId"]
        .as_str()
        .expect("registrationId");

    sdl_cmd(
        sock,
        "input.consume",
        serde_json::json!({
            "targetId": target_id,
            "registrationId": reg_id,
            "bodyId": body_id_str,
        }),
    )
    .await
}

async fn socket_send_acpi(sock: &mut ManagementSocket, upload_id: Id128, payload: &[u8]) {
    sock.send(Message::Binary(
        encode_acpi_upload(upload_id, payload).into(),
    ))
    .await
    .expect("send acpi");
}

async fn wait_for_idle_queue(sock: &mut ManagementSocket, target_id: &str) {
    timeout(Duration::from_secs(15), async {
        loop {
            let queue = sdl_cmd(
                sock,
                "input.queue",
                serde_json::json!({ "targetId": target_id }),
            )
            .await;
            if queue["ok"] == true
                && queue["result"]["active"].is_null()
                && queue["result"]["processing"].is_null()
                && queue["result"]["waiting"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .expect("queue settle timeout");
}

async fn open_cache_pool(area: &TestArea) -> SqlitePool {
    let path = area.data_dir().join("transcript-cache.sqlite3");
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false);
    SqlitePool::connect_with(opts)
        .await
        .expect("connect transcript-cache.sqlite3")
}

async fn cache_session_count(area: &TestArea, native_id: &str) -> i64 {
    let pool = open_cache_pool(area).await;
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM transcript_sessions WHERE native_session_id = ?")
            .bind(native_id)
            .fetch_one(&pool)
            .await
            .expect("count cached sessions");
    pool.close().await;
    count
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_004_unsupported_and_unverified_scope_reject_without_hide_or_delete() {
    let fx = SdlFixture::new(4);
    let sentinel = fx.area.directory.join("private-native-session.jsonl");
    let sentinel_bytes = br#"{"session":"sdl-004","secret":"sentinel-intact"}"#.to_vec();
    std::fs::write(&sentinel, &sentinel_bytes).expect("write sentinel");

    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "none",
        "replayTexts": ["sdl004-unsupported-snapshot"]
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx
        .install_profile(&node, "SDL-004 Unsupported", 2, 41)
        .await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    // Group A: Unsupported native delete
    let imp_a = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl004-unsupported",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_a["ok"], true, "import A: {imp_a}");
    let target_a = imp_a["result"]["targetId"].as_str().expect("targetA");

    let prev_a = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": target_a }),
    )
    .await;
    assert_eq!(prev_a["ok"], true);
    assert_eq!(prev_a["result"]["supported"], false);
    assert_eq!(prev_a["result"]["capability"], "unsupported");

    let exec_a = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_a,
            "scopeTargets": prev_a["result"]["scopeTargets"],
            "scopeDigest": prev_a["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(exec_a["ok"], false);
    assert_eq!(exec_a["error"]["code"], "unsupported_capability");

    // Ensure no session hide/archive command exists anywhere in closed action set.
    let hide_res = sdl_cmd(
        &mut sock,
        "session.hide",
        serde_json::json!({ "targetId": target_a }),
    )
    .await;
    assert_eq!(hide_res["ok"], false);
    assert_eq!(hide_res["error"]["code"], "invalid_request");

    // Group B: UnverifiedScope ("delete": {}) still rejects even when secondary subtree check matches
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "unverified",
        "replayTexts": ["sdl004-unverified-snapshot"]
    }));
    let (client_b, key_b, sel_b) = {
        let fx2_source = sdl_id(4, 9);
        let pool = node
            .storage
            .as_ref()
            .expect("storage")
            .pool_for_test()
            .clone();
        sqlx::query("INSERT OR IGNORE INTO product_sources VALUES(?,?)")
            .bind(fx2_source.encode())
            .bind("SDL-004 Unverified")
            .execute(&pool)
            .await
            .expect("insert source 2");
        let observed = node
            .management
            .as_ref()
            .expect("management")
            .observe_next_document_socket_for_test()
            .expect("observe");
        let mut keep = authenticate_socket(
            valid_management_socket(&fx.area, node.listen_addr()).await,
            &key,
            &client_id,
            node_public_key(&node),
        )
        .await;
        let endpoint = observed.await.expect("endpoint");
        let endpoint_client = endpoint.client();
        let actor = endpoint_client.context.actor();
        let raw_profile = format!(
            r#"{{"format":1,"launch":{{"executable_utf16le_base64":"{}","arguments_utf16le_base64":["{}"],"environment":[{{"name_utf16le_base64":"{}","value_utf16le_base64":"{}"}},{{"name_utf16le_base64":"{}","value_utf16le_base64":"{}"}}]}},"recipes":[{{"wire":2,"mcp_servers":[],"additional_directories":[],"extra":{{}}}}]}}"#,
            utf16le_b64(&fx.node_exe.to_string_lossy()),
            utf16le_b64(&fx.script_path.to_string_lossy()),
            utf16le_b64("ACP_PEER_CONFIG_FILE"),
            utf16le_b64(&fx.cfg_path.to_string_lossy()),
            utf16le_b64("ACP_PEER_LOG_FILE"),
            utf16le_b64(&fx.log_path.to_string_lossy()),
        );
        let parsed = crate::adapters::acp::node_configuration_profile::parse_profile(
            raw_profile.into_bytes(),
        )
        .expect("parse profile");
        let draft = CatalogDraft::install_harness(
            "SDL-004 Unverified".into(),
            SourceSelection::Existing(fx2_source),
            parsed,
        )
        .expect("draft");
        let svcs = node.session_services.as_ref().expect("svcs");
        let reg = svcs
            .catalog
            .register(actor, draft, &sdl_deadline())
            .await
            .expect("reg");
        let applied = svcs
            .catalog
            .apply(actor, reg, &sdl_deadline())
            .await
            .expect("app");
        let (harness, profile) = match applied.fact().result().expect("res") {
            CatalogResult::Harness {
                harness, profile, ..
            } => (*harness, *profile),
            other => panic!("unexpected {other:?}"),
        };
        let _ = keep.close(None).await;
        (
            client_id.clone(),
            key.clone(),
            SourceLaunchSelection {
                source: fx2_source,
                harness,
                profile,
                workspace: sel.workspace,
                launch_path: sel.launch_path.clone(),
            },
        )
    };
    let _ = (client_b, key_b);
    let imp_b = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel_b),
            "nativeSessionId": "ext-sdl004-unverified",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_b["ok"], true);
    let target_b = imp_b["result"]["targetId"].as_str().expect("targetB");

    let prev_b = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": target_b }),
    )
    .await;
    assert_eq!(prev_b["ok"], true);
    assert_eq!(prev_b["result"]["supported"], false);
    assert_eq!(prev_b["result"]["capability"], "unverified_scope");

    let exec_b = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_b,
            "scopeTargets": prev_b["result"]["scopeTargets"],
            "scopeDigest": prev_b["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(exec_b["ok"], false);
    assert_eq!(exec_b["error"]["code"], "delete_scope_unverified");

    // Verify 0 `session/delete` RPCs, intact snapshots, and intact sentinel file.
    assert_eq!(fx.count_peer_method("session/delete"), 0);
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl004-unsupported").await,
        1
    );
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl004-unverified").await,
        1
    );
    assert_eq!(
        std::fs::read(&sentinel).expect("read sentinel"),
        sentinel_bytes
    );

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_005_control_protection_and_delete_freeze_concurrency() {
    let fx = SdlFixture::new(5);
    let prompt_hold = fx.area.directory.join("prompt-hold-sdl005.lock");
    std::fs::write(&prompt_hold, b"hold").expect("create prompt hold");
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "promptHoldFile": prompt_hold,
    }));

    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_a, key_a, sel) = fx.install_profile(&node, "SDL-005 Ctrl", 2, 51).await;
    let (client_b, key_b) = fx.pair_client(&node, "SDL-005 Readonly Client", 52).await;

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

    // Session S1 controlled by A with active running workload
    let (target_s1, _) = fx
        .create_and_bind_target(&node, &mut sock_a, &key_a, &client_a, &sel)
        .await;
    let s1_str = target_s1.encode();
    let mut b_events = Vec::new();
    let take_req = next_sdl_req_id();
    let take = sdl_cmd_with_id(
        &mut sock_a,
        &take_req,
        "session.control.takeover",
        serde_json::json!({ "targetId": s1_str }),
        None,
    )
    .await;
    assert_eq!(take["ok"], true);
    assert_eq!(take["result"]["controllerClientId"], client_a);
    assert_eq!(take["result"]["controlEpoch"], "1");

    let prompt_res = sdl_submit_prompt(&mut sock_a, &s1_str, "long-workload-s1").await;
    assert_eq!(prompt_res["ok"], true);

    let prev_b_s1 = sdl_cmd_with_id(
        &mut sock_b,
        &next_sdl_req_id(),
        "session.delete.preview",
        serde_json::json!({ "targetId": s1_str }),
        Some(&mut b_events),
    )
    .await;
    assert_eq!(prev_b_s1["ok"], true);
    assert_eq!(
        prev_b_s1["result"]["control"]["controllerClientId"],
        client_a
    );
    assert_eq!(prev_b_s1["result"]["control"]["controlEpoch"], "1");

    // Readonly B rejected with session_not_controlled & result: null
    let exec_b_s1 = sdl_cmd(
        &mut sock_b,
        "session.delete.execute",
        serde_json::json!({
            "targetId": s1_str,
            "scopeTargets": prev_b_s1["result"]["scopeTargets"],
            "scopeDigest": prev_b_s1["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(exec_b_s1["ok"], false);
    assert_eq!(exec_b_s1["error"]["code"], "session_not_controlled");
    assert!(exec_b_s1["result"].is_null());

    // Controller A with stale expectedControlEpoch ("0") also rejected
    let exec_stale_epoch = sdl_cmd(
        &mut sock_a,
        "session.delete.execute",
        serde_json::json!({
            "targetId": s1_str,
            "scopeTargets": prev_b_s1["result"]["scopeTargets"],
            "scopeDigest": prev_b_s1["result"]["scopeDigest"],
            "expectedControlEpoch": "0",
        }),
    )
    .await;
    assert_eq!(exec_stale_epoch["ok"], false);
    assert_eq!(exec_stale_epoch["error"]["code"], "session_not_controlled");

    let insp_b = sdl_cmd_with_id(
        &mut sock_b,
        &next_sdl_req_id(),
        "session.control.inspect",
        serde_json::json!({ "targetId": s1_str }),
        Some(&mut b_events),
    )
    .await;
    assert_eq!(insp_b["ok"], true);
    assert_eq!(insp_b["result"]["controllerClientId"], client_a);
    assert!(
        b_events
            .iter()
            .any(|ev| ev.get("type").and_then(|v| v.as_str()) == Some("session.control.changed")),
        "expected session.control.changed broadcast on peer client B: {b_events:?}"
    );
    assert_eq!(fx.count_peer_method("session/delete"), 0);

    // Let S1 workload finish cleanly
    let _ = std::fs::remove_file(&prompt_hold);
    wait_for_idle_queue(&mut sock_a, &s1_str).await;

    // Session S2: idle uncontrolled external session -> delete freeze blocks concurrent actions
    let del_entered = fx.area.directory.join("del-entered-sdl005.flag");
    let del_release = fx.area.directory.join("del-release-sdl005.flag");
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": ["idle-s2-turn"],
        "deleteBarrierEnteredFile": del_entered,
        "deleteBarrierReleaseFile": del_release,
    }));
    let imp_s2 = sdl_cmd(
        &mut sock_a,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl005-uncontrolled",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(imp_s2["ok"], true);
    let s2_str = imp_s2["result"]["targetId"]
        .as_str()
        .expect("s2")
        .to_owned();
    assert!(imp_s2["result"]["control"]["controllerClientId"].is_null());

    // Release S2's loaded slot so it is idle, unloaded, and controllerless -> eligible for delete freeze.
    let s2_rel_reg = sdl_cmd(
        &mut sock_a,
        "native.release.register",
        serde_json::json!({ "targetId": s2_str }),
    )
    .await;
    assert_eq!(s2_rel_reg["ok"], true);
    let s2_rel = sdl_cmd(
        &mut sock_a,
        "native.release",
        serde_json::json!({ "releaseOperationId": s2_rel_reg["result"]["releaseOperationId"] }),
    )
    .await;
    assert_eq!(s2_rel["ok"], true);
    assert_eq!(s2_rel["result"]["state"], "released");

    let prev_s2 = sdl_cmd(
        &mut sock_a,
        "session.delete.preview",
        serde_json::json!({ "targetId": s2_str }),
    )
    .await;
    assert_eq!(prev_s2["ok"], true);

    let req_a_s2 = next_sdl_req_id();
    send_json(
        &mut sock_a,
        &serde_json::json!({
            "v": 1,
            "type": "command",
            "requestId": req_a_s2,
            "action": "session.delete.execute",
            "payload": {
                "targetId": s2_str,
                "scopeTargets": prev_s2["result"]["scopeTargets"],
                "scopeDigest": prev_s2["result"]["scopeDigest"],
            }
        }),
    )
    .await;

    timeout(Duration::from_secs(15), async {
        while !del_entered.exists() {
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(15)) => {}
                frame = sock_a.next() => {
                    if let Some(Ok(Message::Text(text))) = frame {
                        let v: serde_json::Value = serde_json::from_str(text.as_str()).expect("json");
                        assert!(
                            v.get("requestId").and_then(|x| x.as_str()) != Some(req_a_s2.as_str()),
                            "unexpected early delete response for s2 before barrier: {v}"
                        );
                    }
                }
            }
        }
    })
    .await
    .expect("peer entered session/delete barrier");

    // Competing delete by B -> delete_in_progress
    let comp_del = sdl_cmd(
        &mut sock_b,
        "session.delete.execute",
        serde_json::json!({
            "targetId": s2_str,
            "scopeTargets": prev_s2["result"]["scopeTargets"],
            "scopeDigest": prev_s2["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(comp_del["ok"], false);
    assert_eq!(comp_del["error"]["code"], "delete_in_progress");

    // Competing takeover during freeze rejected
    let comp_take = sdl_cmd(
        &mut sock_b,
        "session.control.takeover",
        serde_json::json!({ "targetId": s2_str }),
    )
    .await;
    assert_eq!(comp_take["ok"], false);

    // Competing input registration during freeze rejected
    let comp_reg = sdl_cmd(
        &mut sock_a,
        "input.register",
        serde_json::json!({
            "targetId": s2_str,
            "operation": { "kind": "submit", "bodyId": sdl_id(5, 99).encode() },
        }),
    )
    .await;
    assert_eq!(comp_reg["ok"], false);

    // Release barrier -> A's delete completes with exactly 1 session/delete RPC
    std::fs::write(&del_release, b"go").expect("release barrier");
    let completed_s2 = timeout(Duration::from_secs(20), async {
        loop {
            if let Message::Text(text) = sock_a.next().await.expect("ws frame").expect("ws ok") {
                let v: serde_json::Value = serde_json::from_str(text.as_str()).expect("json");
                if v.get("requestId").and_then(|x| x.as_str()) == Some(req_a_s2.as_str()) {
                    return v;
                }
            }
        }
    })
    .await
    .expect("wait A s2 completion");
    assert_eq!(
        completed_s2["ok"], true,
        "s2 delete completed: {completed_s2}"
    );
    assert_eq!(fx.count_peer_method("session/delete"), 1);

    let _ = sock_a.close(None).await;
    let _ = sock_b.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_006_fixed_scope_cascade_and_external_child_reconfirmation() {
    let fx = SdlFixture::new(6);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": ["parent-turn"],
        "replayChildren": ["child1"],
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-006 Scope", 2, 61).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    let imp = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl006-parent",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp["ok"], true);
    let target_p = imp["result"]["targetId"]
        .as_str()
        .expect("target_p")
        .to_owned();
    let child1_sid = subagent_sid("ext-sdl006-parent", "child1");

    let prev1 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": target_p }),
    )
    .await;
    assert_eq!(prev1["ok"], true);
    let scope1 = prev1["result"]["scopeTargets"]
        .as_array()
        .expect("scope1")
        .clone();
    assert!(
        scope1.iter().any(|s| s == "ext-sdl006-parent") && scope1.iter().any(|s| s == &child1_sid),
        "preview must include root and child1: {prev1}"
    );
    let digest1 = prev1["result"]["scopeDigest"]
        .as_str()
        .expect("digest1")
        .to_owned();

    // (1) Omitting C1 with fresh requestId -> delete_scope_changed
    let omit_child = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_p,
            "scopeTargets": ["ext-sdl006-parent"],
            "scopeDigest": digest1,
        }),
    )
    .await;
    assert_eq!(omit_child["ok"], false);
    assert_eq!(omit_child["error"]["code"], "delete_scope_changed");

    // (2a) Peer rejects session/delete with structured -32043 / data.scopeChanged -> scope_changed_rejected
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "deleteOutcome": "scope_changed",
    }));
    let stale_req_id = next_sdl_req_id();
    let rej_peer = sdl_cmd_with_id(
        &mut sock,
        &stale_req_id,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_p,
            "scopeTargets": prev1["result"]["scopeTargets"],
            "scopeDigest": digest1,
        }),
        None,
    )
    .await;
    assert_eq!(rej_peer["ok"], false);
    assert_eq!(rej_peer["error"]["code"], "delete_scope_changed");

    // Verify status is scope_changed_rejected & controller freeze unlocked
    let st_rej = sdl_cmd(
        &mut sock,
        "session.delete.status",
        serde_json::json!({ "requestId": stale_req_id }),
    )
    .await;
    assert_eq!(st_rej["ok"], true);
    assert_eq!(
        st_rej["result"]["operation"]["phase"],
        "scope_changed_rejected"
    );

    // (2b) Simulate external C2 observed in local tree after preview -> pre-dispatch rejection
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "deleteOutcome": "ok",
    }));
    let child2_sid = subagent_sid("ext-sdl006-parent", "child2");
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    sqlx::query(
        "INSERT INTO node_session_parents(source_id, child_native_id, parent_native_id, observed_instance, runtime_epoch, connection_epoch, sequence, receipt, fingerprint, observed_at_ms) \
         SELECT source_id, ?, parent_native_id, observed_instance, runtime_epoch, connection_epoch, X'0000000000000099', X'0000000000000099', fingerprint, observed_at_ms + 1 FROM node_session_parents WHERE child_native_id = ?",
    )
    .bind(&child2_sid)
    .bind(&child1_sid)
    .execute(pool)
    .await
    .expect("insert external child2 tree edge");

    let count_before = fx.count_peer_method("session/delete");
    let exec_old_scope = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_p,
            "scopeTargets": prev1["result"]["scopeTargets"],
            "scopeDigest": digest1,
        }),
    )
    .await;
    assert_eq!(exec_old_scope["ok"], false);
    assert_eq!(exec_old_scope["error"]["code"], "delete_scope_changed");
    assert_eq!(fx.count_peer_method("session/delete"), count_before);

    // (3) Re-preview includes C2 + digest2; reusing rejected stale_req_id with digest2 -> request_conflict
    let prev2 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": target_p }),
    )
    .await;
    assert_eq!(prev2["ok"], true);
    let scope2 = prev2["result"]["scopeTargets"].as_array().expect("scope2");
    assert!(
        scope2.iter().any(|s| s == &child2_sid),
        "preview2 includes child2: {prev2}"
    );
    let digest2 = prev2["result"]["scopeDigest"].as_str().expect("digest2");
    assert_ne!(digest1, digest2);

    let conflict_reuse = sdl_cmd_with_id(
        &mut sock,
        &stale_req_id,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_p,
            "scopeTargets": prev2["result"]["scopeTargets"],
            "scopeDigest": digest2,
        }),
        None,
    )
    .await;
    assert_eq!(conflict_reuse["ok"], false);
    assert_eq!(conflict_reuse["error"]["code"], "request_conflict");

    // Reconfirm with fresh requestId -> succeeds
    let exec_ok = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": target_p,
            "scopeTargets": prev2["result"]["scopeTargets"],
            "scopeDigest": digest2,
        }),
    )
    .await;
    assert_eq!(exec_ok["ok"], true, "reconfirmed delete ok: {exec_ok}");
    assert_eq!(exec_ok["result"]["operation"]["phase"], "native_confirmed");

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_007_release_failure_and_shared_unclosable_source_protection() {
    let fx = SdlFixture::new(7);
    let prompt_hold = fx.area.directory.join("prompt-hold-sdl007.lock");
    std::fs::write(&prompt_hold, b"hold").expect("create hold file");

    // Group 1: release fails (closeError) while prompt + upload exist -> failed_before_dispatch & 0 session/delete
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "closeError": true,
        "promptHoldFile": prompt_hold,
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-007 Release", 2, 71).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    let (target_p, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let p_str = target_p.encode();
    sdl_takeover(&mut sock, &p_str).await;
    let _ = sdl_submit_prompt(&mut sock, &p_str, "running-turn-p").await;
    timeout(Duration::from_secs(10), async {
        while !fx.has_peer_prompt_containing("running-turn-p") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("peer entered session/prompt for p_str");
    let pending_up = sdl_cmd(
        &mut sock,
        "input.upload.begin",
        serde_json::json!({ "targetId": p_str, "purpose": "submit" }),
    )
    .await;
    assert_eq!(pending_up["ok"], true);
    let pending_upload_id = pending_up["result"]["uploadId"].as_str().expect("uploadId");

    let prev_p = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": p_str }),
    )
    .await;
    let req_fail = next_sdl_req_id();
    let exec_fail = sdl_cmd_with_id(
        &mut sock,
        &req_fail,
        "session.delete.execute",
        serde_json::json!({
            "targetId": p_str,
            "scopeTargets": prev_p["result"]["scopeTargets"],
            "scopeDigest": prev_p["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(exec_fail["ok"], false);
    assert_eq!(exec_fail["error"]["code"], "delete_failed_before_dispatch");
    assert_eq!(fx.count_peer_method("session/delete"), 0);

    let st_fail = sdl_cmd(
        &mut sock,
        "session.delete.status",
        serde_json::json!({ "requestId": req_fail }),
    )
    .await;
    assert_eq!(
        st_fail["result"]["operation"]["phase"],
        "failed_before_dispatch"
    );

    // In-flight upload was cancelled by coordinator before release failure
    let up_status = sdl_cmd(
        &mut sock,
        "input.upload.status",
        serde_json::json!({ "uploadId": pending_upload_id }),
    )
    .await;
    assert!(
        up_status["ok"] == false || up_status["result"]["phase"] == "released",
        "upload cancelled during delete coordination: {up_status}"
    );

    // Release Group 1 hold file so its prompt finishes cleanup cleanly, then test Group 3 on an isolated source without closeError
    let _ = std::fs::remove_file(&prompt_hold);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "closeError": false,
    }));
    let sel_clean = fx
        .install_extra_source_profile(&node, sdl_id(7, 7), "SDL-007 Clean", 2, &key, &client_id)
        .await;
    let (target_clean, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel_clean)
        .await;
    let clean_str = target_clean.encode();
    sdl_takeover(&mut sock, &clean_str).await;
    let _ = sdl_submit_prompt(&mut sock, &clean_str, "clean-turn-g3").await;
    timeout(Duration::from_secs(10), async {
        while !fx.has_peer_prompt_containing("clean-turn-g3") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("peer entered session/prompt for clean_str");
    wait_for_idle_queue(&mut sock, &clean_str).await;
    let clean_up = sdl_cmd(
        &mut sock,
        "input.upload.begin",
        serde_json::json!({ "targetId": clean_str, "purpose": "submit" }),
    )
    .await;
    assert_eq!(clean_up["ok"], true);
    let clean_upload_id = clean_up["result"]["uploadId"]
        .as_str()
        .expect("clean uploadId");

    let prev_clean = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": clean_str }),
    )
    .await;
    assert_eq!(prev_clean["ok"], true, "prev_clean failed: {prev_clean}");
    let exec_ok = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": clean_str,
            "scopeTargets": prev_clean["result"]["scopeTargets"],
            "scopeDigest": prev_clean["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(
        exec_ok["ok"], true,
        "clean target deleted with closeError=false: {exec_ok}"
    );
    assert_eq!(fx.count_peer_method("session/delete"), 1);
    let clean_up_st = sdl_cmd(
        &mut sock,
        "input.upload.status",
        serde_json::json!({ "uploadId": clean_upload_id }),
    )
    .await;
    assert!(
        clean_up_st["ok"] == false || clean_up_st["result"]["phase"] == "released",
        "clean target upload cancelled during confirmed delete: {clean_up_st}"
    );

    // Group 2: shared !capabilities.close V1 source protects healthy sibling session from mis-kill
    let hold2 = fx.area.directory.join("prompt-hold-sibling.lock");
    std::fs::write(&hold2, b"hold").expect("create hold2");
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 1,
        "disableClose": true,
        "deleteMode": "verified_fixed_scope",
        "promptHoldFile": hold2,
    }));
    let sel_no_close = fx
        .install_extra_source_profile(
            &node,
            sdl_id(7, 8),
            "SDL-007 Unclosable",
            1,
            &key,
            &client_id,
        )
        .await;

    let imp_vic = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel_no_close),
            "nativeSessionId": "ext-sdl007-victim",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_vic["ok"], true, "import victim ok: {imp_vic}");
    let vic_str = imp_vic["result"]["targetId"]
        .as_str()
        .expect("vic")
        .to_owned();

    let imp_sib = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel_no_close),
            "nativeSessionId": "ext-sdl007-sibling",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_sib["ok"], true, "import sibling ok: {imp_sib}");
    let sib_str = imp_sib["result"]["targetId"]
        .as_str()
        .expect("sib")
        .to_owned();
    let _ = sdl_submit_prompt(&mut sock, &sib_str, "sibling-active-workload").await;
    timeout(Duration::from_secs(10), async {
        while !fx.has_peer_prompt_containing("sibling-active-workload") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("peer entered session/prompt for sibling");

    let prev_vic = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": vic_str }),
    )
    .await;
    let del_vic = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": vic_str,
            "scopeTargets": prev_vic["result"]["scopeTargets"],
            "scopeDigest": prev_vic["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(del_vic["ok"], false);
    assert_eq!(del_vic["error"]["code"], "delete_failed_before_dispatch");
    assert_eq!(
        fx.count_peer_method("session/delete"),
        1,
        "must not issue new delete when sibling alive on !close source"
    );

    // Release hold2 -> sibling finishes healthy and uninterrupted
    let _ = std::fs::remove_file(&hold2);
    wait_for_idle_queue(&mut sock, &sib_str).await;

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_008_confirmed_purge_idempotent_retry_and_dispatch_unknown() {
    let fx = SdlFixture::new(8);
    let marker = "sdl008-top-secret-transcript-body-9f31";
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": [marker],
        "replayChildren": ["child1"],
    }));

    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-008 Purge", 2, 81).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    let imp = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl008-purge",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp["ok"], true);
    let t_str = imp["result"]["targetId"]
        .as_str()
        .expect("target")
        .to_owned();
    let child_sid = subagent_sid("ext-sdl008-purge", "child1");
    let imp_child = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": child_sid,
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(imp_child["ok"], true, "child import failed: {imp_child}");

    assert_eq!(cache_session_count(&fx.area, "ext-sdl008-purge").await, 1);
    assert_eq!(cache_session_count(&fx.area, &child_sid).await, 1);

    let prev = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": t_str }),
    )
    .await;
    let idem_req = next_sdl_req_id();
    let exec = sdl_cmd_with_id(
        &mut sock,
        &idem_req,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_str,
            "scopeTargets": prev["result"]["scopeTargets"],
            "scopeDigest": prev["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(exec["ok"], true, "confirmed delete failed: {exec}");
    assert_eq!(exec["result"]["operation"]["phase"], "native_confirmed");
    assert_eq!(
        exec["result"]["operation"]["snapshotPurgeState"],
        "completed"
    );
    assert_eq!(exec["result"]["deduplicated"], false);
    assert!(exec["result"]["control"]["controllerClientId"].is_null());

    // Snapshots purged + SQLite/WAL scrubbed zero marker bytes
    assert_eq!(cache_session_count(&fx.area, "ext-sdl008-purge").await, 0);
    assert_eq!(cache_session_count(&fx.area, &child_sid).await, 0);
    let cache_db = fx.area.data_dir().join("transcript-cache.sqlite3");
    let cache_wal = fx.area.data_dir().join("transcript-cache.sqlite3-wal");
    assert!(!contains_bytes(
        &std::fs::read(&cache_db).expect("db bytes"),
        marker.as_bytes()
    ));
    if let Ok(wal_bytes) = std::fs::read(&cache_wal) {
        assert!(!contains_bytes(&wal_bytes, marker.as_bytes()));
    }

    // Idempotent retry with identical requestId returns stored result without dispatching again
    let retry = sdl_cmd_with_id(
        &mut sock,
        &idem_req,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_str,
            "scopeTargets": prev["result"]["scopeTargets"],
            "scopeDigest": prev["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(retry["ok"], true);
    assert_eq!(retry["result"]["deduplicated"], true);
    assert_eq!(
        retry["result"]["operation"]["operationId"],
        exec["result"]["operation"]["operationId"]
    );
    assert_eq!(fx.count_peer_method("session/delete"), 1);

    // Part 2: disconnect during dispatch -> dispatch_unknown + never auto-retry
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "deleteOutcome": "exit",
    }));
    let (target_unk, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let unk_str = target_unk.encode();
    let prev_unk = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": unk_str }),
    )
    .await;
    let unk_req = next_sdl_req_id();
    let exec_unk = sdl_cmd_with_id(
        &mut sock,
        &unk_req,
        "session.delete.execute",
        serde_json::json!({
            "targetId": unk_str,
            "scopeTargets": prev_unk["result"]["scopeTargets"],
            "scopeDigest": prev_unk["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(exec_unk["ok"], false);
    assert_eq!(exec_unk["error"]["code"], "delete_outcome_unknown");
    assert_eq!(fx.count_peer_method("session/delete"), 2);

    // Retrying same requestId or querying status must return outcome unknown and never re-dispatch
    let retry_unk = sdl_cmd_with_id(
        &mut sock,
        &unk_req,
        "session.delete.execute",
        serde_json::json!({
            "targetId": unk_str,
            "scopeTargets": prev_unk["result"]["scopeTargets"],
            "scopeDigest": prev_unk["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(retry_unk["ok"], false);
    assert_eq!(retry_unk["error"]["code"], "delete_outcome_unknown");
    let st_unk = sdl_cmd(
        &mut sock,
        "session.delete.status",
        serde_json::json!({ "requestId": unk_req }),
    )
    .await;
    assert_eq!(st_unk["result"]["operation"]["phase"], "dispatch_unknown");
    assert_eq!(fx.count_peer_method("session/delete"), 2);

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_009_storage_fault_injection_before_and_after_dispatch() {
    let fx = SdlFixture::new(9);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": ["sdl009-marker"],
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let hooks = node
        .session_services
        .as_ref()
        .expect("services")
        .delete_session
        .data_lifecycle()
        .test_hooks();
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-009 Faults", 2, 91).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    let (target_id, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let t_str = target_id.encode();
    let prev = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": t_str }),
    )
    .await;

    // 1. Fault on BeginOperation -> fails cleanly, 0 dispatches
    hooks.arm_fault(LifecycleFaultPoint::BeginOperation);
    let r1 = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_str,
            "scopeTargets": prev["result"]["scopeTargets"],
            "scopeDigest": prev["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(r1["ok"], false);
    assert_eq!(fx.count_peer_method("session/delete"), 0);

    // 2. Fault on MarkDispatching -> fails before wire dispatch, 0 dispatches
    hooks.arm_fault(LifecycleFaultPoint::MarkDispatching);
    let r2 = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_str,
            "scopeTargets": prev["result"]["scopeTargets"],
            "scopeDigest": prev["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(r2["ok"], false);
    assert_eq!(fx.count_peer_method("session/delete"), 0);

    // 3. Fault on MarkNativeConfirmed -> 1 wire dispatch, DB keeps dispatching, retry never re-dispatches
    hooks.arm_fault(LifecycleFaultPoint::MarkNativeConfirmed);
    let req3 = next_sdl_req_id();
    let r3 = sdl_cmd_with_id(
        &mut sock,
        &req3,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_str,
            "scopeTargets": prev["result"]["scopeTargets"],
            "scopeDigest": prev["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(r3["ok"], false);
    assert_eq!(fx.count_peer_method("session/delete"), 1);

    let r3_retry = sdl_cmd_with_id(
        &mut sock,
        &req3,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_str,
            "scopeTargets": prev["result"]["scopeTargets"],
            "scopeDigest": prev["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(r3_retry["ok"], false);
    assert_eq!(r3_retry["error"]["code"], "delete_in_progress");
    assert_eq!(fx.count_peer_method("session/delete"), 1);

    // 4. Fault on AppendDeleteAudit -> main execute still succeeds with audit_storage_constrained warning
    let (target_2, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let second_target_str = target_2.encode();
    let prev2 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": second_target_str }),
    )
    .await;
    hooks.arm_fault(LifecycleFaultPoint::AppendDeleteAudit);
    let r4 = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": second_target_str,
            "scopeTargets": prev2["result"]["scopeTargets"],
            "scopeDigest": prev2["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(
        r4["ok"], true,
        "audit failure must not block confirmed delete: {r4}"
    );
    assert_eq!(
        r4["result"]["operation"]["auditWarningCode"],
        "audit_storage_constrained"
    );

    // 5. Fault on SnapshotPurge after native confirmation -> native_confirmed + failed_pending_retry,
    //    never re-dispatches session/delete, and converges cleanly via lifecycle.maintenance.run.
    let imp_purge = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl009-snapshot-retry",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_purge["ok"], true, "import for purge retry: {imp_purge}");
    let purge_target_str = imp_purge["result"]["targetId"]
        .as_str()
        .expect("purge_target")
        .to_owned();
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl009-snapshot-retry").await,
        1
    );
    let prev5 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": purge_target_str }),
    )
    .await;
    let dispatches_before_purge_fault = fx.count_peer_method("session/delete");
    hooks.arm_fault(LifecycleFaultPoint::SnapshotPurge);
    let r5 = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": purge_target_str,
            "scopeTargets": prev5["result"]["scopeTargets"],
            "scopeDigest": prev5["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(
        r5["ok"], true,
        "snapshot purge fault should keep native confirmation: {r5}"
    );
    let op5_id = r5["result"]["operation"]["operationId"]
        .as_str()
        .expect("op5_id")
        .to_owned();
    assert_eq!(r5["result"]["operation"]["phase"], "native_confirmed");
    assert_eq!(
        r5["result"]["operation"]["snapshotPurgeState"],
        "failed_pending_retry"
    );
    assert_eq!(
        fx.count_peer_method("session/delete"),
        dispatches_before_purge_fault + 1
    );
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl009-snapshot-retry").await,
        1,
        "snapshot must still exist before maintenance retry"
    );

    let st_before = sdl_cmd(
        &mut sock,
        "session.delete.status",
        serde_json::json!({ "operationId": op5_id }),
    )
    .await;
    assert_eq!(st_before["ok"], true);
    assert_eq!(
        st_before["result"]["operation"]["snapshotPurgeState"],
        "failed_pending_retry"
    );

    // Fault cleared automatically once consumed; run maintenance to converge pending purge.
    let maint5 = sdl_cmd(
        &mut sock,
        "lifecycle.maintenance.run",
        serde_json::json!({ "scope": "all" }),
    )
    .await;
    assert_eq!(maint5["ok"], true, "maintenance retry failed: {maint5}");
    assert_eq!(maint5["result"]["pendingPurgesChecked"], "1");
    assert_eq!(maint5["result"]["pendingPurgesCompleted"], "1");
    assert_eq!(maint5["result"]["pendingPurgesFailed"], "0");
    assert_eq!(
        fx.count_peer_method("session/delete"),
        dispatches_before_purge_fault + 1,
        "maintenance compensation must NOT re-dispatch session/delete"
    );
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl009-snapshot-retry").await,
        0,
        "maintenance compensation must scrub cached snapshot"
    );
    let st_after = sdl_cmd(
        &mut sock,
        "session.delete.status",
        serde_json::json!({ "operationId": op5_id }),
    )
    .await;
    assert_eq!(st_after["ok"], true);
    assert_eq!(st_after["result"]["operation"]["phase"], "native_confirmed");
    assert_eq!(
        st_after["result"]["operation"]["snapshotPurgeState"],
        "completed"
    );

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_010_external_delete_explicit_refresh_and_stc008_regression() {
    let fx = SdlFixture::new(10);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": ["sdl010-cached-body-alpha"],
    }));
    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-010 ExtDel", 2, 101).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    // Import and verify local snapshot exists
    let imp_a = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl010-transient",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_a["ok"], true);
    let target_transient = imp_a["result"]["targetId"].as_str().expect("t1").to_owned();

    let imp_b = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl010-deleted",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_b["ok"], true);
    let target_deleted = imp_b["result"]["targetId"].as_str().expect("t2").to_owned();

    let imp_paged = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl010-deleted-paged",
            "takeControl": true,
        }),
    )
    .await;
    assert_eq!(imp_paged["ok"], true);
    let target_deleted_paged = imp_paged["result"]["targetId"]
        .as_str()
        .expect("t3")
        .to_owned();

    // Release live slots so subsequent view.open starts cold from transcript cache
    for tid_str in [&target_transient, &target_deleted, &target_deleted_paged] {
        let reg = sdl_cmd(
            &mut sock,
            "native.release.register",
            serde_json::json!({ "targetId": tid_str }),
        )
        .await;
        assert_eq!(reg["ok"], true, "native.release.register failed: {reg}");
        let rel = sdl_cmd(
            &mut sock,
            "native.release",
            serde_json::json!({ "releaseOperationId": reg["result"]["releaseOperationId"] }),
        )
        .await;
        assert_eq!(rel["ok"], true, "native.release failed: {rel}");
        assert_eq!(
            rel["result"]["state"], "released",
            "expected released state: {rel}"
        );
    }

    // Wait briefly for slots to close cleanly
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "rejectSessionIds": ["ext-sdl010-transient"],
        "deletedSessionIds": ["ext-sdl010-deleted", "ext-sdl010-deleted-paged"],
        "replayTexts": ["sdl010-cached-body-alpha"],
    }));

    // General error (-32001, notFound == false): snapshot MUST remain readable (STC-008)
    let open_transient = sdl_cmd(
        &mut sock,
        "view.open",
        serde_json::json!({ "targetId": target_transient, "reason": "explicit_refresh" }),
    )
    .await;
    assert_eq!(
        open_transient["ok"], true,
        "transient/generic error must degrade cleanly preserving snapshot: {open_transient}"
    );
    let _ = sdl_cmd(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": open_transient["result"]["streamId"] }),
    )
    .await;
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl010-transient").await,
        1
    );

    // Non-explicit first_open on deleted session keeps cached snapshot readable
    let open_first = sdl_cmd(
        &mut sock,
        "view.open",
        serde_json::json!({ "targetId": target_deleted, "reason": "first_open" }),
    )
    .await;
    assert_eq!(open_first["ok"], true, "first_open retains cached read");
    let _ = sdl_cmd(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": open_first["result"]["streamId"] }),
    )
    .await;

    // ExplicitRefresh on deleted session (-32004, notFound: true, occupied: false) -> native_session_not_found + purges cache
    let open_refresh = sdl_cmd(
        &mut sock,
        "view.open",
        serde_json::json!({ "targetId": target_deleted, "reason": "explicit_refresh" }),
    )
    .await;
    assert_eq!(open_refresh["ok"], false);
    assert_eq!(open_refresh["error"]["code"], "native_session_not_found");
    assert_eq!(cache_session_count(&fx.area, "ext-sdl010-deleted").await, 0);

    // Paged browser sequence: first_open with page: {} stays open until native_unrecoverable,
    // then Retry Sync issues explicit_refresh with page: {} WITHOUT closing first_open.
    let paged_first = sdl_cmd(
        &mut sock,
        "view.open",
        serde_json::json!({
            "targetId": target_deleted_paged,
            "reason": "first_open",
            "page": {},
        }),
    )
    .await;
    assert_eq!(
        paged_first["ok"], true,
        "paged first_open failed: {paged_first}"
    );
    let paged_stream = Id128::parse_base64url(
        paged_first["result"]["streamId"]
            .as_str()
            .expect("paged streamId"),
    )
    .expect("parse paged streamId");
    let initial_credit = TransferHeader::credit(paged_stream, 0)
        .encode(&[])
        .expect("credit 0");
    sock.send(Message::Binary(initial_credit.into()))
        .await
        .expect("send initial credit");
    let wait_until = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let now = tokio::time::Instant::now();
        if now >= wait_until {
            break;
        }
        let Ok(Some(Ok(msg))) = tokio::time::timeout(wait_until - now, sock.next()).await else {
            break;
        };
        if let Message::Binary(bytes) = msg
            && let Ok((hdr, body)) = TransferHeader::decode(&bytes)
        {
            let credit = TransferHeader::credit(hdr.stream(), hdr.packet())
                .encode(&[])
                .expect("credit");
            sock.send(Message::Binary(credit.into()))
                .await
                .expect("send credit");
            if let Ok(text) = std::str::from_utf8(body)
                && text.contains("native_unrecoverable")
            {
                break;
            }
        }
    }
    let paged_refresh = sdl_cmd(
        &mut sock,
        "view.open",
        serde_json::json!({
            "targetId": target_deleted_paged,
            "reason": "explicit_refresh",
            "page": {},
        }),
    )
    .await;
    assert_eq!(
        paged_refresh["ok"], false,
        "paged explicit_refresh while first_open open must reject with native_session_not_found, got: {paged_refresh}"
    );
    assert_eq!(
        paged_refresh["error"]["code"], "native_session_not_found",
        "unexpected paged explicit_refresh error: {paged_refresh}"
    );
    assert_eq!(
        cache_session_count(&fx.area, "ext-sdl010-deleted-paged").await,
        0
    );

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_011_retention_and_idle_upload_reclaim_isolation() {
    let fx = SdlFixture::new(11);
    let sentinel = fx.area.directory.join("native-session-keep.jsonl");
    std::fs::write(&sentinel, b"native-keep-bytes").expect("write native file");
    let shared_attachment = fx.area.directory.join("SHARED_ATTACHMENT_BLOB.bin");
    let shared_attachment_bytes = b"SHARED_ATTACHMENT_BLOB_IMMUTABLE_BYTES_SDL011";
    std::fs::write(&shared_attachment, shared_attachment_bytes).expect("write shared attachment");
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": [
            format!("sdl011-snapshot-keep-and-expire ref={}", shared_attachment.display())
        ],
    }));

    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-011 Retention", 2, 111).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    let imp_expired = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl011-expired",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(imp_expired["ok"], true);
    let expired_tid = imp_expired["result"]["targetId"]
        .as_str()
        .expect("expired tid")
        .to_owned();
    let imp_fresh = sdl_cmd(
        &mut sock,
        "session.import",
        serde_json::json!({
            "selection": sdl_selection_json(&sel),
            "nativeSessionId": "ext-sdl011-fresh",
            "takeControl": false,
        }),
    )
    .await;
    assert_eq!(imp_fresh["ok"], true);
    let fresh_tid = imp_fresh["result"]["targetId"]
        .as_str()
        .expect("fresh tid")
        .to_owned();

    // Release expired slot so it is no longer an active in-memory session protected from retention eviction.
    let rel_reg = sdl_cmd(
        &mut sock,
        "native.release.register",
        serde_json::json!({ "targetId": expired_tid }),
    )
    .await;
    assert_eq!(rel_reg["ok"], true);
    let rel_exec = sdl_cmd(
        &mut sock,
        "native.release",
        serde_json::json!({ "releaseOperationId": rel_reg["result"]["releaseOperationId"] }),
    )
    .await;
    assert_eq!(rel_exec["ok"], true);

    // Age `ext-sdl011-expired` past 30-day retention in transcript-cache.sqlite3
    let cache_pool = open_cache_pool(&fx.area).await;
    sqlx::query(
        "UPDATE transcript_sessions SET last_updated_at_ms = last_updated_at_ms - 31 * 86400000 WHERE native_session_id = ?",
    )
    .bind("ext-sdl011-expired")
    .execute(&cache_pool)
    .await
    .expect("age expired cache row");
    cache_pool.close().await;

    let maint = sdl_cmd(
        &mut sock,
        "lifecycle.maintenance.run",
        serde_json::json!({ "scope": "transcript_cache" }),
    )
    .await;
    assert_eq!(maint["ok"], true, "maintenance failed: {maint}");
    assert_eq!(cache_session_count(&fx.area, "ext-sdl011-expired").await, 0);
    assert_eq!(cache_session_count(&fx.area, "ext-sdl011-fresh").await, 1);
    assert_eq!(
        std::fs::read(&shared_attachment).expect("shared attachment after cache prune"),
        shared_attachment_bytes,
        "shared native attachment must remain intact after S1 snapshot eviction"
    );

    // Platform-authorized delete on S1 referencing the same shared attachment leaves S2 and SHARED_ATTACHMENT_BLOB intact.
    let (s1_del_tid, s1_del_native) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let s1_del_str = s1_del_tid.encode();
    sdl_takeover(&mut sock, &s1_del_str).await;
    let prev_s1 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": s1_del_str }),
    )
    .await;
    let exec_s1 = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": s1_del_str,
            "scopeTargets": prev_s1["result"]["scopeTargets"],
            "scopeDigest": prev_s1["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(exec_s1["ok"], true, "delete S1 failed: {exec_s1}");
    assert_eq!(cache_session_count(&fx.area, &s1_del_native).await, 0);
    assert_eq!(cache_session_count(&fx.area, "ext-sdl011-fresh").await, 1);
    assert_eq!(
        std::fs::read(&shared_attachment).expect("shared attachment after S1 delete"),
        shared_attachment_bytes,
        "SHARED_ATTACHMENT_BLOB must remain intact after platform-authorized delete of S1"
    );

    // Native file untouched and node session rows untouched
    assert_eq!(
        std::fs::read(&sentinel).expect("sentinel"),
        b"native-keep-bytes"
    );
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    let target_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM product_targets")
        .fetch_one(pool)
        .await
        .expect("count targets");
    assert_eq!(target_rows, 3);

    // WSS `lifecycle.maintenance.run(scope="uploads")` reclaims aged idle upload while preserving active lease (uses > 0).
    let begin_active = sdl_cmd(
        &mut sock,
        "input.upload.begin",
        serde_json::json!({ "targetId": fresh_tid, "purpose": "submit" }),
    )
    .await;
    assert_eq!(begin_active["ok"], true);
    let active_upload_id_str = begin_active["result"]["uploadId"]
        .as_str()
        .expect("active uploadId")
        .to_owned();
    let active_upload_id = Id128::parse_base64url(&active_upload_id_str).expect("active id128");
    let body_bytes =
        serde_json::to_vec(&serde_json::json!([{ "type": "text", "text": "sdl011-active-lease" }]))
            .expect("body json");
    socket_send_acpi(&mut sock, active_upload_id, &body_bytes).await;
    let finish_active = sdl_cmd(
        &mut sock,
        "input.upload.finish",
        serde_json::json!({
            "uploadId": active_upload_id_str,
            "totalBytes": body_bytes.len().to_string(),
        }),
    )
    .await;
    assert_eq!(finish_active["ok"], true);
    let active_body_id_str = timeout(Duration::from_secs(5), async {
        loop {
            let st = sdl_cmd(
                &mut sock,
                "input.upload.status",
                serde_json::json!({ "uploadId": active_upload_id_str }),
            )
            .await;
            assert_eq!(st["ok"], true);
            if st["result"]["phase"] == "ready"
                && let Some(body) = st["result"]["bodyId"].as_str()
            {
                return body.to_owned();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("active upload ready timeout");
    let active_body_id = Id128::parse_base64url(&active_body_id_str).expect("active body id128");
    let uploads = &node.session_services.as_ref().expect("services").uploads;
    let active_lease = uploads
        .acquire_ready_lease_for_test(active_body_id)
        .expect("acquire active lease");

    let begin_idle = sdl_cmd(
        &mut sock,
        "input.upload.begin",
        serde_json::json!({ "targetId": fresh_tid, "purpose": "submit" }),
    )
    .await;
    assert_eq!(begin_idle["ok"], true);
    let idle_upload_id_str = begin_idle["result"]["uploadId"]
        .as_str()
        .expect("idle uploadId")
        .to_owned();

    uploads.age_all_uploads_for_test(Duration::from_secs(3600));
    let maint_up1 = sdl_cmd(
        &mut sock,
        "lifecycle.maintenance.run",
        serde_json::json!({ "scope": "uploads" }),
    )
    .await;
    assert_eq!(maint_up1["ok"], true, "uploads maintenance 1: {maint_up1}");
    let reclaimed_1: u64 = maint_up1["result"]["uploadsReclaimed"]
        .as_str()
        .expect("uploadsReclaimed 1")
        .parse()
        .expect("parse reclaimed 1");
    assert_eq!(reclaimed_1, 1, "expected exactly idle upload reclaimed");

    let idle_after = sdl_cmd(
        &mut sock,
        "input.upload.status",
        serde_json::json!({ "uploadId": idle_upload_id_str }),
    )
    .await;
    assert_eq!(idle_after["ok"], false, "idle upload should be reclaimed");
    let active_after = sdl_cmd(
        &mut sock,
        "input.upload.status",
        serde_json::json!({ "uploadId": active_upload_id_str }),
    )
    .await;
    assert_eq!(
        active_after["ok"], true,
        "active upload with uses > 0 must remain accessible"
    );

    drop(active_lease);
    let maint_up2 = sdl_cmd(
        &mut sock,
        "lifecycle.maintenance.run",
        serde_json::json!({ "scope": "uploads" }),
    )
    .await;
    assert_eq!(maint_up2["ok"], true, "uploads maintenance 2: {maint_up2}");
    assert_eq!(maint_up2["result"]["uploadsReclaimed"], "1");
    let released_after = sdl_cmd(
        &mut sock,
        "input.upload.status",
        serde_json::json!({ "uploadId": active_upload_id_str }),
    )
    .await;
    assert_eq!(released_after["ok"], false);

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_012_minimal_delete_audit_pagination_and_budget_retention() {
    let fx = SdlFixture::new(12);
    let secret_body = "ultra-secret-prompt-marker-sdl012";
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "replayTexts": [secret_body],
    }));

    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-012 Audit", 2, 121).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    for idx in 1..=3_u8 {
        let (tid, _) = fx
            .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
            .await;
        let t_str = tid.encode();
        sdl_takeover(&mut sock, &t_str).await;
        let _ = sdl_submit_prompt(&mut sock, &t_str, &format!("{secret_body}-{idx}")).await;
        wait_for_idle_queue(&mut sock, &t_str).await;
        let prev = sdl_cmd(
            &mut sock,
            "session.delete.preview",
            serde_json::json!({ "targetId": t_str }),
        )
        .await;
        let exec = sdl_cmd(
            &mut sock,
            "session.delete.execute",
            serde_json::json!({
                "targetId": t_str,
                "scopeTargets": prev["result"]["scopeTargets"],
                "scopeDigest": prev["result"]["scopeDigest"],
            }),
        )
        .await;
        assert_eq!(exec["ok"], true);
    }

    // Cursor pagination over minimal body-free audit records
    let page1 = sdl_cmd(
        &mut sock,
        "session.delete.audit.list",
        serde_json::json!({ "limit": "2" }),
    )
    .await;
    assert_eq!(page1["ok"], true, "audit page1: {page1}");
    assert_eq!(page1["result"]["items"].as_array().expect("items").len(), 2);
    let cursor = page1["result"]["nextCursor"].as_str().expect("nextCursor");

    let page2 = sdl_cmd(
        &mut sock,
        "session.delete.audit.list",
        serde_json::json!({ "limit": "2", "cursor": cursor }),
    )
    .await;
    assert_eq!(page2["ok"], true, "audit page2: {page2}");
    assert_eq!(page2["result"]["items"].as_array().expect("items").len(), 1);
    assert!(page2["result"]["nextCursor"].is_null());

    // Audit records never contain prompt/transcript plaintext
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    let raw_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT opaque_targets_json, stage_outcome FROM node_session_delete_audit")
            .fetch_all(pool)
            .await
            .expect("fetch audit rows");
    assert_eq!(raw_rows.len(), 3);
    for (opaque, stage) in &raw_rows {
        assert!(!opaque.contains(secret_body));
        assert!(!stage.contains(secret_body));
    }

    // 30-day CHECK constraint enforcement on `node_session_delete_audit`
    let violated = sqlx::query(
        "INSERT INTO node_session_delete_audit(record_id, operation_id, actor_id, source_id, root_target_id, opaque_targets_json, scope_digest, request_digest, stage_outcome, recorded_at_ms, retain_until_ms, retention_hold) VALUES(?, ?, ?, ?, NULL, '[]', 'd', 'r', 'failed_before_dispatch', 1000, 2000, 0)",
    )
    .bind(sdl_id(12, 99).encode())
    .bind(sdl_id(12, 98).encode())
    .bind(&client_id)
    .bind(sel.source.encode())
    .execute(pool)
    .await;
    assert!(
        violated.is_err(),
        "audit DB CHECK must forbid retain_until < 30 days"
    );

    // Revoked client must be rejected on `session.delete.audit.list` and `session.delete.status`
    let (client_b, key_b) = fx.pair_client(&node, "SDL-012 Revoked Client", 122).await;
    let observed_b = node
        .management
        .as_ref()
        .expect("management")
        .observe_next_document_socket_for_test()
        .expect("observe b");
    let mut sock_b = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key_b,
        &client_b,
        node_public_key(&node),
    )
    .await;
    let ep_b = observed_b.await.expect("ep b");
    let ep_b_client = ep_b.client();
    let actor_b = ep_b_client.context.actor().clone();
    let before_revoke = sdl_cmd(
        &mut sock_b,
        "session.delete.audit.list",
        serde_json::json!({ "limit": "5" }),
    )
    .await;
    assert_eq!(before_revoke["ok"], true);

    crate::ipc::device_revoke(node.ipc_address(), &client_b)
        .await
        .expect("revoke client b");
    let close_code = timeout(Duration::from_secs(5), async {
        loop {
            match sock_b.next().await {
                Some(Ok(Message::Close(Some(frame)))) => break frame.code.into(),
                Some(Ok(Message::Close(None))) | None => break 1005_u16,
                _ => {}
            }
        }
    })
    .await
    .expect("revoked socket close timeout");
    assert_eq!(close_code, 4410_u16);

    let svcs = node.session_services.as_ref().expect("services");
    assert!(matches!(
        svcs.delete_session
            .audit_list(&actor_b, None, 10, None)
            .await,
        Err(crate::application::delete_session::DeleteError::InvalidActor)
    ));
    assert!(matches!(
        svcs.delete_session
            .status(&actor_b, None, Some(sdl_id(12, 77)), None)
            .await,
        Err(crate::application::delete_session::DeleteError::InvalidActor)
    ));

    // Joint 100_000 audit ceiling with retention_hold=1 across tables emits `audit_storage_constrained`
    // warning without rolling back confirmed deletion.
    let existing_audit_rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM node_management_audit) + (SELECT COUNT(*) FROM node_approval_audit) + (SELECT COUNT(*) FROM node_session_delete_audit)",
    )
    .fetch_one(pool)
    .await
    .expect("total audit rows");
    let fill_count = 100_000_i64.saturating_sub(existing_audit_rows);
    assert!(fill_count > 0);
    sqlx::query(
        "WITH RECURSIVE c(n) AS (
            SELECT 1
            UNION ALL
            SELECT n + 1 FROM c WHERE n < ?
        )
        INSERT INTO node_session_delete_audit(
            record_id, operation_id, actor_id, source_id, root_target_id,
            opaque_targets_json, scope_digest, request_digest, stage_outcome,
            recorded_at_ms, retain_until_ms, retention_hold
        )
        SELECT
            printf('sdl12pad%014d', n),
            printf('sdl12op_%014d', n),
            ?, ?, NULL,
            '[]', 'd', 'r', 'native_confirmed',
            1000, 1000 + 2592000000, 1
        FROM c",
    )
    .bind(fill_count)
    .bind(&client_id)
    .bind(sel.source.encode())
    .execute(pool)
    .await
    .expect("fill 100k retention_hold=1 audit rows");

    let (tid_full, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let t_full_str = tid_full.encode();
    sdl_takeover(&mut sock, &t_full_str).await;
    let prev_full = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": t_full_str }),
    )
    .await;
    let exec_full = sdl_cmd(
        &mut sock,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t_full_str,
            "scopeTargets": prev_full["result"]["scopeTargets"],
            "scopeDigest": prev_full["result"]["scopeDigest"],
        }),
    )
    .await;
    assert_eq!(
        exec_full["ok"], true,
        "confirmed delete must succeed when audit limit is full: {exec_full}"
    );
    assert_eq!(
        exec_full["result"]["operation"]["auditWarningCode"],
        "audit_storage_constrained"
    );

    let maint_audit = sdl_cmd(
        &mut sock,
        "lifecycle.maintenance.run",
        serde_json::json!({ "scope": "metadata" }),
    )
    .await;
    assert_eq!(maint_audit["ok"], true);
    assert_eq!(
        maint_audit["result"]["auditPrune"]["auditConstrained"],
        true
    );
    assert_eq!(
        maint_audit["result"]["auditWarning"],
        "audit_storage_constrained"
    );

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sdl_013_metadata_cleanup_tombstones_and_anchor_protection() {
    let fx = SdlFixture::new(13);
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
    }));

    let node = NodeRuntime::start(
        fx.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    )
    .await
    .expect("node start");
    let (client_id, key, sel) = fx.install_profile(&node, "SDL-013 Cleanup", 2, 131).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&fx.area, node.listen_addr()).await,
        &key,
        &client_id,
        node_public_key(&node),
    )
    .await;

    // 1. Confirmed delete operation eligible for pruning once aged past retention
    let (t1, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let t1_str = t1.encode();
    let prev1 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": t1_str }),
    )
    .await;
    let retired_req_id = next_sdl_req_id();
    let exec1 = sdl_cmd_with_id(
        &mut sock,
        &retired_req_id,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t1_str,
            "scopeTargets": prev1["result"]["scopeTargets"],
            "scopeDigest": prev1["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(exec1["ok"], true);

    // 2. DispatchUnknown operation must NEVER be retired/pruned while unresolved
    fx.write_peer_cfg(serde_json::json!({
        "protocolVersion": 2,
        "deleteMode": "verified_fixed_scope",
        "deleteOutcome": "exit",
    }));
    let (t2, _) = fx
        .create_and_bind_target(&node, &mut sock, &key, &client_id, &sel)
        .await;
    let t2_str = t2.encode();
    let prev2 = sdl_cmd(
        &mut sock,
        "session.delete.preview",
        serde_json::json!({ "targetId": t2_str }),
    )
    .await;
    let unk_req_id = next_sdl_req_id();
    let exec2 = sdl_cmd_with_id(
        &mut sock,
        &unk_req_id,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t2_str,
            "scopeTargets": prev2["result"]["scopeTargets"],
            "scopeDigest": prev2["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(exec2["ok"], false);
    assert_eq!(exec2["error"]["code"], "delete_outcome_unknown");

    // Age both delete operations > 30 days in SQLite
    let pool = node.storage.as_ref().expect("storage").pool_for_test();
    sqlx::query(
        "UPDATE node_session_delete_operations SET completed_at_ms = completed_at_ms - 40 * 86400000, accepted_at_ms = accepted_at_ms - 40 * 86400000",
    )
    .execute(pool)
    .await
    .expect("age delete operations");

    let clients_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clients")
        .fetch_one(pool)
        .await
        .expect("clients before");
    let meta_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM node_meta")
        .fetch_one(pool)
        .await
        .expect("meta before");
    let sec_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM security_audit")
        .fetch_one(pool)
        .await
        .expect("sec before");

    let maint = sdl_cmd(
        &mut sock,
        "lifecycle.maintenance.run",
        serde_json::json!({ "scope": "metadata" }),
    )
    .await;
    assert_eq!(maint["ok"], true, "metadata maintenance failed: {maint}");
    let retired_cnt: i64 = maint["result"]["metadataPrune"]["retiredDeleteCount"]
        .as_str()
        .expect("cnt")
        .parse()
        .expect("parse");
    assert_eq!(
        retired_cnt, 1,
        "only converged delete record retires: {maint}"
    );

    // Unknown outcome preserved; converged operation replaced by tombstone & rejects old requestId as request_retired
    let st_unk = sdl_cmd(
        &mut sock,
        "session.delete.status",
        serde_json::json!({ "requestId": unk_req_id }),
    )
    .await;
    assert_eq!(st_unk["result"]["found"], true);
    assert_eq!(st_unk["result"]["operation"]["phase"], "dispatch_unknown");

    let reuse_retired = sdl_cmd_with_id(
        &mut sock,
        &retired_req_id,
        "session.delete.execute",
        serde_json::json!({
            "targetId": t1_str,
            "scopeTargets": prev1["result"]["scopeTargets"],
            "scopeDigest": prev1["result"]["scopeDigest"],
        }),
        None,
    )
    .await;
    assert_eq!(reuse_retired["ok"], false);
    assert_eq!(reuse_retired["error"]["code"], "request_retired");

    // Protected node identity and audit anchors 100% preserved
    let clients_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clients")
        .fetch_one(pool)
        .await
        .expect("clients after");
    let meta_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM node_meta")
        .fetch_one(pool)
        .await
        .expect("meta after");
    let sec_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM security_audit")
        .fetch_one(pool)
        .await
        .expect("sec after");
    assert_eq!(clients_after, clients_before);
    assert_eq!(meta_after, meta_before);
    assert!(sec_after >= sec_before);

    let tombstone_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_retired_request_identities WHERE namespace='delete' AND actor_id=?",
    )
    .bind(&client_id)
    .fetch_one(pool)
    .await
    .expect("tombstone rows");
    assert_eq!(tombstone_rows, 1);

    let _ = sock.close(None).await;
    node.shutdown(None).await.expect("node shutdown");
}
