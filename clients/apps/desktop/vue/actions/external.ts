import { prepareOptions } from "../shared/native-options";
import type { SessionApi } from "../backend/api";
import type { Generation } from "../models/timeline";
import { externalState } from "../models/external";
import { checkAttachment, type NativeRow } from "../shared/external";

// 同一连接可多次进入管理视图。写命令的生命周期独立于预览窗口。
const operations = new WeakMap<SessionApi, {
  inFlight: Set<string>; adopted: Map<string, string>; unknown: Set<string>;
}>();
const warning = "接管结果未知，请先核对会话列表，勿重复提交";

export function externalActions(api: SessionApi, available: (path: string) => boolean,
  activate: (id: string, generation: NonNullable<Generation>, target: NativeRow, mode: "register" | "send") => Promise<boolean>) {
  const state = externalState();
  if (!operations.has(api)) operations.set(api, { inFlight: new Set(), adopted: new Map(), unknown: new Set() });
  const { inFlight, adopted, unknown } = operations.get(api)!;
  const key = (row: NativeRow) => JSON.stringify([row.workspacePath, row.harnessId, row.nativeSessionId]);
  let version = 0;
  let disposed = false;
  const current = (ticket: number) => !disposed && version === ticket && api.valid();
  const cursors = new Set<string>();

  function release(id: string, ticket: number) {
    void api.release(id).catch(() => {
      if (current(ticket)) state.notice = "附件释放未确认，请核对原节点状态。";
    });
  }
  function close() {
    if (!state.pending) state.attachments.forEach(a => release(a.blobId, version));
    version++;
    cursors.clear();
    Object.assign(state, { directory: "", drivers: [], driver: undefined, rows: [], cursor: null,
      loading: false, notice: "", selected: undefined, preview: null, text: "", effort: "", turnOptions: {},
      attachments: [], uploading: 0, pending: false, uncertain: false, needsCheck: false });
  }

  async function browse(path: string) {
    if (disposed || !api.valid() || !available(path) || state.pending) return;
    close();
    const ticket = version;
    state.directory = path;
    state.loading = true;
    try {
      const drivers = await api.drivers();
      if (!current(ticket)) return;
      state.drivers = drivers;
      if (drivers[0]) return query(drivers[0].id);
      state.notice = "没有已启用的驱动";
    } catch { if (current(ticket)) state.notice = "无法读取驱动配置"; }
    finally { if (current(ticket)) state.loading = false; }
  }

  async function query(id: string, more = false) {
    const driver = state.drivers.find(d => d.id === id);
    if (!driver || state.selected || !current(version) || !available(state.directory)) return;
    if (more && (!state.cursor || state.loading || state.driver !== driver)) return;
    if (!more) {
      state.rows = [];
      state.cursor = null;
      cursors.clear();
    }
    const ticket = ++version;
    const path = state.directory;
    state.driver = driver;
    state.loading = true;
    state.notice = "";
    try {
      const page = await api.externalList(path, id, state.cursor);
      if (!current(ticket)) return;
      if (!page) { state.notice = "当前驱动暂不支持浏览外部会话"; return; }
      const rows = new Map(state.rows.map(r => [r.nativeSessionId, r]));
      for (const row of page.sessions) {
        if (row.workspacePath !== path || row.harnessId !== id || !row.nativeSessionId.trim()) throw new Error();
        const registered = row.registeredSessionId || adopted.get(key(row)) || rows.get(row.nativeSessionId)?.registeredSessionId;
        rows.set(row.nativeSessionId, registered ? { ...row, registeredSessionId: registered } : row);
      }
      state.rows = [...rows.values()];
      if (state.cursor) cursors.add(state.cursor);
      state.cursor = page.nextCursor && !cursors.has(page.nextCursor) ? page.nextCursor : null;
    } catch { if (current(ticket)) state.notice = "读取外部会话失败，请重新选择驱动"; }
    finally { if (current(ticket)) state.loading = false; }
  }

  async function preview(row: NativeRow) {
    if (!current(version) || state.selected || !state.rows.includes(row) || row.registeredSessionId ||
        row.harnessId !== state.driver?.id || row.workspacePath !== state.directory || !available(state.directory)) return;
    const ticket = ++version;
    state.selected = row;
    state.notice = "";
    state.loading = true;
    try {
      const page = await api.preview(row);
      if (!current(ticket)) return;
      if (!page) { state.notice = "当前驱动不支持预览"; return; }
      if (page.nativeSessionId !== row.nativeSessionId) throw new Error();
      state.preview = page;
      if (unknown.has(key(row))) state.needsCheck = true;
    } catch { if (current(ticket)) state.notice = "读取外部预览失败"; }
    finally { if (current(ticket)) state.loading = false; }
  }

  async function attach(file: File) {
    if (state.locked || !current(version)) return;
    const checked = checkAttachment(file, !!state.driver?.images);
    if (typeof checked === "string") { state.notice = checked; return; }
    const ticket = version;
    state.uploading++;
    state.notice = "";
    try {
      const blobId = await api.upload(file);
      if (!current(ticket)) return release(blobId, ticket);
      state.attachments = [...state.attachments, { blobId, name: file.name, image: checked.image }];
    } catch { if (current(ticket)) state.notice = "附件上传失败"; }
    finally { if (current(ticket)) state.uploading--; }
  }
  function remove(id: string) {
    if (state.locked || !state.attachments.some(a => a.blobId === id)) return;
    state.attachments = state.attachments.filter(a => a.blobId !== id);
    release(id, version);
  }

  async function adopt(send: boolean) {
    const target = state.selected;
    if (!target || state.locked || state.uploading || !current(version) || !available(state.directory)) return;
    if (!send && Object.keys(state.turnOptions).length) {
      state.notice = "请先清除单轮选项，或发送并接管";
      return;
    }
    if (send ? !state.text.trim() : state.text.length || state.attachments.length || state.effort) {
      state.notice = send ? "请补充消息正文后再接管" : "请先清空草稿和附件，或发送并接管";
      return;
    }
    if (target.harnessId !== state.driver?.id || (state.effort && !state.driver.options?.efforts.includes(state.effort))) {
      state.notice = "驱动能力已变化，请重新选择后再接管";
      return;
    }
    const selected = prepareOptions(state.driver.options?.descriptors, "turn", state.turnOptions, true);
    if (selected.error) { state.notice = selected.error; return; }
    const operation = key(target);
    if (unknown.has(operation)) { state.needsCheck = true; return; }
    if (inFlight.has(operation) || adopted.has(operation)) {
      state.notice = "该会话已提交接管，请刷新列表核对";
      return;
    }
    inFlight.add(operation);
    const ids = state.attachments.map(a => a.blobId);
    const ticket = version;
    state.pending = true;
    state.notice = "";
    try {
      const result = await api.adopt(target, send ? state.text : null, ids, state.effort, send ? selected.values : undefined);
      if (!result) {
        if (current(ticket)) state.notice = "宿主拒绝接管，请检查权限与驱动支持";
        else ids.forEach(id => release(id, ticket));
        return;
      }
      if (!result.sessionId || !result.generation || (send && !result.runId)) throw new Error();
      adopted.set(operation, result.sessionId);
      if (!current(ticket)) return;
      state.attachments = [];
      state.turnOptions = {};
      state.uncertain = true;
      state.notice = "已接管，请刷新列表核对会话";
      try {
        await api.refresh();
        if (current(ticket)) await activate(result.sessionId, result.generation, target, send ? "send" : "register");
      } catch { if (current(ticket)) state.notice = "已接管，刷新失败，请返回列表重新读取"; }
    } catch {
      unknown.add(operation);
      if (!current(ticket)) return;
      state.attachments = [];
      state.turnOptions = {};
      state.uncertain = true;
      state.needsCheck = true;
      state.notice = warning;
    } finally {
      inFlight.delete(operation);
      if (current(ticket)) state.pending = false;
    }
  }
  function checked() {
    if (!state.selected || !current(version) || state.pending || !unknown.delete(key(state.selected))) return;
    state.uncertain = false;
    state.needsCheck = false;
    state.notice = "";
  }
  return { state, checked, browse, query, preview, attach, remove, adopt, close, dispose() { disposed = true; close(); } };
}
