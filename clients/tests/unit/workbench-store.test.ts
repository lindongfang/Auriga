import { describe, expect, it } from "vitest";
import {
  canManageHost,
  canReadSessions,
  canWriteSessions,
  createWorkbenchStore,
} from "../../apps/desktop-workbench/src/workbench/workbench-store.js";
import { parseMockScopeFromSearch } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";

describe("WP2 workbench permissions, reconnect state & mock scope parser", () => {
  it("严格区分会话读取、会话写入与宿主管理三元权限矩阵", () => {
    expect(canReadSessions("local_owner")).toBe(true);
    expect(canReadSessions("remote_client")).toBe(true);
    expect(canReadSessions("local_admin")).toBe(false);
    expect(canReadSessions("remote_notifier")).toBe(false);
    expect(canReadSessions("unknown")).toBe(false);

    expect(canWriteSessions("local_owner")).toBe(true);
    expect(canWriteSessions("remote_client")).toBe(true);
    expect(canWriteSessions("local_admin")).toBe(false);
    expect(canWriteSessions("remote_notifier")).toBe(false);
    expect(canWriteSessions("unknown")).toBe(false);

    expect(canManageHost("local_owner")).toBe(true);
    expect(canManageHost("local_admin")).toBe(true);
    expect(canManageHost("remote_client")).toBe(false);
    expect(canManageHost("remote_notifier")).toBe(false);
    expect(canManageHost("unknown")).toBe(false);
  });

  it("resetForReconnect 复位连接状态与错误提示同时保留 selectedSessionId", () => {
    const store = createWorkbenchStore();
    store.setConnected("node-1", "local_owner");
    store.selectSession("sess-alpha");
    store.setDisconnected("daemon exited");
    store.setStatusBanner("old error");
    store.setHostStatus({
      nodeId: "node-1",
      protocolVersion: 1,
      productVersion: "0.1.0",
      activeSessions: 2,
      remoteGatewayEnabled: false,
    });

    store.resetForReconnect();
    expect(store.state.connected).toBe(false);
    expect(store.state.disconnectReason).toBeNull();
    expect(store.state.statusBanner).toBeNull();
    expect(store.state.hostStatus).toBeNull();
    expect(store.state.selectedSessionId).toBe("sess-alpha");
  });

  it("正确解析预览 URL 中的 scope 查询参数", () => {
    expect(parseMockScopeFromSearch("")).toBe("local_owner");
    expect(parseMockScopeFromSearch("?scope=local_admin")).toBe("local_admin");
    expect(parseMockScopeFromSearch("?scope=remote_notifier")).toBe("remote_notifier");
    expect(parseMockScopeFromSearch("?scope=invalid")).toBe("local_owner");
  });
});
