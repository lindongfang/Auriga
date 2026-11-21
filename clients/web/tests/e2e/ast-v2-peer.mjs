import { createInterface } from "node:readline";
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  let stateDir = process.cwd();
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--state-dir" && i + 1 < argv.length) {
      stateDir = argv[i + 1];
      i += 1;
    }
  }
  mkdirSync(stateDir, { recursive: true });
  return stateDir;
}

const stateDir = parseArgs(process.argv.slice(2));
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function logEvent(entry) {
  appendFileSync(
    path.join(stateDir, "peer-events.ndjson"),
    JSON.stringify({ pid: process.pid, ts: Date.now(), ...entry }) + "\n",
    "utf8",
  );
}

logEvent({ event: "spawn" });
if (existsSync(path.join(stateDir, "fail-spawn"))) {
  logEvent({ event: "failSpawn" });
  process.exit(1);
}

function send(msg) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
}

function subagentSid(rootSid, bare) {
  return `${encodeURIComponent(rootSid)}:subagent:${encodeURIComponent(bare)}`;
}

function emitSubagent(parentSid, childSid, title, stateStr, desc = "child worker") {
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
  for (let i = 1; i <= count; i += 1) {
    send({
      method: "session/update",
      params: {
        sessionId,
        update: {
          sessionUpdate: "user_message_chunk",
          messageId: `${prefix}-u-${i}`,
          content: { type: "text", text: `${prefix}-user-${i}` },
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
          content: { type: "text", text: `${prefix}-agent-${i}` },
        },
      },
    });
  }
}

let sessionSeq = 0;
let reqSeq = 0;
const pendingPerms = new Map();
const rootPrompts = new Map();

function sessionMetaPath(sid) {
  return path.join(stateDir, `session-${Buffer.from(sid, "utf8").toString("hex")}.json`);
}

function loadSessionMeta(sid) {
  const file = sessionMetaPath(sid);
  if (!existsSync(file)) return { hasPrompt1: false, hasPermRace: false };
  return JSON.parse(readFileSync(file, "utf8"));
}

function saveSessionMeta(sid, patch) {
  const next = { ...loadSessionMeta(sid), ...patch };
  writeFileSync(sessionMetaPath(sid), JSON.stringify(next), "utf8");
}

async function handlePrompt(msg) {
  const { id, params } = msg;
  const sid = params.sessionId;
  const text = (Array.isArray(params.prompt) ? params.prompt : []).map((b) => b.text ?? "").join("");
  const list = rootPrompts.get(sid) ?? [];
  list.push(text);
  rootPrompts.set(sid, list);

  send({
    method: "session/update",
    params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "running" } },
  });
  send({
    method: "session/update",
    params: {
      sessionId: sid,
      update: {
        sessionUpdate: "user_message_chunk",
        messageId: `root-u-${id}`,
        content: { type: "text", text },
      },
    },
  });

  if (text.includes("AST_PERM_RACE")) {
    saveSessionMeta(sid, { hasPermRace: true });
    const raceChild = subagentSid(sid, "race-worker");
    const permId = `ast-perm-${++reqSeq}`;
    const waitPerm = new Promise((resolve) => pendingPerms.set(permId, resolve));
    const p1 = JSON.stringify({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: sid,
        update: {
          sessionUpdate: "subagent_update",
          sessionId: raceChild,
          title: "Race Child Worker",
          state: { state: "running", background: [] },
        },
      },
    });
    const p2 = JSON.stringify({
      jsonrpc: "2.0",
      id: permId,
      method: "session/request_permission",
      params: {
        sessionId: raceChild,
        title: "AST Child Permission Request",
        options: [{ optionId: "allow_once", name: "Allow Child Action", kind: "allow_once" }],
      },
    });
    // 0ms back-to-back write
    process.stdout.write(p1 + "\n" + p2 + "\n");
    const reply = await waitPerm;
    logEvent({ event: "childPermissionResolved", sessionId: raceChild, reply });
    emitTurns(raceChild, 3, "racew");
    emitSubagent(sid, raceChild, "Race Child Worker", "idle");
    send({
      method: "session/update",
      params: {
        sessionId: sid,
        update: {
          sessionUpdate: "agent_message_chunk",
          messageId: `root-a-${id}`,
          content: { type: "text", text: "AST_PERM_DONE" },
        },
      },
    });
    send({
      method: "session/update",
      params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } },
    });
    send({ id, result: { messageId: `root-a-${id}` } });
    return;
  }

  // Default / Live Tree Prompt
  saveSessionMeta(sid, { hasPrompt1: true });
  const workerSid = subagentSid(sid, "worker-1");
  const grandSid = subagentSid(sid, "grand-1");
  const oldWorkerSid = subagentSid(sid, "old-worker");

  emitSubagent(sid, workerSid, "Worker 1 Initial", "running");
  send({
    method: "session/update",
    params: {
      sessionId: sid,
      update: {
        sessionUpdate: "tool_call_update",
        toolCallId: "collab-1",
        title: "spawnAgent worker-1",
        kind: "execute",
        status: "completed",
        rawInput: { senderThreadId: sid, receiverThreadIds: ["worker-1"], prompt: "Initial delegation" },
      },
    },
  });
  emitTurns(workerSid, 3, "w1");
  emitSubagent(workerSid, grandSid, "Grandchild 1", "running");
  emitTurns(grandSid, 12, "g1");
  for (let i = 4; i <= 15; i += 1) {
    send({
      method: "session/update",
      params: {
        sessionId: workerSid,
        update: {
          sessionUpdate: "user_message_chunk",
          messageId: `w1-u-${i}`,
          content: { type: "text", text: `w1-user-${i}` },
        },
      },
    });
    send({
      method: "session/update",
      params: {
        sessionId: workerSid,
        update: {
          sessionUpdate: "agent_message_chunk",
          messageId: `w1-a-${i}`,
          content: { type: "text", text: `w1-agent-${i}` },
        },
      },
    });
  }
  send({
    method: "session/update",
    params: {
      sessionId: sid,
      update: {
        sessionUpdate: "tool_call_update",
        toolCallId: "collab-2",
        title: "followupTask worker-1",
        kind: "execute",
        status: "completed",
        rawInput: { senderThreadId: sid, receiverThreadIds: ["worker-1"], prompt: "Followup delegation" },
      },
    },
  });
  emitSubagent(sid, workerSid, "Worker 1 Completed", "idle");
  emitSubagent(sid, oldWorkerSid, "Old Ephemeral Worker", "idle");
  emitTurns(oldWorkerSid, 2, "oldw");
  send({
    method: "session/update",
    params: {
      sessionId: sid,
      update: {
        sessionUpdate: "tool_call_update",
        toolCallId: "plain-unverified-tool",
        title: "Plain Unverified Tool",
        kind: "read",
        status: "completed",
        rawOutput: {
          receiverThreadIds: ["ghost-unverified"],
          text: 'receiverThreadIds: ["ghost-unverified"]',
        },
      },
    },
  });

  const holdFlag = path.join(stateDir, "hold-prompt");
  while (existsSync(holdFlag)) {
    if (existsSync(path.join(stateDir, "emit-live-delta")) && !existsSync(path.join(stateDir, "live-delta-sent"))) {
      appendFileSync(path.join(stateDir, "live-delta-sent"), "1");
      send({
        method: "session/update",
        params: {
          sessionId: workerSid,
          update: {
            sessionUpdate: "agent_message_chunk",
            messageId: "w1-live-delta",
            content: { type: "text", text: "LIVE_CHILD_TAIL_DELTA" },
          },
        },
      });
    }
    await sleep(25);
  }

  send({
    method: "session/update",
    params: {
      sessionId: sid,
      update: {
        sessionUpdate: "agent_message_chunk",
        messageId: `root-a-${id}`,
        content: { type: "text", text: "AST_TREE_DONE" },
      },
    },
  });
  send({
    method: "session/update",
    params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle", stopReason: "end_turn" } },
  });
  send({ id, result: { messageId: `root-a-${id}` } });
}

async function handleRequest(msg) {
  const { id, method, params } = msg;
  logEvent({ method, sessionId: params?.sessionId ?? null });

  if (method === "initialize") {
    send({
      id,
      result: {
        protocolVersion: 2,
        info: { name: "ast-e2e-v2-peer", version: "2.5.0" },
        capabilities: { session: {} },
      },
    });
    return;
  }

  if (method === "session/new") {
    const sid = `e2e-acp-session-${process.pid}-${++sessionSeq}`;
    send({
      method: "session/update",
      params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle" } },
    });
    send({ id, result: { sessionId: sid } });
    return;
  }

  if ((method === "session/resume" || method === "session/load") && params?.replayFrom !== undefined) {
    const sid = params.sessionId;
    const meta = loadSessionMeta(sid);
    if (meta.hasPrompt1) {
      const workerSid = subagentSid(sid, "worker-1");
      const grandSid = subagentSid(sid, "grand-1");
      const pruneOld = existsSync(path.join(stateDir, "prune-old-worker"));
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "user_message_chunk",
            messageId: "root-u-replay-1",
            content: { type: "text", text: "Start live AST tree while busy" },
          },
        },
      });
      emitSubagent(sid, workerSid, "Worker 1 Completed", "idle");
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: "collab-1",
            title: "spawnAgent worker-1",
            kind: "execute",
            status: "completed",
            rawInput: { senderThreadId: sid, receiverThreadIds: ["worker-1"], prompt: "Initial delegation" },
          },
        },
      });
      emitTurns(workerSid, 15, "w1");
      emitSubagent(workerSid, grandSid, "Grandchild 1", "idle");
      emitTurns(grandSid, 12, "g1");
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: "collab-2",
            title: "followupTask worker-1",
            kind: "execute",
            status: "completed",
            rawInput: { senderThreadId: sid, receiverThreadIds: ["worker-1"], prompt: "Followup delegation" },
          },
        },
      });
      if (!pruneOld) {
        const oldWorkerSid = subagentSid(sid, "old-worker");
        emitSubagent(sid, oldWorkerSid, "Old Ephemeral Worker", "idle");
        emitTurns(oldWorkerSid, 2, "oldw");
      }
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: "plain-unverified-tool",
            title: "Plain Unverified Tool",
            kind: "read",
            status: "completed",
            rawOutput: { text: 'receiverThreadIds: ["ghost-unverified"]' },
          },
        },
      });
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "agent_message_chunk",
            messageId: "root-a-replay-1",
            content: { type: "text", text: "AST_TREE_DONE" },
          },
        },
      });
      if (meta.hasPermRace) {
        const raceChild = subagentSid(sid, "race-worker");
        send({
          method: "session/update",
          params: {
            sessionId: sid,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: "root-u-replay-2",
              content: { type: "text", text: "AST_PERM_RACE" },
            },
          },
        });
        emitSubagent(sid, raceChild, "Race Child Worker", "idle");
        emitTurns(raceChild, 3, "racew");
        send({
          method: "session/update",
          params: {
            sessionId: sid,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: "root-a-replay-2",
              content: { type: "text", text: "AST_PERM_DONE" },
            },
          },
        });
      }
    }
    send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle" } } });
    send({ id, result: { sessionId: sid } });
    return;
  }

  if (method === "session/resume" || method === "session/load") {
    const sid = params.sessionId;
    send({ method: "session/update", params: { sessionId: sid, update: { sessionUpdate: "state_update", state: "idle" } } });
    send({ id, result: { sessionId: sid } });
    return;
  }

  if (method === "session/prompt") {
    void handlePrompt(msg);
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
  if (method === "session/cancel") {
    send({
      method: "session/update",
      params: { sessionId: params.sessionId, update: { sessionUpdate: "state_update", state: "idle", stopReason: "cancelled" } },
    });
    if (id !== undefined) send({ id, result: {} });
    return;
  }
  if (id !== undefined) send({ id, error: { code: -32601, message: `unknown ${method}` } });
}

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (typeof msg.method === "string") void handleRequest(msg);
  else if (msg.id && pendingPerms.has(msg.id)) {
    const r = pendingPerms.get(msg.id);
    pendingPerms.delete(msg.id);
    r(msg.result);
  }
});
