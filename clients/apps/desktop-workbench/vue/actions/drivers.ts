import type { SystemApi } from "../backend/api";
import { driverState } from "../models/drivers";
import { driverUpdate, type DriverDraft } from "../shared/drivers";

type Port = SystemApi["drivers"];
export function driverActions(api?: SystemApi, interrupted?: () => void) {
  const state = driverState<Awaited<ReturnType<Port["list"]>>>();
  let generation = 0;
  let open = false;
  function clear() {
    if (state.submitting) interrupted?.();
    open = false;
    generation++;
    Object.assign(state, { list: null, busy: false, submitting: false, notice: "", removing: "", result: "" });
  }
  const available = () => open && api?.local && api.valid() && !state.busy;
  async function run(write?: (port: Port) => Promise<string>) {
    if (!api || !available() || (write && !state.list)) return;
    const ticket = ++generation;
    const current = () => open && ticket === generation && api.valid();
    state.busy = true;
    state.submitting = !!write;
    state.notice = state.removing = state.result = "";
    state.list = null;
    try {
      if (write) {
        const result = await write(api.drivers);
        if (!current()) return;
        state.submitting = false;
        state.result = result;
      }
      const list = await api.drivers.list();
      if (current()) state.list = list;
    } catch (error) {
      if (current() && state.submitting && api.drivers.rejected(error)) {
        state.notice = "宿主拒绝操作，请核对驱动配置与权限后刷新";
        return;
      }
      if (current()) state.notice = state.result ? "刷新驱动列表失败，请手动刷新" :
        write ? "操作结果未知，请先刷新核对" : "读取驱动失败，请稍后刷新";
    } finally { if (current()) state.busy = state.submitting = false; }
  }
  function save(draft: DriverDraft, editing?: string) {
    const list = state.list;
    if (!available() || !list || state.removing) return;
    const row = list.rows.find(r => r.id === editing);
    if (editing !== undefined && !row) return "目标驱动已失效";
    const payload = driverUpdate(draft, row);
    if (typeof payload === "string") return payload;
    if (!row && [...list.rows, ...list.catalog].some(r => r.id.toLowerCase() === payload.harnessId))
      return "该标识已集成或位于可用目录中";
    void run(port => port.update(payload));
  }
  function removable(id: string) {
    return available() && state.list?.rows.some(r => r.id === id && r.removable);
  }
  return {
    state, clear, save,
    enter() { open = true; return run(); },
    refresh: () => run(),
    add(id: string) {
      if (!state.removing && state.list?.catalog.some(c => c.id === id))
        return run(port => port.update({ harnessId: id, enabled: true }));
    },
    ask(id: string) { if (removable(id)) state.removing = id; },
    confirm() {
      const id = state.removing;
      if (id && removable(id)) return run(port => port.remove(id));
    },
    reload() { if (!state.removing) return run(port => port.reload()); },
  };
}
