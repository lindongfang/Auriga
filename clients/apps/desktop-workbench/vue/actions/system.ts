import type { SystemApi } from "../backend/api";
import { gatewayActions } from "./gateway";
import { driverActions } from "./drivers";
import { operationState } from "../models/system";
import { backupPath } from "../shared/system";

type Result<K extends "stats" | "compact" | "doctor" | "backup"> = Awaited<ReturnType<SystemApi[K]>>;

export function settingsActions(api?: SystemApi, interrupted?: (scope: string) => void) {
  const state = operationState<Result<"stats">, Result<"compact">, Result<"doctor">, Result<"backup">>();
  const drivers = driverActions(api, () => interrupted?.("本机驱动"));
  const gateway = gatewayActions(api, () => interrupted?.("远程接入管理"));
  let version = 0;
  let closed = false;
  const active = (ticket: number) => !closed && version === ticket && api?.valid();
  function clear() {
    gateway.clear();
    drivers.clear();
    version++;
    Object.assign(state, { busy: false, notice: "", confirmation: false, stats: null, compacted: null, report: null, backup: null });
  }
  async function run(tab: string, work: (port: SystemApi, ticket: number) => Promise<void>, failure: string) {
    if (!api || !active(version) || state.busy || state.tab !== tab) return;
    const ticket = ++version;
    state.busy = true;
    state.notice = "";
    try { await work(api, ticket); }
    catch { if (active(ticket)) state.notice = failure; }
    finally { if (active(ticket)) state.busy = false; }
  }
  function refresh() {
    return run("存储空间", async (port, ticket) => {
      const stats = await port.stats();
      if (active(ticket)) state.stats = stats;
    }, "读取存储账单失败");
  }
  function select(tab: string) {
    if (closed || state.tab === tab) return;
    clear();
    state.tab = tab;
    if ((tab === "网关服务" || tab === "信任设备") && api?.local) return gateway.enter(tab);
    if (tab === "智能体驱动" && api?.local) return drivers.enter();
    if (tab === "存储空间") return refresh();
  }
  function confirm() {
    if (!state.confirmation || !state.stats) return;
    state.confirmation = false;
    return run("存储空间", async (port, ticket) => {
      state.compacted = null;
      const result = await port.compact();
      if (!active(ticket)) return;
      state.compacted = result;
      state.stats = null;
      try {
        const stats = await port.stats();
        if (active(ticket)) state.stats = stats;
      } catch { if (active(ticket)) state.notice = "瘦身已完成，刷新账单失败"; }
    }, "瘦身结果未知，请刷新账单核对");
  }
  function doctor() {
    return run("运行诊断", async (port, ticket) => {
      state.report = null;
      const report = await port.doctor();
      if (active(ticket)) state.report = report;
    }, "诊断失败，请核对连接和权限");
  }
  function backup(path: string) {
    if (state.busy || closed || !api?.local || state.tab !== "数据备份") return;
    state.backup = null;
    if (!backupPath(path)) {
      state.notice = "请输入包含文件名的绝对路径，不支持相对路径或 ~";
      return;
    }
    return run("数据备份", async (port, ticket) => {
      const result = await port.backup(path);
      if (active(ticket)) state.backup = result;
    }, "备份结果未知，请先核对目标文件");
  }
  function shutdown() {
    if (!api?.local || api.stopping() || !state.confirmation || state.tab !== "节点连接") return;
    state.confirmation = false;
    return run("节点连接", async (port, ticket) => {
      try {
        const accepted = await port.shutdown();
        if (active(ticket)) state.notice = accepted ? "宿主已受理停机请求，等待断开" : "宿主未受理停机请求";
      } catch (error) {
        if (!port.rejected(error)) throw error;
        if (active(ticket)) state.notice = "宿主拒绝停机请求";
      }
    }, "停机结果未知，请核对宿主状态");
  }
  return { state, shutdown, stopping: () => api?.stopping(), gateway, drivers, select, refresh, doctor, backup, confirm, version: api?.version ?? "未提供",
    dispose() { closed = true; clear(); } };
}
export type Settings = ReturnType<typeof settingsActions>;
