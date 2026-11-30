// 受控 ACP V2 测试对端：专用于 SDL-015 真实浏览器端到端验收，支持固定范围删除、动态外部子会话变更、释放失败与外部删除模拟。
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

function parseStateDir(argv) {
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--state-dir" && i + 1 < argv.length) {
      return argv[i + 1];
    }
  }
  return process.cwd();
}

const stateDir = parseStateDir(process.argv.slice(2));
fs.mkdirSync(stateDir, { recursive: true });
const cfgPath = path.join(stateDir, "peer-config.json");
const logPath = path.join(stateDir, "peer-events.ndjson");
let seq = 0;
let promptSeq = 0;
const cancelledSessions = new Set();
const recordedReplayBySession = new Map();

function readCfg() {
  if (!fs.existsSync(cfgPath)) return {};
  return JSON.parse(fs.readFileSync(cfgPath, "utf8"));
}

function logEvent(entry) {
  fs.appendFileSync(
    logPath,
    JSON.stringify({ pid: process.pid, at: Date.now(), ...entry }) + "\n",
    "utf8",
  );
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
    const deleteMode = cfg.deleteMode ?? "verified_fixed_scope";
    const session = {
      list: {},
      close: {},
      resume: { replayFrom: true },
    };
    if (deleteMode === "verified_fixed_scope") {
      session.delete = { scopeGuard: true, fixedScope: true };
    } else if (deleteMode === "unverified") {
      session.delete = {};
    }
    send({
      id,
      result: {
        protocolVersion: 2,
        info: { name: "sdl-015-controlled-acp-v2", version: "1.0.0" },
        capabilities: {
          session,
          occupancyDetection: true,
        },
      },
    });
    return;
  }

  if (method === "session/list") {
    const sessions = Array.isArray(cfg.listedSessions) ? cfg.listedSessions : [];
    send({ id, result: { sessions } });
    return;
  }

  if (method === "session/new") {
    seq += 1;
    const sid = `sdl015-session-${process.pid}-${seq}`;
    const latest = readCfg();
    const initialChildren = Array.isArray(latest.initialChildren) ? latest.initialChildren : [];
    for (const bare of initialChildren) {
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "subagent_update",
            sessionId: subagentSid(sid, bare),
            title: `Child ${bare}`,
            description: "confirmed worker",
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
    const sid = params?.sessionId ?? "";
    if (Array.isArray(cfg.deletedSessionIds) && cfg.deletedSessionIds.includes(sid)) {
      send({
        id,
        error: {
          code: -32004,
          message: `external session deleted ${sid}`,
          data: { notFound: true },
        },
      });
      return;
    }

    const sessionTexts =
      cfg.replayTextsBySession?.[sid] ??
      cfg.replayTexts ??
      recordedReplayBySession.get(sid) ??
      [];
    const baseChildren = cfg.childrenBySession?.[sid] ?? cfg.initialChildren ?? [];
    const extraChildren = Array.isArray(cfg.extraChildrenBySession?.[sid])
      ? cfg.extraChildrenBySession[sid]
      : [];
    const children = [...new Set([...baseChildren, ...extraChildren])];

    if (!params?.replayFrom) {
      for (const bare of children) {
        send({
          method: "session/update",
          params: {
            sessionId: sid,
            update: {
              sessionUpdate: "subagent_update",
              sessionId: subagentSid(sid, bare),
              title: `Child ${bare}`,
              description: "confirmed worker",
              state: { state: "idle", background: [] },
            },
          },
        });
      }
    }

    if (method === "session/load" || params?.replayFrom) {
      for (let i = 0; i < sessionTexts.length; i += 1) {
        send({
          method: "session/update",
          params: {
            sessionId: sid,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: `u-${i}`,
              content: { type: "text", text: `q:${sessionTexts[i]}` },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: sid,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: `a-${i}`,
              content: { type: "text", text: sessionTexts[i] },
            },
          },
        });
      }
      for (const bare of children) {
        const cid = subagentSid(sid, bare);
        send({
          method: "session/update",
          params: {
            sessionId: sid,
            update: {
              sessionUpdate: "subagent_update",
              sessionId: cid,
              title: `Child ${bare}`,
              description: "confirmed worker",
              state: { state: "idle", background: [] },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId: cid,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: `c-${bare}`,
              content: { type: "text", text: `child:${bare}:${cfg.childSecretToken ?? ""}` },
            },
          },
        });
      }
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: { sessionUpdate: "replay_complete" },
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

  if (method === "session/prompt") {
    const sid = params?.sessionId ?? "";
    const text = params?.prompt?.[0]?.text ?? "prompt";
    cancelledSessions.delete(sid);
    const latest = readCfg();

    send({
      method: "session/update",
      params: {
        sessionId: sid,
        update: { sessionUpdate: "state_update", state: "running" },
      },
    });
    promptSeq += 1;
    send({ id, result: { messageId: `sdl015-msg-${promptSeq}` } });

    if (latest.emitChildOnPrompt && !latest.emittedChildFlag) {
      const bare = String(latest.emitChildOnPrompt);
      const cid = subagentSid(sid, bare);
      send({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "subagent_update",
            sessionId: cid,
            title: `Child ${bare}`,
            description: "live worker",
            state: { state: "idle", background: [] },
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
            content: { type: "text", text: `child-body:${text}` },
          },
        },
      });
    }

    const prevTexts = recordedReplayBySession.get(sid) ?? [];
    prevTexts.push(`reply:${text}`);
    recordedReplayBySession.set(sid, prevTexts);

    send({
      method: "session/update",
      params: {
        sessionId: sid,
        update: {
          sessionUpdate: "user_message_chunk",
          messageId: `u-${Date.now()}`,
          content: { type: "text", text: `q:${text}` },
        },
      },
    });
    send({
      method: "session/update",
      params: {
        sessionId: sid,
        update: {
          sessionUpdate: "agent_message_chunk",
          messageId: `msg-${Date.now()}`,
          content: { type: "text", text: `reply:${text}` },
        },
      },
    });

    if (latest.promptHoldFile) {
      while (fs.existsSync(latest.promptHoldFile) && !cancelledSessions.has(sid)) {
        await new Promise((r) => setTimeout(r, 20));
      }
    }

    send({
      method: "session/update",
      params: {
        sessionId: sid,
        update: {
          sessionUpdate: "state_update",
          state: "idle",
          stopReason: cancelledSessions.has(sid) ? "cancelled" : "end_turn",
        },
      },
    });
    return;
  }

  if (method === "session/cancel") {
    if (params?.sessionId) {
      cancelledSessions.add(params.sessionId);
    }
    send({ id, result: {} });
    return;
  }

  if (method === "session/close") {
    if (cfg.closeError) {
      send({ id, error: { code: -32000, message: "close blocked for release failure simulation" } });
      return;
    }
    send({ id, result: {} });
    return;
  }

  if (method === "session/delete") {
    const scopeTrigger = cfg.scopeChangedOnceFile;
    if (scopeTrigger && fs.existsSync(scopeTrigger)) {
      fs.rmSync(scopeTrigger, { force: true });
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
    send({ id, result: { sessionId: params?.sessionId, deleted: true } });
    return;
  }

  send({ id, error: { code: -32601, message: `unknown method ${method}` } });
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  try {
    const parsed = JSON.parse(line);
    if (typeof parsed.method === "string") {
      void handleRequest(parsed);
    }
  } catch {
    // 忽略非 JSON 行
  }
});
