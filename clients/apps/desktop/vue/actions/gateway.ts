import type { SystemApi } from "../backend/api";
import { gatewayState } from "../models/gateway";
import { address, fingerprint, type Request, type Device, type Role } from "../shared/gateway";

type Port = SystemApi["gateway"];
type Approval = NonNullable<Awaited<ReturnType<Port["decide"]>>>;

export function gatewayActions(api?: SystemApi, interrupted?: () => void) {
  const state = gatewayState();
  let generation = 0;
  let tab = "";
  let interval: ReturnType<typeof setInterval> | undefined;
  let unsubscribe: (() => void) | undefined;
  let issued: { code: string; expires: number } | undefined;
  let approved: Approval | undefined;
  let revision = 0;
  let copyTicket = 0;
  const current = (ticket: number) => !!tab && ticket === generation && api?.local && api.valid();
  const ready = () => current(generation) && !state.busy && !state.failed;
  function forget() {
    copyTicket++;
    issued = undefined;
    state.seconds = 0;
  }
  function clear() {
    if (state.submitting) interrupted?.();
    generation++;
    tab = "";
    clearInterval(interval);
    unsubscribe?.();
    unsubscribe = undefined;
    approved = undefined;
    forget();
    Object.assign(state, gatewayState());
  }
  function fail() {
    state.failed = true;
    state.result = "";
    approved = undefined;
    state.confirm = null;
    state.devices = [];
    state.pending = [];
    state.gateway = null;
    forget();
    state.notice = "管理数据更新失败，请刷新核对";
  }
  function matchesApproval(target: Approval) {
    return state.devices.some(device => device.device === target.device && device.role === target.role &&
      device.generation === target.generation && device.fingerprint === target.fingerprint);
  }
  function checkApproval() {
    if (!approved || matchesApproval(approved)) return true;
    approved = undefined;
    state.result = "";
    state.notice = "当前设备授权未确认，请刷新信任设备核对";
    return false;
  }
  function reconcile() {
    const c = state.confirm;
    if ((c?.kind === "decide" && !pending(c.item)) || (c?.kind === "revoke" && !paired(c.item))) {
      state.confirm = null;
      state.notice = "目标已发生变化，请重新核对";
    }
  }
  function pending(item: Request) {
    return state.pending.some(r => r.id === item.id && r.device === item.device && r.role === item.role &&
      r.fingerprint === item.fingerprint && r.expires === item.expires && r.expires > Date.now());
  }
  function paired(item: Device) {
    return state.devices.some(d => d.device === item.device && d.role === item.role && d.generation === item.generation &&
      d.fingerprint === item.fingerprint && d.count === item.count && d.bound === item.bound);
  }
  async function load(ticket: number, port: Port) {
    const seen = revision;
    state.polling = true;
    try {
      if (tab === "信任设备") {
        const devices = await port.devices();
        if (current(ticket) && !state.failed && seen === revision) state.devices = devices;
      } else {
        const [gateway, requests] = await Promise.all([port.status(), port.pending()]);
        if (!current(ticket) || state.failed) return;
        const previous = state.gateway;
        if (!gateway.enabled || previous?.fingerprint !== gateway.fingerprint || previous.address !== gateway.address)
          forget();
        if (state.confirm?.kind === "toggle" && (previous?.enabled !== gateway.enabled ||
            previous.fingerprint !== gateway.fingerprint || previous.mode !== gateway.mode || previous.address !== gateway.address))
          state.confirm = null;
        state.gateway = gateway;
        state.pending = requests;
      }
      if (current(ticket)) reconcile();
    } catch { if (current(ticket) && !state.failed && (tab !== "信任设备" || seen === revision)) fail(); }
    finally { if (current(ticket)) state.polling = false; }
  }
  function tick(ticket: number) {
    if (!current(ticket)) return;
    if (issued) {
      state.seconds = Math.max(0, Math.ceil((issued.expires - Date.now()) / 1000));
      if (!state.seconds) forget();
    }
    if (state.pending.some(p => p.expires <= Date.now())) {
      state.pending = state.pending.filter(p => p.expires > Date.now());
      reconcile();
    }
  }
  async function enter(page: string) {
    if (!api?.local || !api.valid() || state.busy || state.polling) return;
    clear();
    tab = page;
    const ticket = generation;
    const port = api.gateway;
    let elapsed = 0;
    try {
      unsubscribe = port.watch(rows => {
        if (!current(ticket) || state.failed) return;
        revision++;
        state.devices = rows;
        checkApproval();
        reconcile();
      }, () => { if (current(ticket)) fail(); });
    } catch { fail(); return; }
    if (page !== "信任设备") {
      interval = setInterval(() => {
        if (!current(ticket)) return;
        tick(ticket);
        if (++elapsed % 5 === 0 && ready() && !state.polling) void load(ticket, port);
      }, 1000);
    }
    await load(ticket, port);
  }
  async function submit(work: (port: Port) => Promise<void | Approval>, result: string) {
    if (!api || !ready() || state.polling) return;
    const ticket = generation;
    const seen = revision;
    approved = undefined;
    state.busy = state.submitting = true;
    state.confirm = null;
    state.result = state.notice = "";
    try {
      const receipt = await work(api.gateway);
      if (!current(ticket)) return;
      state.submitting = false;
      if (state.failed) return;
      if (receipt) {
        const beforeRead = revision;
        const rows = await api.gateway.devices();
        if (!current(ticket) || state.failed) return;
        // 读取时的新推送优先。回执前已见撤销也不能被迟到的查询覆盖。
        if (beforeRead === revision && (seen === revision || matchesApproval(receipt))) state.devices = rows;
        approved = receipt;
      }
      if (checkApproval()) state.result = result;
      if (!state.failed) await load(ticket, api.gateway);
    } catch (error) {
      if (!current(ticket)) return;
      fail();
      state.notice = !state.submitting ? "已收到裁决回执，设备授权未确认，请刷新核对" :
        api.rejected(error) ? "宿主拒绝操作，请刷新核对" : "操作结果未知，请刷新核对";
    } finally {
      if (current(ticket)) state.busy = state.submitting = false;
    }
  }
  function confirm(grant: Role) {
    const c = state.confirm;
    if (!c || !ready() || state.polling) return;
    if (c.kind === "toggle") {
      forget();
      return submit(port => port.toggle(c.gateway), c.gateway.enabled ? "网关已关闭" : "网关已开启");
    }
    if (c.kind === "decide" && pending(c.item)) {
      if (c.approve && c.item.role === "notifier" && grant !== "notifier") return;
      if (!c.approve) grant = c.item.role;
      return submit(port => port.decide(c.item, c.approve, grant), c.approve ? "已批准" : "已拒绝");
    }
    if (c.kind === "revoke" && paired(c.item)) return submit(port => port.revoke(c.item.device), "已撤销");
    reconcile();
  }
  function issue() {
    const gateway = state.gateway;
    if (!gateway?.enabled || !gateway.mode || !fingerprint(gateway.fingerprint) || !address(gateway.address) ||
        state.confirm || !ready() || state.polling) return;
    forget();
    const ticket = generation;
    return submit(async port => {
      const code = await port.issue(gateway);
      if (current(ticket)) { issued = code; tick(ticket); }
    }, "已签发短期配对码");
  }
  async function copy(write: (text: string) => Promise<void>) {
    const code = issued;
    const ticket = generation;
    if (!code || !ready() || state.polling || code.expires <= Date.now()) return;
    const attempt = ++copyTicket;
    state.result = "";
    state.notice = "";
    try {
      await write(code.code);
      if (current(ticket) && issued === code && copyTicket === attempt && code.expires > Date.now()) {
        state.notice = "";
        state.result = "已复制，请仅向受信任的设备提供";
      }
    } catch {
      if (current(ticket) && issued === code && copyTicket === attempt) {
        state.result = "";
        state.notice = "复制失败，请检查剪贴板权限";
      }
    }
  }
  return { state, enter, clear, issue, copy, confirm,
    cancel() { state.confirm = null; },
    refresh: () => tab && enter(tab),
    toggle(input: string) {
      const g = state.gateway;
      if (!g || !ready()) return;
      const value = g.enabled ? g.address : input.trim();
      if (!g.mode || !address(value) || !fingerprint(g.fingerprint)) {
        state.notice = "请核对监听地址、TLS 模式与指纹";
        return;
      }
      state.confirm = { kind: "toggle", gateway: { ...g, address: value } };
    },
    decide(item: Request, approve: boolean) {
      if (ready() && pending(item)) state.confirm = { kind: "decide", item: { ...item }, approve };
    },
    revoke(item: Device) {
      if (ready() && paired(item)) state.confirm = { kind: "revoke", item };
    },
  };
}
