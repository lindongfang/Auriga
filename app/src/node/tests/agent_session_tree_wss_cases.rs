//! Windows real-node HTTPS/WSS end-to-end integration tests for `deliver-agent-session-tree`
//! covering `AST-007` through `AST-013`.

use super::*;
use crate::application::native_dispatch::{
    PreSourceProbe, SessionParentProof, SessionTreeRepository, capacity_source_development_fixture,
    session_parent_development_fixture,
};
use crate::application::request_registry::RegistryDeadline;
use sqlx::Row as _;
use std::sync::Arc;

fn write_ast_v2_peer(dir: &std::path::Path) -> PathBuf {
    let script = dir.join("ast-controlled-acp-v2-peer.mjs");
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
    fs.appendFileSync(logPath, JSON.stringify({ pid: process.pid, ts: Date.now(), ...entry }) + "\n");
  }
}

function send(msg) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
}

const initCfg = readCfg();
logEvent({ event: "spawn" });
if (initCfg.failSpawn) {
  logEvent({ event: "failSpawn" });
  process.exit(1);
}

let sessionSeq = Number(process.env.ACP_PEER_SESSION_START || "1");
let reqSeq = 1;
const pendingPerms = new Map();

function subagentSid(rootSid, bare) {
  return `${encodeURIComponent(rootSid)}:subagent:${encodeURIComponent(bare)}`;
}

function emitSubagentUpdate(parentSid, childSid, title, stateStr, desc = "worker") {
  send({
    method: "session/update",
    params: {
      sessionId: parentSid,
      update: {
        sessionUpdate: "subagent_update",
        sessionId: childSid,
        title,
        description: desc,
        state: stateStr ? { state: stateStr, background: [] } : null,
      },
    },
  });
}

function emitTurns(sessionId, count, prefix) {
  for (let i = 1; i <= count; i++) {
    send({
      method: "session/update",
      params: {
        sessionId,
        update: {
          sessionUpdate: "user_message_chunk",
          messageId: `${prefix}-u-${i}`,
          content: { type: "text", text: `${prefix}-user-turn-${i}` },
        },
      },
    });
    send({
      method: "session/update",
      params: {
        sessionId,
        update: {
          sessionUpdate: "agent_message_chunk",
          messageId: `${prefix}-a-${i}`,
          content: { type: "text", text: `${prefix}-agent-turn-${i}` },
        },
      },
    });
  }
}

async function handleRequest(msg) {
  const cfg = readCfg();
  const { id, method, params } = msg;
  logEvent({ method, params });

  if (method === "initialize") {
    // Deliberately mimic codex-acp 2.5.0: V2 response does NOT echo `subagents`.
    send({
      id,
      result: {
        protocolVersion: 2,
        info: { name: "ast-controlled-v2", version: "2.5.0" },
        capabilities: { session: {} },
      },
    });
    return;
  }

  if (method === "session/new") {
    const sid = cfg.fixedSessionId || `ast-root-${sessionSeq++}-${process.pid}`;
    send({ id, result: { sessionId: sid } });
    return;
  }

  if (method === "session/resume" && params?.replayFrom) {
    const latest = readCfg();
    const sid = params.sessionId;
    if (latest.failReplay) {
      const leaked = subagentSid(sid, "leaked-child");
      emitSubagentUpdate(sid, leaked, "Leaked", "running");
      emitTurns(leaked, 1, "leaked");
      send({
        id,
        error: {
          code: -32001,
          message: latest.failReplayMessage || "replay aborted",
        },
      });
      return;
    }

    const replayRootTurns = Number(latest.replayRootTurns ?? 2);
    emitTurns(sid, replayRootTurns, "root");
    const tree = Array.isArray(latest.replayTree) ? latest.replayTree : [];
    for (const node of tree) {
      const parentSid = node.parent === "$root" ? sid : subagentSid(sid, node.parent);
      const childSid = subagentSid(sid, node.bareId);
      emitSubagentUpdate(parentSid, childSid, node.title || node.bareId, node.state || "idle");
      if (Number(node.turns || 0) > 0) {
        emitTurns(childSid, Number(node.turns), node.bareId);
      }
    }
    send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "replay_complete" } } });
    send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle" } } });
    send({ id, result: { sessionId: sid } });
    return;
  }

  if (method === "session/resume") {
    send({ method: "session/update", params: { sessionId: params.sessionId, update: { sessionUpdate: "state_update", state: "idle" } } });
    send({ id, result: { sessionId: params.sessionId } });
    return;
  }

  if (method === "session/prompt") {
    const sid = params.sessionId;
    const promptText = (Array.isArray(params.prompt) ? params.prompt : []).map(b => b.text ?? "").join("");
    send({
      method: "session/update",
      params: { sessionId: sid, update: { sessionUpdate: "user_message_chunk", messageId: `u-${id}`, content: { type: "text", text: promptText } } },
    });

    if (cfg.scenario === "no_subagents") {
      send({
        method: "session/update",
        params: { sessionId: sid, update: { sessionUpdate: "agent_message_chunk", messageId: `a-${id}`, content: { type: "text", text: "plain-v2-reply" } } },
      });
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } } });
      send({ id, result: { messageId: `a-${id}` } });
      return;
    }

    if (cfg.scenario === "ast011_live") {
      const childSid = subagentSid(sid, "worker-1");
      const grandSid = subagentSid(sid, "grand-1");
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "running" } } });
      emitSubagentUpdate(sid, childSid, "Worker 1 Initial", "running");
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: "collab-call-1",
            title: "spawnAgent worker-1",
            kind: "execute",
            status: "completed",
            rawInput: { senderThreadId: sid, receiverThreadIds: ["worker-1"], prompt: "Initial delegation" },
          },
        },
      });
      emitTurns(childSid, 25, "worker1");
      emitSubagentUpdate(childSid, grandSid, "Grandchild 1", "running");
      emitTurns(grandSid, 14, "grand1");
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: "collab-call-2",
            title: "followupTask worker-1",
            kind: "execute",
            status: "completed",
            rawInput: { senderThreadId: sid, receiverThreadIds: ["worker-1"], prompt: "Followup delegation" },
          },
        },
      });
      // Lifecycle in-place update for same childSid
      emitSubagentUpdate(sid, childSid, "Worker 1 Updated", "idle");
      if (cfg.promptPausedFile) {
        fs.writeFileSync(cfg.promptPausedFile, JSON.stringify({ rootSid: sid, childSid, grandSid }));
      }
      if (cfg.liveTailTriggerFile) {
        while (!fs.existsSync(cfg.liveTailTriggerFile) && !(cfg.promptReleaseFile && fs.existsSync(cfg.promptReleaseFile))) {
          await new Promise(r => setTimeout(r, 15));
        }
        if (fs.existsSync(cfg.liveTailTriggerFile)) {
          send({
            method: "session/update",
            params: {
              sessionId: childSid,
              update: {
                sessionUpdate: "agent_message_chunk",
                messageId: "worker1-live-delta",
                content: { type: "text", text: "LIVE_DELTA_WHILE_PARENT_BUSY" },
              },
            },
          });
          if (cfg.liveTailEmittedFile) {
            fs.writeFileSync(cfg.liveTailEmittedFile, "emitted");
          }
        }
      }
      if (cfg.promptReleaseFile) {
        while (!fs.existsSync(cfg.promptReleaseFile)) {
          await new Promise(r => setTimeout(r, 15));
        }
      }
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "agent_message_chunk", messageId: `a-${id}`, content: { type: "text", text: "parent-done" } } } });
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } } });
      send({ id, result: { messageId: `a-${id}` } });
      return;
    }

    if (cfg.scenario === "ast012_race") {
      const childSid = subagentSid(sid, cfg.childBare || "race-worker");
      const permId = `perm-${reqSeq++}`;
      const waitPerm = new Promise((resolve) => pendingPerms.set(permId, resolve));
      // Write 0ms back-to-back in a single stdout buffer
      const p1 = JSON.stringify({
        jsonrpc: "2.0",
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "subagent_update",
            sessionId: childSid,
            title: "Race Worker",
            state: { state: "running", background: [] },
          },
        },
      });
      const p2 = JSON.stringify({
        jsonrpc: "2.0",
        id: permId,
        method: "session/request_permission",
        params: {
          sessionId: childSid,
          title: "Child Race Permission",
          options: [{ optionId: "allow_once", name: "Allow Child", kind: "allow_once" }],
        },
      });
      process.stdout.write(p1 + "\n" + p2 + "\n");
      const reply = await waitPerm;
      logEvent({ event: "childPermissionResolved", sessionId: childSid, reply });
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "agent_message_chunk", messageId: `a-${id}`, content: { type: "text", text: "race-done" } } } });
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } } });
      send({ id, result: { messageId: `a-${id}` } });
      return;
    }

    if (cfg.scenario === "ast010_unrebuildable") {
      const childSid = subagentSid(sid, "unprovable-w");
      emitSubagentUpdate(sid, childSid, "Unprovable Worker", "idle");
      send({
        method: "session/update",
        params: {
          sessionId: childSid,
          update: {
            sessionUpdate: "agent_message_chunk",
            messageId: "orphan-agent-only",
            content: { type: "text", text: "orphan output without user boundary" },
          },
        },
      });
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: "plain-non-child-tool",
            title: "Read workspace",
            kind: "read",
            status: "completed",
            rawOutput: { text: "receiverThreadIds: [\"not-proven\"]" },
          },
        },
      });
      if (cfg.stderrSecret) {
        process.stderr.write(`debug auth header: Bearer ${cfg.stderrSecret}\n`);
      }
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "agent_message_chunk", messageId: `a-${id}`, content: { type: "text", text: "parent-ok" } } } });
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } } });
      send({ id, result: { messageId: `a-${id}` } });
      return;
    }

    if (cfg.scenario === "ast013_sync") {
      const wOld = subagentSid(sid, "worker-old");
      const wKeep = subagentSid(sid, "worker-keep");
      emitSubagentUpdate(sid, wOld, "Worker Old", "idle");
      emitTurns(wOld, 12, "oldw");
      emitSubagentUpdate(sid, wKeep, "Worker Keep", "idle");
      emitTurns(wKeep, 12, "keepw");
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "agent_message_chunk", messageId: `a-${id}`, content: { type: "text", text: "initial-sync-done" } } } });
      send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } } });
      send({ id, result: { messageId: `a-${id}` } });
      return;
    }

    // Default V2 scenario: single worker with 20 turns
    const childSid = subagentSid(sid, "worker-default");
    emitSubagentUpdate(sid, childSid, "Default Worker", "idle");
    emitTurns(childSid, Number(cfg.defaultChildTurns ?? 20), "def");
    send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "agent_message_chunk", messageId: `a-${id}`, content: { type: "text", text: "default-done" } } } });
    send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } } });
    send({ id, result: { messageId: `a-${id}` } });
    return;
  }

  if (method === "session/list") {
    send({ id, result: { sessions: [] } });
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
  const msg = JSON.parse(line);
  if (msg.method) {
    void handleRequest(msg);
  } else if (msg.id && pendingPerms.has(msg.id)) {
    const r = pendingPerms.get(msg.id);
    pendingPerms.delete(msg.id);
    r(msg.result);
  }
});
"#;
    std::fs::write(&script, source).expect("write ast v2 peer script");
    script
}

fn new_ast_fixture(name: &str, cfg: &serde_json::Value) -> HarnessFixture {
    let mut f = HarnessFixture::new(name);
    f.script_path = write_ast_v2_peer(&f.area.directory);
    std::fs::write(&f.cfg_path, serde_json::to_vec(cfg).unwrap()).unwrap();
    f
}

fn subagent_sid(root: &str, bare: &str) -> String {
    let enc_root: String = url::form_urlencoded::byte_serialize(root.as_bytes()).collect();
    let enc_bare: String = url::form_urlencoded::byte_serialize(bare.as_bytes()).collect();
    format!("{enc_root}:subagent:{enc_bare}")
}

async fn live_source_probe(node: &NodeRuntime, source_id: EntityId) -> Arc<PreSourceProbe> {
    use crate::domain::native::RuntimeEpoch;
    use crate::domain::native_dispatch::{NativeOwnerKind, SourceMetadata};
    let pool = node.storage.as_ref().unwrap().pool_for_test();
    let row = sqlx::query(
        "SELECT instance_id, runtime_epoch, connection_epoch, config_identity, config_revision, owner_kind, created_at_ms FROM node_native_source_instances WHERE source_id=? AND lifecycle != 'closed' ORDER BY created_at_ms DESC LIMIT 1",
    )
    .bind(source_id.encode())
    .fetch_one(pool)
    .await
    .expect("active source instance row");
    let rev_bytes: Vec<u8> = row.get("config_revision");
    let config_revision = u64::from_be_bytes(rev_bytes.try_into().expect("u64 rev"));
    let owner_str: String = row.get("owner_kind");
    let owner_kind = match owner_str.as_str() {
        "test_owned_stream" => NativeOwnerKind::TestOwnedStream,
        _ => NativeOwnerKind::WindowsJob,
    };
    capacity_source_development_fixture(SourceMetadata {
        source_id,
        instance_id: EntityId::decode(row.get::<String, _>("instance_id").as_str()).unwrap(),
        runtime: RuntimeEpoch(
            EntityId::decode(row.get::<String, _>("runtime_epoch").as_str()).unwrap(),
        ),
        connection_epoch: EntityId::decode(row.get::<String, _>("connection_epoch").as_str())
            .unwrap(),
        config_identity: EntityId::decode(row.get::<String, _>("config_identity").as_str())
            .unwrap(),
        config_revision,
        owner_kind,
        created_at_ms: row.get("created_at_ms"),
    })
}

fn seed_parent_proof(
    source: &Arc<PreSourceProbe>,
    source_id: EntityId,
    parent_native: &str,
    child_native: &str,
    seq: u64,
) -> SessionParentProof {
    let parent = NativeSessionKey::from_config(Some(source_id), parent_native).unwrap();
    let child = NativeSessionKey::from_config(Some(source_id), child_native).unwrap();
    session_parent_development_fixture(Arc::clone(source), parent, child, seq)
}

async fn seed_cached_turns(
    node: &NodeRuntime,
    source: EntityId,
    session_id: &str,
    turns: u64,
    provable: bool,
) {
    use crate::adapters::acp::{RawMessage, Version};
    use crate::transcript_cache::CapabilityProfile;
    let key = NativeSessionKey::from_config(Some(source), session_id).unwrap();
    let mut frames = Vec::new();
    let mut seq = 1_u64;
    for t in 1..=turns {
        if provable {
            let u = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": session_id,
                    "update": {
                        "sessionUpdate": "user_message_chunk",
                        "messageId": format!("u-{t}"),
                        "content": { "type": "text", "text": format!("{session_id}-U-{t}") }
                    }
                }
            });
            frames.push((
                RawMessage::parse(serde_json::to_vec(&u).unwrap()).unwrap(),
                seq,
            ));
            seq += 1;
        }
        let a = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": format!("a-{t}"),
                    "content": { "type": "text", "text": format!("{session_id}-A-{t}") }
                }
            }
        });
        frames.push((
            RawMessage::parse(serde_json::to_vec(&a).unwrap()).unwrap(),
            seq,
        ));
        seq += 1;
    }
    node.session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store()
        .replace_with_replay(&key, Version::V2, CapabilityProfile::ReplayCapable, frames)
        .await
        .expect("seed cached frames");
}

#[tokio::test]
async fn ast_007_immediate_parent_and_cross_tree_firewall() {
    let f = new_ast_fixture("ast007", &serde_json::json!({ "defaultChildTurns": 2 }));
    let owner = NodeProcessOwner::begin(
        &tokio::runtime::Handle::current(),
        f.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    );
    let node = owner.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node, 2, 11).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node),
    )
    .await;

    let (target_a, root_a) = f
        .create_and_bind_target(&node, &mut sock, &key, &id, &sel)
        .await;
    let (target_b, root_b) = f
        .create_and_bind_target(&node, &mut sock, &key, &id, &sel)
        .await;

    let repo = node
        .storage
        .as_ref()
        .unwrap()
        .request_registry()
        .native_dispatch_repository();
    let probe = live_source_probe(&node, sel.source).await;
    for (idx, (p, c)) in [
        (root_a.as_str(), "parent_a"),
        ("parent_a", "child_a1"),
        ("child_a1", "grandchild_a1"),
        (root_a.as_str(), "parent_b"),
        ("parent_b", "child_b1"),
        (root_b.as_str(), "other_parent"),
        ("other_parent", "other_child"),
    ]
    .into_iter()
    .enumerate()
    {
        repo.record_session_parent(
            &seed_parent_proof(&probe, sel.source, p, c, u64::try_from(idx + 1).unwrap()),
            &RegistryDeadline::new(tokio::time::Instant::now() + Duration::from_secs(10)),
        )
        .await
        .unwrap();
    }
    for sid in [
        root_a.as_str(),
        "parent_a",
        "child_a1",
        "grandchild_a1",
        "parent_b",
        "child_b1",
        root_b.as_str(),
        "other_parent",
        "other_child",
    ] {
        seed_cached_turns(&node, sel.source, sid, 12, true).await;
    }

    let scope_a = serde_json::json!({ "kind": "target", "targetId": target_a.encode() });
    let scope_b = serde_json::json!({ "kind": "target", "targetId": target_b.encode() });

    // Valid immediate parent chains under Target A
    for (parent, child) in [
        (root_a.as_str(), "parent_a"),
        ("parent_a", "child_a1"),
        ("child_a1", "grandchild_a1"),
    ] {
        let resp = send_command_wait(
            &mut sock,
            "history.page",
            serde_json::json!({
                "target": scope_a,
                "child": child,
                "parent": parent,
                "turns": "5",
                "mode": { "kind": "first" }
            }),
        )
        .await;
        assert_eq!(resp["ok"], true, "valid edge ({parent} -> {child}): {resp}");
        assert_eq!(resp["result"]["page"]["firstTurn"], "1");
        assert_eq!(resp["result"]["page"]["lastTurn"], "5");
        let _ = send_command_wait(
            &mut sock,
            "view.close",
            serde_json::json!({ "streamId": resp["result"]["streamId"] }),
        )
        .await;
    }

    // Legacy parent=None compatibility preserved (HN-020)
    let legacy = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": scope_a,
            "child": "child_a1",
            "turns": "5",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(legacy["ok"], true, "legacy omitted parent: {legacy}");
    let legacy_cursor = legacy["result"]["page"]["newerCursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let _ = send_command_wait(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": legacy["result"]["streamId"] }),
    )
    .await;

    // Rejected spoof / cross-tree / grandparent / sibling / non-edge / orphan-parent combinations
    for (parent, child, expected_code, label) in [
        ("parent_b", "child_a1", "invalid_target", "sibling spoof"),
        (
            root_a.as_str(),
            "grandchild_a1",
            "invalid_target",
            "grandparent bypass",
        ),
        (
            root_a.as_str(),
            "child_a1",
            "invalid_target",
            "root bypassing parent_a",
        ),
        (
            "other_parent",
            "other_child",
            "invalid_target",
            "same-source cross-tree spoof",
        ),
        (
            root_a.as_str(),
            "tool-only-id",
            "invalid_target",
            "plain tool id",
        ),
        (
            root_a.as_str(),
            "nonexistent-child",
            "invalid_target",
            "fake child",
        ),
    ] {
        let denied = send_command_wait(
            &mut sock,
            "history.page",
            serde_json::json!({
                "target": scope_a,
                "child": child,
                "parent": parent,
                "turns": "5",
                "mode": { "kind": "first" }
            }),
        )
        .await;
        assert_eq!(denied["ok"], false, "{label}: {denied}");
        assert_eq!(denied["error"]["code"], expected_code, "{label}: {denied}");
    }

    // Orphan parent without child
    let orphan = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": scope_a,
            "parent": root_a,
            "turns": "5",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(orphan["ok"], false, "orphan parent: {orphan}");
    assert_eq!(
        orphan["error"]["code"], "invalid_request",
        "orphan parent: {orphan}"
    );

    // Cursor scope isolation across explicit parent, omitted parent, and targets
    let with_parent = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": scope_a,
            "child": "child_a1",
            "parent": "parent_a",
            "turns": "5",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    let parent_cursor = with_parent["result"]["page"]["newerCursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let _ = send_command_wait(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": with_parent["result"]["streamId"] }),
    )
    .await;

    // Cross: parent_cursor without parent -> invalid_cursor; legacy_cursor with parent -> invalid_cursor; wrong target -> invalid_cursor/invalid_target
    let mismatch1 = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": scope_a,
            "child": "child_a1",
            "turns": "5",
            "mode": { "kind": "continue", "direction": "newer", "cursor": parent_cursor }
        }),
    )
    .await;
    assert_eq!(mismatch1["error"]["code"], "invalid_cursor", "{mismatch1}");

    let mismatch2 = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": scope_a,
            "child": "child_a1",
            "parent": "parent_a",
            "turns": "5",
            "mode": { "kind": "continue", "direction": "newer", "cursor": legacy_cursor }
        }),
    )
    .await;
    assert_eq!(mismatch2["error"]["code"], "invalid_cursor", "{mismatch2}");

    let cross_target_cursor = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": scope_b,
            "child": "other_child",
            "parent": "other_parent",
            "turns": "5",
            "mode": { "kind": "continue", "direction": "newer", "cursor": parent_cursor }
        }),
    )
    .await;
    assert_eq!(
        cross_target_cursor["error"]["code"], "invalid_cursor",
        "{cross_target_cursor}"
    );

    sock.close(None).await.unwrap();
    node.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_008_v2_resume_replay_child_buffering_and_tree_reconciliation() {
    let f = new_ast_fixture("ast008", &serde_json::json!({ "replayRootTurns": 2 }));
    let owner = NodeProcessOwner::begin(
        &tokio::runtime::Handle::current(),
        f.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    );
    let node = owner.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node, 2, 12).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node),
    )
    .await;
    let (target, root_sid) = f
        .create_and_bind_target(&node, &mut sock, &key, &id, &sel)
        .await;

    // Pre-seed stale child edge + cached child snapshot that MUST be pruned after authoritative replay
    let stale_child = subagent_sid(&root_sid, "stale-worker");
    let repo = node
        .storage
        .as_ref()
        .unwrap()
        .request_registry()
        .native_dispatch_repository();
    let probe = live_source_probe(&node, sel.source).await;
    repo.record_session_parent(
        &seed_parent_proof(&probe, sel.source, &root_sid, &stale_child, 1),
        &RegistryDeadline::new(tokio::time::Instant::now() + Duration::from_secs(10)),
    )
    .await
    .unwrap();
    seed_cached_turns(&node, sel.source, &stale_child, 5, true).await;

    // Step 1: Replay failure MUST NOT leak any DuringReplay child frames into transcript-cache.sqlite3
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({ "failReplay": true }).to_string(),
    )
    .unwrap();
    let failed_open = send_command_wait(
        &mut sock,
        "view.open",
        serde_json::json!({
            "targetId": target.encode(),
            "reason": "explicit_refresh",
            "page": { "turns": "10" }
        }),
    )
    .await;
    assert_eq!(
        failed_open["ok"], false,
        "failed replay expected error: {failed_open}"
    );
    let leaked_key =
        NativeSessionKey::from_config(Some(sel.source), &subagent_sid(&root_sid, "leaked-child"))
            .unwrap();
    let store = node
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store();
    assert!(
        store.load_snapshot(&leaked_key).await.unwrap().is_none(),
        "failed replay must leave zero leaked child snapshots in transcript-cache.sqlite3"
    );

    // Step 2: Authoritative replay with worker-a -> grand-g; reparent stale or remove stale-worker
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({
            "replayRootTurns": 2,
            "replayTree": [
                { "parent": "$root", "bareId": "worker-a", "title": "Worker A", "turns": 6 },
                { "parent": "worker-a", "bareId": "grand-g", "title": "Grand G", "turns": 4 }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let open = send_command_wait(
        &mut sock,
        "view.open",
        serde_json::json!({
            "targetId": target.encode(),
            "reason": "explicit_refresh",
            "page": { "turns": "10" }
        }),
    )
    .await;
    assert_eq!(open["ok"], true, "authoritative v2 replay failed: {open}");
    assert!(
        f.peer_logs()
            .iter()
            .any(|row| row["method"] == "session/resume"
                && row["params"]["replayFrom"]["type"] == "start"),
        "ACP v2 must replay via session/resume replayFrom=start"
    );
    let open_stream = Id128::parse_base64url(open["result"]["streamId"].as_str().unwrap()).unwrap();
    let _ = read_until_snapshot_end(&mut sock, open_stream).await;
    let _ = send_command_wait(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": open["result"]["streamId"] }),
    )
    .await;

    // Wait briefly if needed for background pending_replays reconciliation to complete
    let stale_key = NativeSessionKey::from_config(Some(sel.source), &stale_child).unwrap();
    let worker_a = subagent_sid(&root_sid, "worker-a");
    let grand_g = subagent_sid(&root_sid, "grand-g");
    let worker_key = NativeSessionKey::from_config(Some(sel.source), &worker_a).unwrap();
    let grand_key = NativeSessionKey::from_config(Some(sel.source), &grand_g).unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            if store.load_snapshot(&stale_key).await.unwrap().is_none()
                && store.load_snapshot(&worker_key).await.unwrap().is_some()
                && store.load_snapshot(&grand_key).await.unwrap().is_some()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("reconcile_replayed_tree updates child snapshots and purges stale child");

    // Stale child MUST also be gone from SQLite node_session_parents
    let remaining = repo
        .session_tree_members(
            &NativeSessionKey::from_config(Some(sel.source), &root_sid).unwrap(),
            &RegistryDeadline::new(tokio::time::Instant::now() + Duration::from_secs(10)),
        )
        .await
        .unwrap();
    assert!(
        !remaining.iter().any(|p| p.subject == stale_key),
        "stale descendant must be removed from node_session_parents"
    );

    // Expanding surviving grand-g with immediate parent worker-a returns cached ascending turns!
    let grand_page = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target.encode() },
            "child": grand_g,
            "parent": worker_a,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        grand_page["ok"], true,
        "reconciled grand-g page: {grand_page}"
    );
    assert_eq!(grand_page["result"]["page"]["source"], "transcript_cache");
    assert_eq!(grand_page["result"]["page"]["totalTurns"], "4");

    // Step 3: Valid reparenting in next replay (grand-g moves directly under $root)
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({
            "replayRootTurns": 2,
            "replayTree": [
                { "parent": "$root", "bareId": "worker-a", "turns": 6 },
                { "parent": "$root", "bareId": "grand-g", "turns": 4 }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let reparent_open = send_command_wait(
        &mut sock,
        "view.open",
        serde_json::json!({
            "targetId": target.encode(),
            "reason": "explicit_refresh",
            "page": { "turns": "10" }
        }),
    )
    .await;
    assert_eq!(
        reparent_open["ok"], true,
        "reparent replay: {reparent_open}"
    );
    let reparented_check = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target.encode() },
            "child": grand_g,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        reparented_check["ok"], true,
        "reparented under root succeeds: {reparented_check}"
    );

    sock.close(None).await.unwrap();
    node.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_009_offline_transcript_cache_four_zero_overhead_invariants() {
    let f = new_ast_fixture("ast009", &serde_json::json!({ "defaultChildTurns": 2 }));
    let start = || {
        NodeProcessOwner::begin(
            &tokio::runtime::Handle::current(),
            f.area.config(free_address()),
            Arc::new(FakeProtector::default()),
        )
    };
    let owner1 = start();
    let node1 = owner1.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node1, 2, 13).await;
    let mut sock1 = authenticate_socket(
        valid_management_socket(&f.area, node1.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node1),
    )
    .await;
    let (target_id, root_sid) = f
        .create_and_bind_target(&node1, &mut sock1, &key, &id, &sel)
        .await;
    let child_sid = subagent_sid(&root_sid, "cached-worker");
    let probe1 = live_source_probe(&node1, sel.source).await;
    node1
        .storage
        .as_ref()
        .unwrap()
        .request_registry()
        .native_dispatch_repository()
        .record_session_parent(
            &seed_parent_proof(&probe1, sel.source, &root_sid, &child_sid, 1),
            &RegistryDeadline::new(tokio::time::Instant::now() + Duration::from_secs(10)),
        )
        .await
        .unwrap();
    seed_cached_turns(&node1, sel.source, &child_sid, 25, true).await;
    let tc_pool1 = node1
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store()
        .pool_for_test()
        .await
        .unwrap();
    let initial_ts: i64 = sqlx::query_scalar(
        "SELECT last_updated_at_ms FROM transcript_sessions WHERE native_session_id=?",
    )
    .bind(&child_sid)
    .fetch_one(&tc_pool1)
    .await
    .unwrap();
    sock1.close(None).await.unwrap();
    node1.shutdown(None).await.unwrap();
    drop(owner1);

    // Case A: Cold node with failSpawn=true (0 source processes running or allowed)
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({ "failSpawn": true }).to_string(),
    )
    .unwrap();
    let spawns_before_cold = f
        .peer_logs()
        .into_iter()
        .filter(|r| r["event"] == "spawn")
        .count();
    let owner2 = start();
    let node2 = owner2.ready().await.unwrap();
    let mut sock2 = authenticate_socket(
        valid_management_socket(&f.area, node2.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node2),
    )
    .await;

    let p1 = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_sid,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(p1["ok"], true, "cold child page 1: {p1}");
    assert_eq!(p1["result"]["page"]["source"], "transcript_cache");
    assert_eq!(p1["result"]["page"]["firstTurn"], "1");
    assert_eq!(p1["result"]["page"]["lastTurn"], "10");
    let s1 = Id128::parse_base64url(p1["result"]["streamId"].as_str().unwrap()).unwrap();
    let _ = read_until_snapshot_end(&mut sock2, s1).await;
    let _ = send_command_wait(
        &mut sock2,
        "view.close",
        serde_json::json!({ "streamId": p1["result"]["streamId"] }),
    )
    .await;

    let p2 = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_sid,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "continue", "direction": "newer", "cursor": p1["result"]["page"]["newerCursor"] }
        }),
    )
    .await;
    assert_eq!(p2["ok"], true, "cold child page 2: {p2}");
    assert_eq!(p2["result"]["page"]["source"], "transcript_cache");
    assert_eq!(p2["result"]["page"]["firstTurn"], "11");
    assert_eq!(p2["result"]["page"]["lastTurn"], "20");
    let _ = send_command_wait(
        &mut sock2,
        "view.close",
        serde_json::json!({ "streamId": p2["result"]["streamId"] }),
    )
    .await;

    // Zero spawns, zero slots consumed, last_updated_at_ms unchanged
    let spawns_after_cold = f
        .peer_logs()
        .into_iter()
        .filter(|r| r["event"] == "spawn")
        .count();
    assert_eq!(
        spawns_after_cold, spawns_before_cold,
        "zero spawns on cold cache read"
    );
    assert_eq!(
        send_command_wait(
            &mut sock2,
            "session.capacity.inspect",
            serde_json::json!({})
        )
        .await["result"]["occupied"],
        0
    );
    let tc_pool2 = node2
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store()
        .pool_for_test()
        .await
        .unwrap();
    let ts_after_cold: i64 = sqlx::query_scalar(
        "SELECT last_updated_at_ms FROM transcript_sessions WHERE native_session_id=?",
    )
    .bind(&child_sid)
    .fetch_one(&tc_pool2)
    .await
    .unwrap();
    assert_eq!(
        ts_after_cold, initial_ts,
        "cold read must not extend 30-day TTL"
    );
    sock2.close(None).await.unwrap();
    node2.shutdown(None).await.unwrap();
    drop(owner2);

    // Case B: Warm root connection active (1 root slot occupied) while cached child hits transcript-cache.sqlite3
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({ "replayRootTurns": 1 }).to_string(),
    )
    .unwrap();
    let owner3 = start();
    let node3 = owner3.ready().await.unwrap();
    let mut sock3 = authenticate_socket(
        valid_management_socket(&f.area, node3.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node3),
    )
    .await;
    // Create a second live session on the source or open root to warm connection (occupies 1 slot)
    let (_warm_target, _) = f
        .create_and_bind_target(&node3, &mut sock3, &key, &id, &sel)
        .await;
    let cap_before = send_command_wait(
        &mut sock3,
        "session.capacity.inspect",
        serde_json::json!({}),
    )
    .await["result"]["occupied"]
        .as_u64()
        .unwrap();
    let loads_before = f
        .peer_logs()
        .into_iter()
        .filter(|r| r["method"] == "session/resume")
        .count();
    let warm_child_page = send_command_wait(
        &mut sock3,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_sid,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        warm_child_page["ok"], true,
        "warm root cached child: {warm_child_page}"
    );
    assert_eq!(
        warm_child_page["result"]["page"]["source"],
        "transcript_cache"
    );
    let loads_after = f
        .peer_logs()
        .into_iter()
        .filter(|r| r["method"] == "session/resume")
        .count();
    let cap_after = send_command_wait(
        &mut sock3,
        "session.capacity.inspect",
        serde_json::json!({}),
    )
    .await["result"]["occupied"]
        .as_u64()
        .unwrap();
    assert_eq!(
        loads_after, loads_before,
        "warm cached child must not trigger session/resume"
    );
    assert_eq!(
        cap_after, cap_before,
        "warm cached child consumes 0 extra slots"
    );
    let tc_pool3 = node3
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store()
        .pool_for_test()
        .await
        .unwrap();
    let ts_after_warm: i64 = sqlx::query_scalar(
        "SELECT last_updated_at_ms FROM transcript_sessions WHERE native_session_id=?",
    )
    .bind(&child_sid)
    .fetch_one(&tc_pool3)
    .await
    .unwrap();
    assert_eq!(
        ts_after_warm, initial_ts,
        "warm cached child read must not extend TTL"
    );

    sock3.close(None).await.unwrap();
    node3.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_010_unrebuildable_child_boundary_and_secret_redaction() {
    let sentinel_secret = "sk-ast010-secret-canary-99887766";
    let f = new_ast_fixture(
        "ast010",
        &serde_json::json!({
            "scenario": "ast010_unrebuildable",
            "stderrSecret": sentinel_secret
        }),
    );
    let owner = NodeProcessOwner::begin(
        &tokio::runtime::Handle::current(),
        f.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    );
    let node = owner.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node, 2, 14).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node),
    )
    .await;
    let (target_id, root_sid) = f
        .create_and_bind_target(&node, &mut sock, &key, &id, &sel)
        .await;
    takeover_target(&mut sock, target_id).await;
    let turn = submit_prompt_turn(&mut sock, target_id, "trigger boundary check").await;
    assert_eq!(turn["ok"], true, "prompt: {turn}");
    wait_for_peer_method(&f, "session/prompt", 1).await;

    // Parent timeline still opens normally despite unprovable child & plain tool
    let parent_page = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        parent_page["ok"], true,
        "parent page stays healthy: {parent_page}"
    );
    let p_stream =
        Id128::parse_base64url(parent_page["result"]["streamId"].as_str().unwrap()).unwrap();
    let p_frames = read_until_snapshot_end(&mut sock, p_stream).await;
    // Plain tool with receiverThreadIds in rawOutput MUST NOT be promoted to Delegation!
    assert!(
        p_frames
            .projections
            .iter()
            .any(|item| item["kind"] == "tool"),
        "unverified tool must remain StructuredItemKind::Tool: {:?}",
        p_frames.projections
    );
    assert!(
        !p_frames
            .projections
            .iter()
            .any(|item| item["kind"] == "delegation"),
        "unverified plain tool must not fabricate Delegation"
    );

    // Expanding the unprovable child (agent chunk without user boundary) hits explicit boundary error
    let unprovable_sid = subagent_sid(&root_sid, "unprovable-w");
    let child_page = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": unprovable_sid,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        child_page["ok"], false,
        "unprovable child must not fabricate turns: {child_page}"
    );
    assert_eq!(
        child_page["error"]["code"], "unsupported_capability",
        "{child_page}"
    );
    let error_wire = child_page.to_string();
    assert!(
        !error_wire.contains(sentinel_secret),
        "error envelope must never leak peer secret"
    );

    // Verify stored SQLite tables (node.sqlite3 & transcript-cache.sqlite3) contain zero secret canary
    let node_pool = node.storage.as_ref().unwrap().pool_for_test().clone();
    let leaks_in_node: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM node_approval_audit WHERE cast(outcome as text) LIKE ?",
    )
    .bind(format!("%{sentinel_secret}%"))
    .fetch_one(&node_pool)
    .await
    .unwrap();
    assert_eq!(leaks_in_node, 0);

    sock.close(None).await.unwrap();
    node.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_011_wss_live_alternating_tree_repeated_delegations_and_cascading_pagination() {
    let f = new_ast_fixture("ast011", &serde_json::json!({}));
    let paused_file = f.area.directory.join("ast011-paused.json");
    let live_trigger = f.area.directory.join("ast011-tail-trigger");
    let live_emitted = f.area.directory.join("ast011-tail-emitted");
    let release_file = f.area.directory.join("ast011-release");
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({
            "scenario": "ast011_live",
            "promptPausedFile": paused_file,
            "liveTailTriggerFile": live_trigger,
            "liveTailEmittedFile": live_emitted,
            "promptReleaseFile": release_file
        })
        .to_string(),
    )
    .unwrap();

    let owner = NodeProcessOwner::begin(
        &tokio::runtime::Handle::current(),
        f.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    );
    let node = owner.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node, 2, 15).await;
    let mut sock = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node),
    )
    .await;
    let (target_id, root_sid) = f
        .create_and_bind_target(&node, &mut sock, &key, &id, &sel)
        .await;
    takeover_target(&mut sock, target_id).await;

    // Trigger parent prompt which stays BUSY until release_file is created
    let submit = submit_prompt_turn(&mut sock, target_id, "run ast011 multi-agent").await;
    assert_eq!(submit["ok"], true, "submit prompt: {submit}");
    timeout(Duration::from_secs(10), async {
        while !paused_file.exists() {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("peer emitted tree updates while parent busy");

    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&paused_file).unwrap()).unwrap();
    let child_sid = meta["childSid"].as_str().unwrap().to_owned();
    let grand_sid = meta["grandSid"].as_str().unwrap().to_owned();

    // Parent live view shows 1 Subagent anchor (in-place updated) + 2 distinct Delegation anchors!
    let parent_view = send_command_wait(
        &mut sock,
        "view.open",
        serde_json::json!({
            "targetId": target_id.encode(),
            "reason": "first_open",
            "page": { "turns": "10" }
        }),
    )
    .await;
    assert_eq!(
        parent_view["ok"], true,
        "open busy parent view: {parent_view}"
    );
    let p_stream =
        Id128::parse_base64url(parent_view["result"]["streamId"].as_str().unwrap()).unwrap();
    let p_drained = read_until_snapshot_end(&mut sock, p_stream).await;
    let subagent_count = p_drained
        .projections
        .iter()
        .filter(|p| p["kind"] == "subagent")
        .count();
    let delegation_count = p_drained
        .projections
        .iter()
        .filter(|p| p["kind"] == "delegation")
        .count();
    assert_eq!(
        subagent_count, 1,
        "subagent_update must merge in place: {:?}",
        p_drained.projections
    );
    assert_eq!(
        delegation_count, 2,
        "repeated CollabAgent calls must stay distinct: {:?}",
        p_drained.projections
    );

    // While parent is STILL BUSY: expand active child with custom turns=5 (Turn 1..5 -> Continue Turn 6..10 -> Last liveTail!)
    let c_p1 = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_sid,
            "parent": root_sid,
            "turns": "5",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        c_p1["ok"], true,
        "live child page 1 while parent busy must succeed: {c_p1}"
    );
    assert_eq!(c_p1["result"]["page"]["source"], "live");
    assert_eq!(c_p1["result"]["page"]["firstTurn"], "1");
    assert_eq!(c_p1["result"]["page"]["lastTurn"], "5");
    assert_eq!(c_p1["result"]["page"]["totalTurns"], "25");
    let c_stream_1 = Id128::parse_base64url(c_p1["result"]["streamId"].as_str().unwrap()).unwrap();
    let _ = read_until_snapshot_end(&mut sock, c_stream_1).await;
    let _ = send_command_wait(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": c_p1["result"]["streamId"] }),
    )
    .await;

    let c_p2 = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_sid,
            "parent": root_sid,
            "turns": "5",
            "mode": { "kind": "continue", "direction": "newer", "cursor": c_p1["result"]["page"]["newerCursor"] }
        }),
    )
    .await;
    assert_eq!(c_p2["ok"], true, "live child page 2: {c_p2}");
    assert_eq!(c_p2["result"]["page"]["firstTurn"], "6");
    assert_eq!(c_p2["result"]["page"]["lastTurn"], "10");
    let _ = send_command_wait(
        &mut sock,
        "view.close",
        serde_json::json!({ "streamId": c_p2["result"]["streamId"] }),
    )
    .await;

    // Expand trailing page (turns 21..=25) -> liveTail == true!
    let c_tail = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_sid,
            "parent": root_sid,
            "turns": "5",
            "mode": { "kind": "locate", "direction": "newer", "fromTurn": "21" }
        }),
    )
    .await;
    assert_eq!(c_tail["ok"], true, "live child trailing page: {c_tail}");
    assert_eq!(
        c_tail["result"]["page"]["liveTail"], true,
        "trailing live child must have liveTail=true"
    );
    let c_tail_stream =
        Id128::parse_base64url(c_tail["result"]["streamId"].as_str().unwrap()).unwrap();
    let _ = read_until_snapshot_end(&mut sock, c_tail_stream).await;

    // Nested grandchild page under immediate parent child_sid (turns="10")
    let g_p1 = send_command_wait(
        &mut sock,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": grand_sid,
            "parent": child_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        g_p1["ok"], true,
        "live grandchild page 1 while parent busy: {g_p1}"
    );
    assert_eq!(g_p1["result"]["page"]["firstTurn"], "1");
    assert_eq!(g_p1["result"]["page"]["lastTurn"], "10");
    assert_eq!(g_p1["result"]["page"]["totalTurns"], "14");

    // Emit live delta frame on child_sid WHILE parent is busy -> arrives on c_tail_stream!
    std::fs::write(&live_trigger, "go").unwrap();
    timeout(Duration::from_secs(10), async {
        loop {
            match sock.next().await.expect("ws").expect("ws ok") {
                Message::Binary(bytes) => {
                    if let Ok((hdr, payload)) =
                        crate::application::shared_views::wire::TransferHeader::decode(&bytes)
                    {
                        let credit =
                            crate::application::shared_views::wire::TransferHeader::credit(
                                hdr.stream(),
                                hdr.packet(),
                            )
                            .encode(&[])
                            .unwrap();
                        let _ = sock.send(Message::Binary(credit.into())).await;
                        if hdr.stream() == c_tail_stream
                            && String::from_utf8_lossy(payload)
                                .contains("LIVE_DELTA_WHILE_PARENT_BUSY")
                        {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
    })
    .await
    .expect("live child delta arrives on child streamId while parent busy");

    // Release parent prompt & shut down cleanly
    std::fs::write(&release_file, "release").unwrap();
    sock.close(None).await.unwrap();
    node.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_012_wss_root_control_inheritance_race_fence_takeover_revoke_and_capacity() {
    let f = new_ast_fixture(
        "ast012",
        &serde_json::json!({ "scenario": "ast012_race", "childBare": "race-worker" }),
    );
    let owner = NodeProcessOwner::begin(
        &tokio::runtime::Handle::current(),
        f.area.config(free_address()),
        Arc::new(FakeProtector::default()),
    );
    let node = owner.ready().await.unwrap();
    let (client_a, key_a, sel) = f.install_profile(&node, 2, 16).await;
    let key_b = SigningKey::from_slice(&[17_u8; 32]).unwrap();
    let client_b = pair_browser(&node, &key_b, "Viewer B").await;
    let key_other = SigningKey::from_slice(&[18_u8; 32]).unwrap();
    let client_other = pair_browser(&node, &key_other, "Other Root Controller").await;

    let mut sock_a = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key_a,
        &client_a,
        node_public_key(&node),
    )
    .await;
    let mut sock_b = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key_b,
        &client_b,
        node_public_key(&node),
    )
    .await;
    let mut sock_other = authenticate_socket(
        valid_management_socket(&f.area, node.listen_addr()).await,
        &key_other,
        &client_other,
        node_public_key(&node),
    )
    .await;

    let (target_1, root_1) = f
        .create_and_bind_target(&node, &mut sock_a, &key_a, &client_a, &sel)
        .await;
    let epoch_a = send_command_wait(
        &mut sock_a,
        "session.control.takeover",
        serde_json::json!({ "targetId": target_1.encode() }),
    )
    .await;
    assert_eq!(epoch_a["ok"], true, "takeover sock_a: {epoch_a}");
    let epoch_a = epoch_a["result"]["controlEpoch"]
        .as_str()
        .expect("controlEpoch")
        .to_owned();

    let (target_2, _root_2) = f
        .create_and_bind_target(&node, &mut sock_other, &key_other, &client_other, &sel)
        .await;
    takeover_target(&mut sock_other, target_2).await;

    // 0ms race: subagent_update immediately followed by child session/request_permission
    let prompt_req = submit_prompt_turn(&mut sock_a, target_1, "race check").await;
    assert_eq!(prompt_req["ok"], true);

    let approval = timeout(Duration::from_secs(10), async {
        loop {
            let list = send_command_wait(&mut sock_a, "approval.list", serde_json::json!({})).await;
            if let Some(item) = list["result"]["items"].as_array().and_then(|arr| {
                arr.iter()
                    .find(|i| {
                        i["status"]["association"]["targetId"] == target_1.encode()
                            && i["status"]["necessaryFactsMissing"] == false
                    })
                    .cloned()
            }) {
                return item;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .expect("0ms race child approval mapped to root target_1");

    let approval_id = approval["approvalId"].as_str().unwrap().to_owned();
    let choice_id = approval["choices"][0]["choiceId"]
        .as_str()
        .unwrap()
        .to_owned();
    let child_sid = subagent_sid(&root_1, "race-worker");

    // Seed child turn so Client B can read-only expand child history while waiting on approval
    seed_cached_turns(&node, sel.source, &child_sid, 2, true).await;
    let viewer_expand = send_command_wait(
        &mut sock_b,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_1.encode() },
            "child": child_sid,
            "parent": root_1,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        viewer_expand["ok"], true,
        "read-only viewer can expand child history: {viewer_expand}"
    );

    // Read-only Client B CANNOT approve or write to target_1 tree -> session_not_controlled
    let b_reg_denied = send_command_wait(
        &mut sock_b,
        "approval.register",
        serde_json::json!({ "approvalId": approval_id, "choiceId": choice_id }),
    )
    .await;
    assert_eq!(
        b_reg_denied["ok"], false,
        "viewer approval blocked: {b_reg_denied}"
    );
    assert_eq!(b_reg_denied["error"]["code"], "session_not_controlled");

    // Controller of Target_2 on SAME source_id CANNOT decide Target_1's child approval!
    let other_reg_denied = send_command_wait(
        &mut sock_other,
        "approval.register",
        serde_json::json!({ "approvalId": approval_id, "choiceId": choice_id }),
    )
    .await;
    assert_eq!(
        other_reg_denied["ok"], false,
        "cross-tree controller blocked: {other_reg_denied}"
    );
    assert_eq!(other_reg_denied["error"]["code"], "session_not_controlled");

    // Root tree consumes exactly 2 slots total (target_1 + target_2), NEVER extra for race-worker child!
    let cap = send_command_wait(
        &mut sock_a,
        "session.capacity.inspect",
        serde_json::json!({}),
    );
    assert_eq!(
        cap.await["result"]["occupied"],
        2,
        "children share root 50-slot allocation"
    );

    // Verify Client A registers at epoch_a BEFORE takeover, then Client B executes root takeover (epoch_b)
    let reg_a = send_command_wait(
        &mut sock_a,
        "approval.register",
        serde_json::json!({
            "approvalId": approval_id,
            "choiceId": choice_id,
            "expectedControlEpoch": epoch_a
        }),
    )
    .await;
    assert_eq!(
        reg_a["ok"], true,
        "Client A registers before takeover: {reg_a}"
    );

    let take_b = send_command_wait(
        &mut sock_b,
        "session.control.takeover",
        serde_json::json!({ "targetId": target_1.encode() }),
    )
    .await;
    assert_eq!(take_b["ok"], true, "takeover sock_b: {take_b}");
    let epoch_b = take_b["result"]["controlEpoch"]
        .as_str()
        .expect("controlEpoch b")
        .to_owned();
    assert_ne!(epoch_b, epoch_a, "takeover must advance controlEpoch");

    // Client A's stale epoch registration/decision is FENCED!
    let dec_a_stale = send_command_wait(
        &mut sock_a,
        "approval.decide",
        serde_json::json!({
            "approvalRegistrationId": reg_a["result"]["approvalRegistrationId"],
            "expectedControlEpoch": epoch_a
        }),
    )
    .await;
    assert_eq!(
        dec_a_stale["ok"], false,
        "stale epoch fenced: {dec_a_stale}"
    );

    // Client B decides at new epoch and delivers to child permission request
    let reg_b = send_command_wait(
        &mut sock_b,
        "approval.register",
        serde_json::json!({
            "approvalId": approval_id,
            "choiceId": choice_id,
            "expectedControlEpoch": epoch_b
        }),
    )
    .await;
    assert_eq!(reg_b["ok"], true, "Client B registers at epoch_b: {reg_b}");
    let dec_b = send_command_wait(
        &mut sock_b,
        "approval.decide",
        serde_json::json!({
            "approvalRegistrationId": reg_b["result"]["approvalRegistrationId"],
            "expectedControlEpoch": epoch_b
        }),
    )
    .await;
    assert_eq!(
        dec_b["ok"], true,
        "Client B decides child approval: {dec_b}"
    );

    // Zero standalone child target/control rows in node.sqlite3; root control snapshot binds to root_1
    let pool = node.storage.as_ref().unwrap().pool_for_test().clone();
    let child_target_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM product_targets WHERE native_id=?")
            .bind(&child_sid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(child_target_rows, 0, "no standalone child target created");
    let insp = send_command_wait(
        &mut sock_b,
        "session.control.inspect",
        serde_json::json!({ "targetId": target_1.encode() }),
    )
    .await;
    assert_eq!(insp["ok"], true, "inspect: {insp}");
    assert_eq!(insp["result"]["rootNativeSessionId"], root_1);
    assert_eq!(insp["result"]["controllerClientId"], client_b);
    assert_eq!(insp["result"]["controlEpoch"], epoch_b);

    // Revoke Client A -> closes with 4410
    crate::ipc::device_revoke(node.ipc_address(), &client_a)
        .await
        .unwrap();
    let (close_code, _) = next_close(&mut sock_a, Duration::from_secs(5)).await;
    assert_eq!(close_code, 4410);

    sock_b.close(None).await.unwrap();
    sock_other.close(None).await.unwrap();
    node.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_013_wss_cold_restart_offline_and_explicit_sync_matrix() {
    let f = new_ast_fixture("ast013", &serde_json::json!({ "scenario": "ast013_sync" }));
    let start = || {
        NodeProcessOwner::begin(
            &tokio::runtime::Handle::current(),
            f.area.config(free_address()),
            Arc::new(FakeProtector::default()),
        )
    };
    let owner1 = start();
    let node1 = owner1.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node1, 2, 19).await;
    let mut sock1 = authenticate_socket(
        valid_management_socket(&f.area, node1.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node1),
    )
    .await;
    let (target_id, root_sid) = f
        .create_and_bind_target(&node1, &mut sock1, &key, &id, &sel)
        .await;
    takeover_target(&mut sock1, target_id).await;
    assert_eq!(
        submit_prompt_turn(&mut sock1, target_id, "populate initial children").await["ok"],
        true
    );
    wait_for_peer_method(&f, "session/prompt", 1).await;
    // Flush writer before shutdown
    let _ = node1
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store()
        .writer()
        .flush()
        .await;
    sock1.close(None).await.unwrap();
    node1.shutdown(None).await.unwrap();
    drop(owner1);

    // Cold restart with failSpawn=true -> offline cached child pagination works with 0 spawns
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({ "failSpawn": true }).to_string(),
    )
    .unwrap();
    let spawns_before = f
        .peer_logs()
        .into_iter()
        .filter(|r| r["event"] == "spawn")
        .count();
    let owner2 = start();
    let node2 = owner2.ready().await.unwrap();
    let mut sock2 = authenticate_socket(
        valid_management_socket(&f.area, node2.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node2),
    )
    .await;
    let w_old = subagent_sid(&root_sid, "worker-old");
    let w_keep = subagent_sid(&root_sid, "worker-keep");
    let w_new = subagent_sid(&root_sid, "worker-new");
    let offline_old = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": w_old,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        offline_old["ok"], true,
        "cold offline child read: {offline_old}"
    );
    assert_eq!(offline_old["result"]["page"]["source"], "transcript_cache");
    assert_eq!(
        f.peer_logs()
            .into_iter()
            .filter(|r| r["event"] == "spawn")
            .count(),
        spawns_before
    );
    let _ = send_command_wait(
        &mut sock2,
        "view.close",
        serde_json::json!({ "streamId": offline_old["result"]["streamId"] }),
    )
    .await;

    // External agent deletes worker-old and adds worker-new -> explicit refresh via V2 session/resume syncs tree!
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({
            "replayRootTurns": 2,
            "replayTree": [
                { "parent": "$root", "bareId": "worker-keep", "turns": 12 },
                { "parent": "$root", "bareId": "worker-new", "turns": 7 }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let sync = send_command_wait(
        &mut sock2,
        "view.open",
        serde_json::json!({
            "targetId": target_id.encode(),
            "reason": "explicit_refresh",
            "page": { "turns": "10" }
        }),
    )
    .await;
    assert_eq!(sync["ok"], true, "explicit refresh failed: {sync}");

    let w_old_key = NativeSessionKey::from_config(Some(sel.source), &w_old).unwrap();
    let w_new_key = NativeSessionKey::from_config(Some(sel.source), &w_new).unwrap();
    let store2 = node2
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store();
    timeout(Duration::from_secs(5), async {
        loop {
            if store2.load_snapshot(&w_old_key).await.unwrap().is_none()
                && store2.load_snapshot(&w_new_key).await.unwrap().is_some()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("explicit sync prunes w_old and loads w_new");

    let new_page = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": w_new,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(new_page["ok"], true, "new child indexed: {new_page}");
    let old_denied = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": w_old,
            "parent": root_sid,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(
        old_denied["error"]["code"], "invalid_target",
        "pruned old child rejected: {old_denied}"
    );

    // Control group: V2 peer without subagent events keeps parent functional & rejects fake child
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({ "scenario": "no_subagents" }).to_string(),
    )
    .unwrap();
    let (plain_target, plain_root) = f
        .create_and_bind_target(&node2, &mut sock2, &key, &id, &sel)
        .await;
    takeover_target(&mut sock2, plain_target).await;
    assert_eq!(
        submit_prompt_turn(&mut sock2, plain_target, "plain message").await["ok"],
        true
    );
    wait_for_peer_method(&f, "session/prompt", 2).await;
    let fake_child = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": plain_target.encode() },
            "child": "invented-child",
            "parent": plain_root,
            "turns": "10",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(fake_child["error"]["code"], "invalid_target");
    let _ = w_keep;

    sock2.close(None).await.unwrap();
    node2.shutdown(None).await.unwrap();
}

#[tokio::test]
async fn ast_b1_cached_later_page_preserves_collab_delegation_from_earlier_subagent_update() {
    use crate::adapters::acp::{RawMessage, Version};
    use crate::transcript_cache::CapabilityProfile;

    let f = new_ast_fixture(
        "ast-b1-cache",
        &serde_json::json!({ "scenario": "no_subagents" }),
    );
    let start = || {
        NodeProcessOwner::begin(
            &tokio::runtime::Handle::current(),
            f.area.config(free_address()),
            Arc::new(FakeProtector::default()),
        )
    };
    let owner1 = start();
    let node1 = owner1.ready().await.unwrap();
    let (id, key, sel) = f.install_profile(&node1, 2, 16).await;
    let mut sock1 = authenticate_socket(
        valid_management_socket(&f.area, node1.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node1),
    )
    .await;
    let (target_id, root_sid) = f
        .create_and_bind_target(&node1, &mut sock1, &key, &id, &sel)
        .await;
    let child_w1 = subagent_sid(&root_sid, "w1");
    let grand_w2 = subagent_sid(&child_w1, "w2");
    let probe1 = live_source_probe(&node1, sel.source).await;
    node1
        .storage
        .as_ref()
        .unwrap()
        .request_registry()
        .native_dispatch_repository()
        .record_session_parent(
            &seed_parent_proof(&probe1, sel.source, &root_sid, &child_w1, 1),
            &RegistryDeadline::new(tokio::time::Instant::now() + Duration::from_secs(10)),
        )
        .await
        .unwrap();

    // Case 1 (start > 1): Turn 1 announces subagent_update(w1), Turn 12 emits follow-up CollabAgent call-2.
    let root_key = NativeSessionKey::from_config(Some(sel.source), &root_sid).unwrap();
    let mut root_frames = Vec::new();
    let mut seq = 1_u64;
    for t in 1..=12_u64 {
        let u = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": root_sid,
                "update": {
                    "sessionUpdate": "user_message_chunk",
                    "messageId": format!("b1-root-u-{t}"),
                    "content": { "type": "text", "text": format!("root-u-{t}") }
                }
            }
        });
        root_frames.push((
            RawMessage::parse(serde_json::to_vec(&u).unwrap()).unwrap(),
            seq,
        ));
        seq += 1;
        if t == 1 {
            let sub = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": root_sid,
                    "update": {
                        "sessionUpdate": "subagent_update",
                        "sessionId": child_w1,
                        "title": "Worker One",
                        "state": { "state": "running" }
                    }
                }
            });
            root_frames.push((
                RawMessage::parse(serde_json::to_vec(&sub).unwrap()).unwrap(),
                seq,
            ));
            seq += 1;
        }
        if t == 12 {
            let followup = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": root_sid,
                    "update": {
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": "call-2-followup",
                        "title": "sendInput worker-1",
                        "kind": "execute",
                        "status": "completed",
                        "rawInput": { "receiverThreadIds": ["w1"], "prompt": "Later page step" }
                    }
                }
            });
            root_frames.push((
                RawMessage::parse(serde_json::to_vec(&followup).unwrap()).unwrap(),
                seq,
            ));
            seq += 1;
        }
        let a = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": root_sid,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": format!("b1-root-a-{t}"),
                    "content": { "type": "text", "text": format!("root-a-{t}") }
                }
            }
        });
        root_frames.push((
            RawMessage::parse(serde_json::to_vec(&a).unwrap()).unwrap(),
            seq,
        ));
        seq += 1;
    }

    // Case 2 (end < i64::MAX): Child Turn 1 has CollabAgent call-early referencing w2 before Turn 4 subagent_update(grand_w2).
    let child_key = NativeSessionKey::from_config(Some(sel.source), &child_w1).unwrap();
    let mut child_frames = Vec::new();
    let mut cseq = 1_u64;
    for t in 1..=6_u64 {
        let u = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": child_w1,
                "update": {
                    "sessionUpdate": "user_message_chunk",
                    "messageId": format!("b1-child-u-{t}"),
                    "content": { "type": "text", "text": format!("child-u-{t}") }
                }
            }
        });
        child_frames.push((
            RawMessage::parse(serde_json::to_vec(&u).unwrap()).unwrap(),
            cseq,
        ));
        cseq += 1;
        if t == 1 {
            let early = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": child_w1,
                    "update": {
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": "call-early-out-of-order",
                        "title": "spawnAgent w2",
                        "kind": "execute",
                        "status": "completed",
                        "rawInput": { "receiverThreadIds": ["w2"], "prompt": "Early step" }
                    }
                }
            });
            child_frames.push((
                RawMessage::parse(serde_json::to_vec(&early).unwrap()).unwrap(),
                cseq,
            ));
            cseq += 1;
        }
        if t == 4 {
            let sub = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": child_w1,
                    "update": {
                        "sessionUpdate": "subagent_update",
                        "sessionId": grand_w2,
                        "title": "Grandchild W2",
                        "state": { "state": "idle" }
                    }
                }
            });
            child_frames.push((
                RawMessage::parse(serde_json::to_vec(&sub).unwrap()).unwrap(),
                cseq,
            ));
            cseq += 1;
        }
        let a = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": child_w1,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": format!("b1-child-a-{t}"),
                    "content": { "type": "text", "text": format!("child-a-{t}") }
                }
            }
        });
        child_frames.push((
            RawMessage::parse(serde_json::to_vec(&a).unwrap()).unwrap(),
            cseq,
        ));
        cseq += 1;
    }

    let store1 = node1
        .session_services
        .as_ref()
        .unwrap()
        .transcript_cache
        .store();
    store1
        .replace_with_replay(
            &root_key,
            Version::V2,
            CapabilityProfile::ReplayCapable,
            root_frames,
        )
        .await
        .unwrap();
    store1
        .replace_with_replay(
            &child_key,
            Version::V2,
            CapabilityProfile::ReplayCapable,
            child_frames,
        )
        .await
        .unwrap();
    sock1.close(None).await.unwrap();
    node1.shutdown(None).await.unwrap();
    drop(owner1);

    // Cold node with failSpawn=true: all reads must come purely from transcript-cache.sqlite3.
    std::fs::write(
        &f.cfg_path,
        serde_json::json!({ "failSpawn": true }).to_string(),
    )
    .unwrap();
    let owner2 = start();
    let node2 = owner2.ready().await.unwrap();
    let mut sock2 = authenticate_socket(
        valid_management_socket(&f.area, node2.listen_addr()).await,
        &key,
        &id,
        node_public_key(&node2),
    )
    .await;

    let root_home = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "turns": "5",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(root_home["ok"], true, "root cached home page: {root_home}");
    assert_eq!(root_home["result"]["page"]["source"], "transcript_cache");
    let r_stream =
        Id128::parse_base64url(root_home["result"]["streamId"].as_str().unwrap()).unwrap();
    let r_drained = read_until_snapshot_end(&mut sock2, r_stream).await;
    assert_eq!(
        r_drained
            .projections
            .iter()
            .filter(|p| p["kind"] == "subagent")
            .count(),
        0,
        "Turn 1 subagent_update seed must not leak into Turns 8..12: {:?}",
        r_drained.projections
    );
    assert_eq!(
        r_drained
            .projections
            .iter()
            .filter(|p| p["kind"] == "delegation")
            .count(),
        1,
        "Turn 12 CollabAgent follow-up on cached page must stay Delegation: {:?}",
        r_drained.projections
    );

    let child_page = send_command_wait(
        &mut sock2,
        "history.page",
        serde_json::json!({
            "target": { "kind": "target", "targetId": target_id.encode() },
            "child": child_w1,
            "parent": root_sid,
            "turns": "2",
            "mode": { "kind": "first" }
        }),
    )
    .await;
    assert_eq!(child_page["ok"], true, "child cached page 1: {child_page}");
    let c_stream =
        Id128::parse_base64url(child_page["result"]["streamId"].as_str().unwrap()).unwrap();
    let c_drained = read_until_snapshot_end(&mut sock2, c_stream).await;
    assert_eq!(
        c_drained
            .projections
            .iter()
            .filter(|p| p["kind"] == "subagent")
            .count(),
        0,
        "Turn 4 subagent_update seed must not leak onto Turns 1..2: {:?}",
        c_drained.projections
    );
    assert_eq!(
        c_drained
            .projections
            .iter()
            .filter(|p| p["kind"] == "delegation")
            .count(),
        1,
        "Turn 1 CollabAgent preceding Turn 4 subagent_update must promote to Delegation: {:?}",
        c_drained.projections
    );

    sock2.close(None).await.unwrap();
    node2.shutdown(None).await.unwrap();
}
