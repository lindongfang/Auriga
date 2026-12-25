import { MultiNodeSessionManager } from "@auriga/contract-client";
import type { ServerFrame, SessionSummary, WelcomeFrame } from "@auriga/contract-client";
import type { DirectoryEvent, DirectoryNode, DirectoryStatus } from "../shared/directory";
import { validRemoteIdentity, type DirectoryBridge, type ReleaseListener, type RemoteState } from "./desktop";
import { nodeApi, remoteSummary } from "./api/nodes";
import { extractHarnessNames, type DriverNamesTracker } from "./api/drivers";
import { systemApi, type SystemApi } from "./api/system";
import { sessionApi, summary, type SessionApi } from "./api";

async function detach(stop: ReleaseListener) {
  try {
    await stop();
  } catch {
    // 窗口销毁时事件通道可能已关闭。回调已失效，不传播宿主错误正文。
  }
}

interface Connection {
  epoch: string;
  readonly connectionGeneration: number | null;
  api?: SessionApi;
  system?: SystemApi;
  receive?: (frame: ServerFrame) => void;
  unsubscribe?: () => void;
  stopHost?: () => void;
  host?: DirectoryNode["host"];
  driverNames?: DirectoryNode["driverNames"];
  driverNamesIssued: number;
  driverNamesApplied: number;
}

export function connectDirectory(bridge: DirectoryBridge, emit: (event: DirectoryEvent) => void) {
  const manager = new MultiNodeSessionManager();
  const connections = new Map<string, Connection>();
  const remotes = new Map<string, RemoteState>();
  const listeners = new Set<ReleaseListener>();
  let localId: string | undefined;
  let bootstrapped = false;
  let localManagement = false;
  let disconnected = false;
  let disconnectRevision = 0;
  let connecting = false;
  let closed = false;

  function release(id: string, online = false) {
    const entry = connections.get(id);
    connections.delete(id);
    if (online) {
      entry?.unsubscribe?.();
      entry?.stopHost?.();
    }
    manager.removeNode(id);
  }

  const pool = nodeApi(bridge, () => localId, remotes, applyRemote, nodeId => {
    release(nodeId, true);
    remotes.delete(nodeId);
    emit({ type: "removed", nodeId });
  }, node => {
    release(node.nodeId);
    remotes.set(node.nodeId, { ...node, grantedScope: null, acceptedFeatures: [], status: "disconnected",
      disconnectCategory: "unconfirmed" });
    publish(node.nodeId, "disconnected");
  });

  function updateHost(id: string, entry: Connection, host: DirectoryNode["host"]) {
    if (closed || connections.get(id) !== entry) return;
    entry.host = host;
    emit({ type: "host", nodeId: id, epoch: entry.epoch, host });
  }
  function publish(nodeId: string, status: DirectoryStatus, rows: readonly SessionSummary[] = []) {
    if (closed) return;
    const local = localId === nodeId;
    const remote = local ? undefined : remotes.get(nodeId);
    const label = local ? "本机" : remote?.label || "远程节点";
    const sessions = rows.filter(row => !row.archived).map(summary);
    const epoch = connections.get(nodeId)?.epoch ?? "";
    const api = connections.get(nodeId)?.system;
    const settings = api?.valid() ? (api.local ? "local" : "remote") :
      status === "restricted" && remote?.grantedScope === "remote_notifier" ? "basic" : undefined;
    const authorizationLost = status === "disconnected" && remote?.disconnectCategory === "auth_rejected";
    emit({ type: "node", node: { nodeId, label, local, host: connections.get(nodeId)?.host,
      driverNames: connections.get(nodeId)?.driverNames, remote: remoteSummary(remote), authorizationLost,
      canManageConnections: local && localManagement && !!bridge.connections, status, sessions, epoch, settings } });
  }

  async function open(welcome: WelcomeFrame, connectionGeneration: number | null) {
    const { nodeId, grantedScope } = welcome;
    const local = connectionGeneration === null;
    if (local !== (nodeId === localId)) return;
    const admin = local && grantedScope === "local_admin";
    if (!admin && grantedScope !== (local ? "local_owner" : "remote_client")) {
      publish(nodeId, "restricted");
      return;
    }
    const prefix = crypto.randomUUID() + "-";
    const entry: Connection = { epoch: prefix, connectionGeneration, driverNamesIssued: 0, driverNamesApplied: 0 };
    const active = () => !closed && connections.get(nodeId) === entry;
    connections.set(nodeId, entry);
    publish(nodeId, "loading");
    let pushed = false;
    let revision = 0;
    let watchFailed = false;
    function failWatch() {
      if (!active() || watchFailed) return;
      watchFailed = true;
      if (local) {
        disconnected = true;
        disconnectRevision++;
        release(nodeId, true);
      }
      publish(nodeId, "failed");
    }
    try {
      await manager.connectNode({
        nodeId, label: local ? "本机" : remotes.get(nodeId)?.label ?? "",
        kind: local ? "local" : "remote",
        hello: { protocolVersion: welcome.protocolVersion, productVersion: welcome.productVersion,
          clientKind: local ? "local_workbench" : "remote_session_client", features: ["sessions_summary"] },
        channelFactory: () => ({
          subscriptionPrefix: prefix,
          preAuthorizedWelcome: async () => active() ? welcome : null,
          send(frame) {
            if (!active() && frame.type !== "unsubscribe") return Promise.reject(new Error("未发送：连接已更换"));
            return connectionGeneration === null ? bridge.send(null, frame) : bridge.send(nodeId, frame, connectionGeneration);
          },
          onFrame(receive) {
            entry.receive = receive;
            return () => { delete entry.receive; };
          },
        }),
      });
      if (!active()) return;
      const valid = () => active() && !watchFailed;
      const driverTracker: DriverNamesTracker = {
        begin() {
          return valid() ? ++entry.driverNamesIssued : 0;
        },
        commit(ticket, harnesses) {
          if (!valid() || ticket <= 0 || ticket <= entry.driverNamesApplied) return;
          const next = extractHarnessNames(harnesses);
          if (!next) return;
          entry.driverNamesApplied = ticket;
          entry.driverNames = next;
          emit({ type: "drivers", nodeId, epoch: entry.epoch, driverNames: next });
        },
        evict(harnessId) {
          if (!valid()) return;
          entry.driverNamesApplied = ++entry.driverNamesIssued;
          if (!entry.driverNames || !Object.hasOwn(entry.driverNames, harnessId)) return;
          const next: Record<string, string> = {};
          for (const [key, value] of Object.entries(entry.driverNames)) {
            if (key !== harnessId) {
              Object.defineProperty(next, key, { value, enumerable: true, configurable: false, writable: false });
            }
          }
          entry.driverNames = Object.freeze(next);
          emit({ type: "drivers", nodeId, epoch: entry.epoch, driverNames: entry.driverNames });
        },
        invalidatePending() {
          if (!valid()) return;
          entry.driverNamesApplied = ++entry.driverNamesIssued;
        },
      };
      entry.system = systemApi(manager, nodeId, valid, local, welcome.productVersion, driverTracker);
      if (local && bridge.lifecycle) {
        const unavailable = () => updateHost(nodeId, entry, undefined);
        entry.stopHost = manager.subscribeWatch(nodeId, "host_status", ({ state }) => {
          if (state.nodeId !== nodeId || ![state.activeSessions, state.trustTamperedCount].every(n => Number.isSafeInteger(n) && n >= 0))
            return unavailable();
          updateHost(nodeId, entry, { active: state.activeSessions, degraded: state.keyProtection === "degraded_key_file",
            tampered: state.trustTamperedCount });
        }, { onClose: unavailable, onError: unavailable });
      }
      if (admin) {
        publish(nodeId, "restricted");
        return;
      }
      entry.api = sessionApi(manager, nodeId, valid, local, bridge.stage, async () => {
        if (!valid()) throw new Error("连接已变更");
        const ticket = ++revision;
        const result = await manager.sendCommand(nodeId, crypto.randomUUID(), "session_list", { includeArchived: false });
        if (valid() && ticket === revision) publish(nodeId, "ready", result.sessions);
      }, driverTracker);
      entry.unsubscribe = manager.subscribeWatch(nodeId, "sessions_summary", ({ state }) => {
        if (!active() || watchFailed) return;
        revision++;
        pushed = true;
        publish(nodeId, "ready", state);
      }, { onError: failWatch, onClose: failWatch });
      if (!active()) return;
      const result = await manager.sendCommand(nodeId, prefix + "list", "session_list", { includeArchived: false });
      if (active() && !pushed && !watchFailed) publish(nodeId, "ready", result.sessions);
    } catch {
      if (active() && !pushed) {
        if (local) failWatch();
        else publish(nodeId, "failed");
      }
    }
  }

  function applyRemote(state: RemoteState, enumerated = false) {
    if (closed || !state) return;
    const { nodeId, connectionGeneration, status } = state;
    if (nodeId === localId || !validRemoteIdentity(nodeId, connectionGeneration, status === "disconnected") ||
        !["connected", "connecting", "disconnected"].includes(status) ||
        !Array.isArray(state.acceptedFeatures)) return;
    const old = remotes.get(nodeId);
    if (old && connectionGeneration < old.connectionGeneration) return;
    if (!pool.accept(state)) return;
    if (old && connectionGeneration === old.connectionGeneration) {
      if (enumerated || (old.status === "connected" && status === "connecting")) return;
      if (old.status === "disconnected") {
        // 同代断开只补齐缺失分类或确认失权，不能被较弱的断线原因覆盖或重新激活。
        const lost = state.disconnectCategory === "auth_rejected" && old.disconnectCategory !== "auth_rejected";
        if (status !== "disconnected" || !state.disconnectCategory || (old.disconnectCategory && !lost)) return;
      } else if (old.status === status && old.grantedScope === state.grantedScope) return;
    }
    remotes.set(nodeId, state);
    if (!bootstrapped) return;
    release(nodeId);
    if (status !== "connected") {
      publish(nodeId, status);
      return;
    }
    void open({
      nodeId, grantedScope: state.grantedScope === "remote_client" ? "remote_client" : "unknown",
      protocolVersion: 1, productVersion: "", acceptedFeatures: [...state.acceptedFeatures],
    }, connectionGeneration);
  }

  function disconnectLocal() {
    if (closed) return;
    disconnectRevision++;
    disconnected = true;
    if (localId) {
      release(localId);
      publish(localId, "disconnected");
    }
  }

  async function reconnect() {
    const shell = bridge.lifecycle;
    if (!shell || closed || connecting || !disconnected || !bootstrapped) return false;
    const ticket = disconnectRevision;
    connecting = true;
    try {
      const next = await shell.reconnect();
      if (closed || ticket !== disconnectRevision || next.connected !== true || !next.nodeId?.trim() ||
          !["local_owner", "local_admin"].includes(next.grantedScope) || remotes.has(next.nodeId)) return false;
      if (localId && localId !== next.nodeId) emit({ type: "removed", nodeId: localId });
      localId = next.nodeId;
      localManagement = true;
      disconnected = false;
      await open(next, null);
      return !closed && !disconnected && ticket === disconnectRevision && !!connections.get(next.nodeId)?.system?.valid();
    } catch { return false; }
    finally { connecting = false; }
  }

  function dispose() {
    if (closed) return;
    closed = true;
    pool.dispose();
    for (const id of connections.keys()) release(id, true);
    for (const stop of listeners) void detach(stop);
    listeners.clear();
    remotes.clear();
  }

  async function register(pending: Promise<ReleaseListener>) {
    const stop = await pending;
    if (closed) await detach(stop);
    else listeners.add(stop);
  }

  async function start() {
    try {
      await Promise.all([
        register(bridge.on("auriga://server-frame", frame => {
          if (localId && frame.type === "goodbye") disconnectLocal();
          else if (localId) connections.get(localId)?.receive?.(frame);
        })),
        register(bridge.on("auriga://host-disconnected", disconnectLocal)),
        register(bridge.on("auriga://remote-server-frame", event => {
          if (closed || !event) return;
          const { nodeId, connectionGeneration, frame } = event;
          if (!frame || typeof frame !== "object" || nodeId === localId ||
              !validRemoteIdentity(nodeId, connectionGeneration)) return;
          const entry = connections.get(nodeId);
          if (frame.type === "goodbye") {
            const remote = remotes.get(nodeId);
            if (remote?.connectionGeneration !== connectionGeneration) return;
            const lost = ["device_revoked", "repairing_invalidated", "unauthorized"].includes(frame.reason);
            // 同代失权告别可能先于在线状态，或晚于释放通道的离线状态。
            if (!lost && entry?.connectionGeneration !== connectionGeneration) return;
            applyRemote({ ...remote, status: "disconnected", grantedScope: null, acceptedFeatures: [],
              disconnectCategory: lost ? "auth_rejected" : null });
          } else if (entry?.connectionGeneration === connectionGeneration) entry.receive?.(frame);
        })),
        register(bridge.on("auriga://remote-node-state", state => applyRemote(state))),
      ]);
      if (closed) return;
      const local = await bridge.bootstrap();
      if (closed) return;
      const { platform } = local;
      if (platform === "tauri-windows" || platform === "tauri-macos" || platform === "tauri-linux")
        bridge.setPlatform?.(platform);
      bootstrapped = true;
      localId = local.nodeId?.trim() ? local.nodeId : undefined;
      localManagement = !!localId && ["local_owner", "local_admin"].includes(local.grantedScope);
      if (!localId || disconnected || local.connected !== true) disconnectLocal();
      else void open(local, null);
      const early = [...remotes.values()];
      remotes.clear();
      for (const remote of early) applyRemote(remote);
    } catch {
      if (!closed) emit({ type: "error", source: "host" });
      dispose();
      return;
    }
    try {
      const rows = await bridge.remotes();
      if (closed) return;
      for (const remote of rows) applyRemote(remote, true);
      emit({ type: "enumerated", nodeIds: rows.map(row => row.nodeId) });
    } catch {
      if (!closed) {
        emit({ type: "error", source: "remotes" });
        emit({ type: "enumerated", nodeIds: [] });
      }
    }
  }
  void start();
  function sessions(nodeId: string, epoch: string) {
    const entry = connections.get(nodeId);
    return entry?.epoch === epoch ? entry.api : undefined;
  }
  function system(nodeId: string, epoch: string) {
    const entry = connections.get(nodeId);
    return entry?.epoch === epoch && entry.system?.valid() ? entry.system : undefined;
  }
  return { dispose, reconnect, sessions, system, nodeApi: pool.api };
}
