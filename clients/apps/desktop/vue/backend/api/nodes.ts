import { validRemoteIdentity, type DirectoryBridge, type RemoteState } from "../desktop";
import { fingerprint, pairingPreview } from "../../shared/gateway";
import type { DirectoryNode } from "../../shared/directory";

export function remoteSummary(node?: RemoteState): DirectoryNode["remote"] {
  if (!node) return;
  const reasons = new Map([
    ["network_unreachable", "网络不可达"], ["tls_spki_mismatch", "证书指纹不匹配"],
    ["auth_rejected", "认证失败或授权被撤销"], ["protocol_incompatible", "协议不兼容"],
    ["unconfirmed", "重配结果未确认，请核对指纹并重新连接"],
    ["user_disconnected", "手动断开"], ["self_loopback", "已拦截自连"],
  ]);
  return { generation: node.connectionGeneration, added: node.addedAtMs ?? 0, status: node.status,
    fingerprint: fingerprint(node.spkiSha256) ? node.spkiSha256 : "",
    reason: node.status === "disconnected" ? reasons.get(node.disconnectCategory ?? "") ?? "连接中断" : "" };
}

export function nodeApi(bridge: DirectoryBridge, local: () => string | undefined,
  remotes: Map<string, RemoteState>, apply: (node: RemoteState) => void, forget: (id: string) => void,
  isolate: (node: RemoteState) => void) {
  const pool = bridge.connections;
  const removed = new Set<string>();
  const retained = new Map<string, number | undefined>();
  const isolated = new Map<string, RemoteState>();
  let waiting = "";
  let stopped = false;
  let latest: RemoteState | undefined;
  let lastProbe = -Infinity;
  function allowed(id: string) { return !stopped && !!local() && !!id && id !== local(); }
  function newer(node: RemoteState, prev?: RemoteState) {
    if (!prev || (node.addedAtMs ?? 0) > (prev.addedAtMs ?? 0)) return true;
    if (node.addedAtMs !== prev.addedAtMs) return false;
    if (node.connectionGeneration !== prev.connectionGeneration) return node.connectionGeneration > prev.connectionGeneration;
    return prev.status !== "disconnected" && (node.status !== "connecting" || prev.status === "connecting");
  }
  function accept(node: RemoteState) {
    const id = node.nodeId;
    const old = remotes.get(id);
    if (old?.addedAtMs && (!node.addedAtMs || old.addedAtMs > node.addedAtMs)) return false;
    const replaced = old && (old.addedAtMs !== node.addedAtMs ||
      (node.spkiSha256 && old.spkiSha256 && node.spkiSha256 !== old.spkiSha256));
    if (replaced && (waiting === id || retained.has(id))) {
      isolated.set(id, node);
      isolate(node);
    }
    if (isolated.has(id) && newer(node, isolated.get(id))) isolated.set(id, node);
    if (waiting && waiting === id && (!old || isolated.has(id))) {
      if (newer(node, latest)) latest = node;
      return false;
    }
    return !isolated.has(id) && !removed.has(node.nodeId) && (!retained.has(node.nodeId) || retained.get(node.nodeId) === node.addedAtMs);
  }
  function matches(node: DirectoryNode) {
    const entry = remotes.get(node.nodeId);
    return allowed(node.nodeId) && !node.local && !!entry && !!node.remote &&
      node.remote.generation === entry.connectionGeneration && node.remote.status === entry.status &&
      node.remote.added === (entry.addedAtMs ?? 0);
  }
  function end() {
    if (waiting) {
      if (remotes.has(waiting)) retained.set(waiting, remotes.get(waiting)?.addedAtMs);
      else removed.add(waiting);
    }
    waiting = "";
    latest = undefined;
  }
  const api = {
    preview(code: string) {
      const parsed = pairingPreview(code);
      if (!parsed || !pool || stopped || !local()) return "配对码无效或已过期，请核对完整内容";
      if (!allowed(parsed.node)) return "不能连接本机节点";
      return parsed;
    },
    async submit(code: string, name: string | null) {
      const info = api.preview(code);
      if (typeof info === "string" || !pool || waiting || !pairingPreview(code, name ?? "")) throw new Error("无法提交");
      waiting = info.node;
      const response = await pool.submit(code, name);
      if (stopped || response.nodeId !== info.node || response.status !== "pending" ||
          typeof response.requestId !== "string" || !response.requestId.trim() ||
          typeof response.pairingSessionId !== "string" || !response.pairingSessionId.trim() ||
          !Number.isSafeInteger(response.expiresAtMs)) return null;
      return { session: response.pairingSessionId, request: response.requestId, expires: response.expiresAtMs };
    },
    async poll(ticket: { session: string; request: string }, key: string) {
      if (!pool || !waiting || stopped) throw new Error("操作已失效");
      const reply = await pool.poll(ticket.session);
      if (stopped || !waiting || reply.nodeId !== waiting || reply.requestId !== ticket.request ||
          reply.pairingSessionId !== ticket.session) return "mismatch";
      if (reply.status === "pending" || reply.status === "expired" || reply.status === "rejected") return reply.status;
      const node = reply.node;
      if (reply.status !== "approved" || !node || node.nodeId !== waiting ||
          !fingerprint(node.spkiSha256) || node.spkiSha256.toLowerCase() !== key.toLowerCase() || node.status !== "connected" ||
          !validRemoteIdentity(node.nodeId, node.connectionGeneration) || !Array.isArray(node.acceptedFeatures)) return "mismatch";
      return { commit() {
        if (stopped || waiting !== node.nodeId) return false;
        const observed = latest;
        const existing = remotes.get(node.nodeId);
        if (existing?.addedAtMs && (!node.addedAtMs || node.addedAtMs < existing.addedAtMs)) return false;
        end();
        if (isolated.delete(node.nodeId)) remotes.delete(node.nodeId);
        removed.delete(node.nodeId);
        retained.delete(node.nodeId);
        apply(observed && observed.addedAtMs === node.addedAtMs && observed.spkiSha256 === node.spkiSha256 &&
          newer(observed, node) ? observed : node);
        return true;
      } };
    },
    end, matches,
    async change(node: DirectoryNode, kind: "connect" | "disconnect" | "remove") {
      if (!pool || waiting || !matches(node)) throw new Error("目标已变更");
      const id = node.nodeId;
      if (kind === "remove") {
        await pool.remove(id);
        if (stopped) return;
        isolated.delete(id);
        retained.delete(id);
        removed.add(id);
        forget(id);
      } else if (kind === "disconnect") {
        await pool.disconnect(id);
      } else {
        const result = await pool.connect(id);
        if (stopped || id !== result.nodeId || result.status !== "connected") throw new Error("连接结果未知");
        if (isolated.has(id)) {
          const saved = remotes.get(id);
          const observed = isolated.get(id);
          if (!saved || !newer(result, observed) || result.addedAtMs !== saved.addedAtMs || !fingerprint(result.spkiSha256) ||
              result.spkiSha256 !== saved.spkiSha256 || result.connectionGeneration <= saved.connectionGeneration)
            throw new Error("连接归属不匹配");
          isolated.delete(id);
          retained.delete(id);
        }
        apply(result);
      }
    },
    probe() {
      const now = performance.now();
      if (stopped || !pool || !remotes.size || now - lastProbe < 1000) return;
      lastProbe = now;
      void pool.probe().catch(() => {});
    },
  };
  return { api, accept, dispose() { stopped = true; end(); removed.clear(); retained.clear(); isolated.clear(); } };
}

export type NodeApi = ReturnType<typeof nodeApi>["api"];
