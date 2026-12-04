import { describe, expect, it } from "vitest";
import { canWriteSessions } from "../../apps/desktop-workbench/src/workbench/workbench-store.js";
import { parseMockScopeFromSearch } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";

describe("WP4 workbench permissions & mock scope parser", () => {
  it("仅授予 local_owner 与 remote_client 会话写权限，local_admin / remote_notifier / unknown 一律只读", () => {
    expect(canWriteSessions("local_owner")).toBe(true);
    expect(canWriteSessions("remote_client")).toBe(true);
    expect(canWriteSessions("local_admin")).toBe(false);
    expect(canWriteSessions("remote_notifier")).toBe(false);
    expect(canWriteSessions("unknown")).toBe(false);
  });

  it("正确解析预览 URL 中的 scope 查询参数", () => {
    expect(parseMockScopeFromSearch("")).toBe("local_owner");
    expect(parseMockScopeFromSearch("?scope=local_admin")).toBe("local_admin");
    expect(parseMockScopeFromSearch("?scope=remote_notifier")).toBe("remote_notifier");
    expect(parseMockScopeFromSearch("?scope=invalid")).toBe("local_owner");
  });
});
