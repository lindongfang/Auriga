import { createInterface } from "node:readline";
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  let stateDir = process.cwd();
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--state-dir" && i + 1 < argv.length) {
      stateDir = argv[i + 1];
      i += 1;
    }
  }
  mkdirSync(path.join(stateDir, "sessions"), { recursive: true });
  return stateDir;
}

const stateDir = parseArgs(process.argv.slice(2));
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function readConfig() {
  const file = path.join(stateDir, "peer-config.json");
  if (!existsSync(file)) {
    return {
      protocolVersion: 2,
      list: true,
      close: true,
      occupancyDetection: true,
      loadMode: "standard_replay",
      delayResumeMs: 0,
      occupiedSessions: [],
      failReplaySessions: [],
      failCloseSessions: [],
    };
  }
  return JSON.parse(readFileSync(file, "utf8"));
}

function logEvent(entry) {
  appendFileSync(
    path.join(stateDir, "peer-events.ndjson"),
    JSON.stringify({ pid: process.pid, ts: Date.now(), ...entry }) + "\n",
    "utf8",
  );
}

function send(msg) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
}

function sessionFilePath(sessionId) {
  return path.join(stateDir, "sessions", `${encodeURIComponent(sessionId)}.json`);
}

function listAllSessions() {
  const dir = path.join(stateDir, "sessions");
  if (!existsSync(dir)) return [];
  const entries = [];
  for (const name of readdirSync(dir)) {
    if (!name.endsWith(".json")) continue;
    const raw = JSON.parse(readFileSync(path.join(dir, name), "utf8"));
    entries.push({
      sessionId: raw.sessionId,
      title: raw.title ?? raw.sessionId,
      cwd: raw.cwd ?? process.cwd(),
      updatedAt: raw.updatedAt ?? "2026-11-24T00:00:00Z",
    });
  }
  entries.sort((a, b) => a.sessionId.localeCompare(b.sessionId));
  return entries;
}

function readSession(sessionId) {
  const file = sessionFilePath(sessionId);
  if (!existsSync(file)) return null;
  return JSON.parse(readFileSync(file, "utf8"));
}

function writeSession(sessionId, doc) {
  writeFileSync(sessionFilePath(sessionId), JSON.stringify(doc, null, 2), "utf8");
}

async function handleRequest(msg) {
  const cfg = readConfig();
  const { id, method, params } = msg;
  const sessionId = params?.sessionId ?? null;
  logEvent({
    method,
    sessionId,
    hasReplayFrom: params?.replayFrom !== undefined,
  });

  if (method === "initialize") {
    const version = Number(cfg.protocolVersion ?? 2);
    const loadMode = cfg.loadMode ?? "standard_replay";
    const includeList = cfg.list !== false;
    const includeClose = cfg.close !== false;
    const occupancyDetection = cfg.occupancyDetection === true;

    if (version === 2) {
      let capabilities = {};
      if (loadMode !== "pure_memory") {
        const session = {};
        if (includeList) session.list = {};
        if (includeClose) session.close = {};
        session.resume =
          loadMode === "resume_only" ? { replayFrom: false } : { replayFrom: true };
        capabilities = { session };
        if (occupancyDetection) {
          capabilities.occupancyDetection = true;
        }
      } else {
        const session = {};
        if (includeList) session.list = {};
        if (includeClose) session.close = {};
        capabilities = { session };
      }
      send({
        id,
        result: {
          protocolVersion: 2,
          info: { name: "nsi-e2e-peer", version: "2.0.0" },
          capabilities,
        },
      });
      return;
    }

    const sessionCapabilities = {};
    if (includeList) sessionCapabilities.list = {};
    if (includeClose) sessionCapabilities.close = {};
    if (loadMode !== "pure_memory" && loadMode !== "v1_load_only") {
      sessionCapabilities.resume = {};
    }
    const agentCapabilities = {
      loadSession: loadMode !== "pure_memory" && loadMode !== "resume_only",
      sessionCapabilities,
    };
    if (occupancyDetection) {
      agentCapabilities.occupancyDetection = true;
    }
    send({
      id,
      result: {
        protocolVersion: 1,
        agentInfo: { name: "nsi-e2e-peer", version: "1.0.0" },
        agentCapabilities,
      },
    });
    return;
  }

  if (method === "session/list") {
    if (cfg.list === false) {
      send({
        id,
        error: { code: -32601, message: "session/list unsupported" },
      });
      return;
    }
    send({
      id,
      result: { sessions: listAllSessions() },
    });
    return;
  }

  if (method === "session/resume" || method === "session/load") {
    if (
      Array.isArray(cfg.occupiedSessions) &&
      cfg.occupiedSessions.includes(sessionId)
    ) {
      send({
        id,
        error: {
          code: -32042,
          message: "session occupied by external writer",
          data: { occupied: true, reason: "session_occupied" },
        },
      });
      return;
    }
    const isReplay =
      method === "session/load" || params?.replayFrom !== undefined;
    if (!isReplay && Number(cfg.delayResumeMs ?? 0) > 0) {
      await sleep(Number(cfg.delayResumeMs));
    }
    const latestCfg = readConfig();
    if (
      isReplay &&
      Array.isArray(latestCfg.failReplaySessions) &&
      latestCfg.failReplaySessions.includes(sessionId)
    ) {
      send({
        id,
        error: {
          code: -32000,
          message: "synthetic replay failure for rollback test",
        },
      });
      return;
    }
    const doc = readSession(sessionId);
    if (!doc) {
      send({
        id,
        error: { code: -32001, message: `unknown session ${sessionId}` },
      });
      return;
    }

    const version = Number(latestCfg.protocolVersion ?? 2);
    const shouldReplay = isReplay;
    if (shouldReplay) {
      const turns = Array.isArray(doc.turns) ? doc.turns : [];
      for (let i = 0; i < turns.length; i += 1) {
        const turn = turns[i];
        send({
          method: "session/update",
          params: {
            sessionId,
            update: {
              sessionUpdate: "user_message_chunk",
              messageId: `nsi-u-${i + 1}`,
              content: { type: "text", text: turn.user },
            },
          },
        });
        send({
          method: "session/update",
          params: {
            sessionId,
            update: {
              sessionUpdate: "agent_message_chunk",
              messageId: `nsi-a-${i + 1}`,
              content: { type: "text", text: turn.agent },
            },
          },
        });
      }
      if (version === 2) {
        send({
          method: "session/update",
          params: {
            sessionId,
            update: { sessionUpdate: "replay_complete" },
          },
        });
      }
    }
    if (version === 2) {
      send({
        method: "session/update",
        params: {
          sessionId,
          update: { sessionUpdate: "state_update", state: "idle" },
        },
      });
    }
    send({ id, result: { sessionId } });
    return;
  }

  if (method === "session/prompt") {
    const version = Number(cfg.protocolVersion ?? 2);
    const doc = readSession(sessionId);
    if (!doc) {
      send({
        id,
        error: { code: -32001, message: `unknown session ${sessionId}` },
      });
      return;
    }
    const promptText = (Array.isArray(params?.prompt) ? params.prompt : [])
      .map((item) => item.text ?? "")
      .join("");
    const replyText = `NSI_REPLY_${promptText}`;
    const idx = (doc.turns?.length ?? 0) + 1;
    doc.turns = [...(doc.turns ?? []), { user: promptText, agent: replyText }];
    doc.updatedAt = new Date().toISOString();
    writeSession(sessionId, doc);

    if (version === 2) {
      send({
        method: "session/update",
        params: {
          sessionId,
          update: { sessionUpdate: "state_update", state: "running" },
        },
      });
    }
    send({
      method: "session/update",
      params: {
        sessionId,
        update: {
          sessionUpdate: "user_message_chunk",
          messageId: `nsi-live-u-${idx}`,
          content: { type: "text", text: promptText },
        },
      },
    });
    send({
      method: "session/update",
      params: {
        sessionId,
        update: {
          sessionUpdate: "agent_message_chunk",
          messageId: `nsi-live-a-${idx}`,
          content: { type: "text", text: replyText },
        },
      },
    });
    if (version === 2) {
      send({
        method: "session/update",
        params: {
          sessionId,
          update: {
            sessionUpdate: "state_update",
            state: "idle",
            stopReason: "end_turn",
          },
        },
      });
    }
    send({
      id,
      result:
        version === 1
          ? { stopReason: "end_turn" }
          : { messageId: `nsi-live-a-${idx}` },
    });
    return;
  }

  if (method === "session/close") {
    if (
      Array.isArray(cfg.failCloseSessions) &&
      cfg.failCloseSessions.includes(sessionId)
    ) {
      send({
        id,
        error: { code: -32000, message: "synthetic close failure" },
      });
      return;
    }
    send({ id, result: {} });
    return;
  }

  send({
    id,
    error: { code: -32601, message: `unsupported method ${method}` },
  });
}

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let parsed;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return;
  }
  if (parsed.method !== undefined && parsed.id !== undefined) {
    void handleRequest(parsed);
  }
});
