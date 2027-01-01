import type { NodeConnection, NodeConnectionState, NodeCursor, NodeScope } from '@auriga/client';
import { approvalCard, type Decision } from '../features/approvals/card.js';
import { Timeline } from '../features/sessions/timeline.js';
import { Options, turnFields } from '../features/sessions/options.js';
import { diffView } from '../features/workspace/diff.js';
import {
  active, present, rows, security, snapshot, statuses, strings, type ActivityView, type Approval,
  type ConfigField, type Driver, type Entry, type NativeSession, type Session, type Snapshot, type SyncPhase,
} from '../query/direct.js';
import { Commands } from '../query/commands.js';
import { button, byId, element, message } from './dom.js';

type Online = Extract<NodeConnectionState, { status: 'online' }>;
type Payload = Record<string, unknown>;

function failure(error: unknown) {
  const text = error instanceof Error ? error.message : String(error);
  if (text === 'HTTP 409') return '状态已变化，请查看最新结果。';
  if (text === 'HTTP 403') return '节点拒绝了此操作，请核对工作区授权。';
  return '请求失败。' + text;
}

export class Workbench {
  readonly root = element('div', undefined, 'workbench');
  private readonly workspace: HTMLSelectElement;
  private readonly driver: HTMLSelectElement;
  private readonly model: HTMLSelectElement;
  private readonly prompt: HTMLTextAreaElement;
  private readonly drawer: HTMLDialogElement;
  private readonly timeline: Timeline;
  private readonly options: Options;
  private readonly cards = new Map<string, HTMLFormElement>();
  private readonly commands: Commands;
  private state: Snapshot = { sessions: [], approvals: [] };
  private drivers: Driver[] = [];
  private skills: string[] = [];
  private native: NativeSession[] = [];
  private selected = '';
  private visible = false;
  private historyVersion = 0;
  private firstLoad = true;
  private reading: { changes: Map<string, NodeCursor>; again: boolean } | undefined;
  private phase: SyncPhase = 'syncing';
  private scheduledSync: ReturnType<typeof setTimeout> | undefined;
  private expiry: ReturnType<typeof setTimeout> | undefined;
  private needHistory = false;
  private selection = 0;
  private loading = false;
  private readonly unsubscribe: () => void;

  constructor(private readonly scope: NodeScope, private readonly connection: NodeConnection, online: Online) {
    this.commands = new Commands(connection);
    this.root.append(byId<HTMLTemplateElement>('bench').content.cloneNode(true));
    this.workspace = this.el('workspaces');
    this.driver = this.el('drivers');
    this.model = this.el('models');
    this.prompt = this.el('prompt');
    this.drawer = this.el('drawer');
    this.timeline = new Timeline(this.el('timeline'), this.el('scroll'));
    this.options = new Options(this.el('chips'));
    this.el('node-id').textContent = scope.endpoint.nodeId;
    this.el('device-id').textContent = online.deviceId;
    message(this.el('caution'), scope.endpoint.baseUrl.startsWith('http:')
      ? 'HTTP 明文连接。请仅在可信网络中使用。' : '');
    this.el('menu').onclick = () => this.menu(true);
    this.el('shade').onclick = () => this.menu(false);
    this.el('dismiss').onclick = () => this.drawer.close();
    this.el('new-session').onclick = () => this.choose();
    this.el('takeover').onclick = () => this.takeover();
    this.el('pending').onclick = () => this.pending();
    this.el('refresh').onclick = () => {
      void this.sync(true);
      void this.loadDrivers(this.driver.value);
    };
    this.el('diff').onclick = () => void this.diff();
    this.el('settings').onclick = () => void this.settings();
    this.el('stop').onclick = () => void this.control('interrupt');
    this.el('close-session').onclick = () => this.confirmClose();
    this.workspace.onchange = () => this.choose();
    this.driver.onchange = () => {
      this.options.clear();
      this.selection++;
      this.paint();
      void this.loadCatalog();
    };
    const compose = this.el<HTMLFormElement>('compose');
    compose.onsubmit = (event) => {
      event.preventDefault();
      void this.send();
    };
    this.prompt.onkeydown = (event) => {
      if (!event.isComposing && (event.ctrlKey || event.metaKey) && event.key === 'Enter') {
        event.preventDefault();
        compose.requestSubmit();
      }
    };
    this.unsubscribe = connection.subscribe((data, cursor) => this.consume(data, cursor));
  }

  private el<T extends HTMLElement = HTMLElement>(id: string) {
    return byId<T>(id, this.root);
  }

  private get current() {
    return this.state.sessions.find((item) => item.session_id === this.selected);
  }

  private get harness() {
    return this.drivers.find((item) => item.driver_id === this.driver.value);
  }

  activate(online: Online) {
    this.visible = true;
    this.phase = 'syncing';
    const prior = this.workspace.value;
    this.workspace.replaceChildren(...online.workspaces.map((w) => new Option(w.name, w.workspaceId)));
    if (online.workspaces.some((w) => w.workspaceId === prior)) this.workspace.value = prior;
    else this.choose(undefined, this.firstLoad);
    this.connection.viewSession(this.selected || null);
    if (!this.workspace.value) {
      this.notice('节点尚未授权工作区。请在启动节点时指定 --workspace。');
    } else {
      void this.sync(true);
    }
    this.paint();
  }

  deactivate() {
    this.visible = false;
    this.phase = 'syncing';
    this.reading = undefined;
    this.historyVersion++;
    clearTimeout(this.expiry);
    this.connection.viewSession(null);
    this.drawer.close();
    this.menu(false);
  }

  dispose() {
    this.deactivate();
    this.unsubscribe();
    clearTimeout(this.scheduledSync);
    this.selection++;
    this.root.remove();
  }

  private menu(open: boolean) {
    this.root.classList.toggle('open', open);
    this.el('menu').setAttribute('aria-expanded', String(open));
  }

  private notice(text: string) {
    message(this.el('notice'), text);
  }

  private scheduleSync() {
    this.scheduledSync ??= setTimeout(() => void this.sync(), 32);
  }

  private consume(data: Payload, cursor: NodeCursor | null) {
    if (data.type === 'external' && data.session_id !== this.selected) return;
    if (data.type === 'reset' || data.type === 'changed' || data.type === 'external') {
      if (data.type === 'reset') {
        this.reading = undefined;
        this.historyVersion++;
        this.phase = 'syncing';
        if (this.visible) this.paint();
      }
      this.needHistory ||= data.type !== 'changed';
      if (this.reading) {
        this.reading.again = true;
        if (data.type === 'changed' && typeof data.session_id === 'string' && cursor) {
          this.reading.changes.set(data.session_id, cursor);
        }
      } else this.scheduleSync();
      return;
    }
    if (data.session_id !== this.selected || !this.selected) return;
    let text = typeof data.text === 'string' ? data.text : JSON.stringify(data, null, 2);
    if (data.type === 'extension' && typeof data.payload_json === 'string') {
      text = [data.namespace, data.event_type, data.text, data.payload_json].filter(Boolean).join('\n');
    }
    if (data.type === 'error' || data.type === 'diverged') this.notice(text);
    if (['stream', 'extension', 'diverged', 'error'].includes(String(data.type))) {
      this.el('intro').hidden = true;
      this.timeline.stream({ text, role: String(data.role ?? data.type) });
    }
  }

  private async sync(forceHistory = false) {
    clearTimeout(this.scheduledSync);
    this.scheduledSync = undefined;
    if (!this.visible) return;
    this.needHistory ||= forceHistory;
    const request = { changes: new Map<string, NodeCursor>(), again: false };
    this.reading = request;
    try {
      const data = await this.connection.api('snapshot');
      if (request !== this.reading) return;
      const state = snapshot(data);
      const through = await this.connection.waitForSnapshot(data.cursor);
      if (request !== this.reading) return;
      // Later events only invalidate their own rows. A noisy neighbour must
      // never prevent an unrelated approval from reaching the screen.
      const syncing = new Set<string>();
      for (const [id, cursor] of request.changes) {
        if (cursor.nodeBootId !== through.nodeBootId || cursor.nodeSequence > through.nodeSequence) syncing.add(id);
      }
      state.syncing = syncing;
      this.phase = 'current';
      const old = this.current;
      this.state = state;
      const reload = this.needHistory;
      this.needHistory = syncing.has(this.selected);
      if (this.firstLoad) {
        const { activities, approvals } = present(state, this.phase);
        const pending = approvals[0]?.session_id;
        const initial = state.sessions.find((item) => item.session_id === pending)
          ?? state.sessions.find((item) => activities.get(item.session_id)?.status === 'running');
        const untouched = !this.prompt.value && !this.selected && !this.loading;
        this.firstLoad = untouched && syncing.size > 0 && !initial;
        if (initial && untouched) return this.choose(initial);
      }
      const session = this.current;
      if (syncing.has(this.selected)) return this.paint();
      if (this.selected && (!session || session.state === 'closed')) return this.choose();
      this.paint();
      if (session && (reload || (!active(session) &&
          (session.state !== old?.state || session.lease_epoch !== old?.lease_epoch || session.native_ref !== old?.native_ref)))) {
        return this.history(session);
      }
    } catch (error) {
      if (request === this.reading) {
        this.phase = 'failed';
        this.paint();
        this.notice(failure(error));
      }
    } finally {
      if (request === this.reading) {
        this.reading = undefined;
        if (request.again) this.scheduleSync();
      }
    }
  }

  private async history(session: Session) {
    if (!session.native_ref) return;
    const selected = this.selection;
    const version = ++this.historyVersion;
    try {
      const data = await this.connection.api('history?' + new URLSearchParams({ session_id: session.session_id }));
      if (this.selection !== selected || this.historyVersion !== version) return;
      const entries = rows<Entry>(data.entries, ['role', 'text']);
      const status = session.activity?.status;
      if (entries.length) this.timeline.replace(entries, active(this.current) || (!!status && status !== 'idle'));
    } catch (error) {
      if (this.selection === selected && this.historyVersion === version) this.notice('无法读取原生历史。' + failure(error));
    }
  }

  private choose(session?: Session, keepInitialSelection = false) {
    if (session && !Array.from(this.workspace.options).some((w) => w.value === session.workspace_id)) {
      this.notice('此会话的工作区已取消授权。');
      return;
    }
    this.firstLoad = keepInitialSelection;
    this.selection++;
    this.drawer.close();
    this.menu(false);
    this.notice('');
    this.selected = session?.session_id ?? '';
    if (this.visible) this.connection.viewSession(this.selected || null);
    if (session) this.workspace.value = session.workspace_id;
    this.prompt.value = '';
    this.options.clear();
    this.timeline.replace([]);
    this.cards.clear();
    this.el('approvals').replaceChildren();
    this.drivers = [];
    this.driver.replaceChildren();
    this.model.hidden = true;
    this.native = [];
    this.skills = [];
    this.paint();
    if (this.workspace.value) void this.loadDrivers(session?.driver_id);
    if (session) void this.history(session);
  }

  private async loadDrivers(preferred?: string) {
    if (!this.workspace.value) return;
    const selected = this.selection;
    try {
      const data = await this.connection.api('drivers?' + new URLSearchParams({ workspace_id: this.workspace.value }));
      if (selected !== this.selection) return;
      const drivers = rows<Driver>(data.drivers, ['driver_id', 'name', 'isolation_level', 'approval_mediation']);
      for (const driver of drivers) {
        const fields = rows<ConfigField>(driver.config_schema, ['key', 'scope']);
        if (fields.some((f) => typeof f.clearable !== 'boolean' || !['NextTurn', 'SessionCreate'].includes(f.scope))) {
          throw new Error('驱动参数格式无效。');
        }
      }
      this.drivers = drivers;
      this.driver.replaceChildren(...this.drivers.map((d) => new Option(d.name, d.driver_id)));
      if (preferred) this.driver.value = preferred;
      if (!this.driver.value) this.notice('没有可用的驱动，请检查节点。');
      this.paint();
      await this.loadCatalog();
    } catch (error) {
      if (selected === this.selection) this.notice('无法读取驱动。' + failure(error));
    }
  }

  private async loadCatalog() {
    const selected = this.selection;
    this.native = [];
    this.skills = [];
    this.model.replaceChildren();
    this.model.hidden = true;
    if (!this.driver.value) return;
    try {
      const data = await this.connection.api('catalog?' + new URLSearchParams({
        workspace_id: this.workspace.value, driver_id: this.driver.value,
      }));
      if (selected !== this.selection) return;
      const slots = this.harness?.slots;
      this.skills = slots?.skills ? strings(data.skills) : [];
      this.native = slots?.native_sessions ? rows<NativeSession>(data.native_sessions, ['native_ref', 'title']) : [];
      const models = slots?.models ? strings(data.models) : [];
      this.model.replaceChildren(new Option('默认模型', ''), ...models.map((m) => new Option(m, m)));
      this.model.hidden = models.length === 0;
      this.paint();
    } catch (error) {
      if (selected === this.selection) this.notice('无法发现模型、Skill 和原生会话。' + failure(error));
    }
  }

  private paint() {
    const current = this.current;
    const { activities, approvals } = present(this.state, this.phase);
    const view = activities.get(this.selected);
    const busy = active(current);
    const available = !!this.workspace.value;
    const driver = this.harness;
    const sessionName = current ? this.name(current) : '新会话';
    this.el('session-title').textContent = sessionName;
    const status = this.el('turn-status');
    status.dataset.state = view?.status ?? '';
    status.replaceChildren();
    if (!view) status.append(element('span', '草稿'));
    if (view?.status) status.append(element('span', statuses[view.status], 'activity'));
    if (view?.note) status.append(element('span', view.note));
    if (view?.result) status.append(element('span', view.result, 'turn-result'));
    status.append(element('span', this.workspace.selectedOptions[0]?.text));
    this.el('intro').hidden = !!current;
    this.el('usage').textContent = current ? '输入 ' + current.input_tokens + ' · 输出 ' + current.output_tokens + ' tokens' : '';
    const canSteer = !busy || driver?.core.steer !== 'Unsupported';
    this.el('stop').hidden = !busy || driver?.core.interrupt === 'Unsupported';
    this.el('close-session').hidden = !current || busy || approvals.some((a) => a.session_id === this.selected);
    this.el('send-caption').textContent = busy ? '纠偏' : '发送';
    this.el<HTMLButtonElement>('send').disabled = this.loading || !available || !driver || !canSteer;
    this.el<HTMLButtonElement>('new-session').disabled = !available;
    this.el<HTMLButtonElement>('settings').disabled = busy || !driver;
    this.el<HTMLButtonElement>('takeover').disabled = this.loading || !driver;
    this.el('takeover').hidden = !!driver && !driver.slots.native_sessions;
    this.el<HTMLButtonElement>('diff').disabled = !available;
    this.prompt.disabled = this.loading || !available || !canSteer;
    this.prompt.placeholder = busy ? '发送纠偏指令，调整当前任务…' : '描述你想完成的任务…';
    this.driver.disabled = !!current || this.loading;
    this.model.disabled = busy || this.loading;
    message(this.el('security'), driver ? security(driver) : '');
    this.driver.title = driver?.notes.join(' ') ?? '';
    const sessions = this.state.sessions.filter((s) => s.workspace_id === this.workspace.value && s.state !== 'closed');
    this.el('sessions').replaceChildren(...sessions.map((session) =>
      this.sessionButton(session, activities.get(session.session_id)!)));
    if (!sessions.length) this.el('sessions').append(element('p', '此工作区还没有会话。'));
    this.approvals(approvals);
  }

  private name(session: Session) {
    const name = this.drivers.find((d) => d.driver_id === session.driver_id)?.name ?? session.driver_id;
    const title = session.driver_id === this.driver.value && session.workspace_id === this.workspace.value
      ? this.native.find((n) => n.native_ref === session.native_ref)?.title : undefined;
    return title || name + ' · ' + session.session_id.slice(-6);
  }

  private sessionButton(session: Session, view: ActivityView) {
    const item = button('', () => this.choose(session), 'session');
    item.setAttribute('aria-current', String(session.session_id === this.selected));
    item.append(element('span', this.name(session)));
    if (view.status) {
      item.append(element('small', statuses[view.status], 'activity'));
      item.dataset.state = view.status;
    }
    if (view.note) item.append(element('small', view.note, 'scope'));
    return item;
  }

  private approvals(approvals: Approval[]) {
    clearTimeout(this.expiry);
    if (approvals.length && this.visible) {
      const next = approvals.reduce((time, a) => Math.min(time, a.expires_at * 1000), Infinity);
      this.expiry = setTimeout(() => this.paint(), Math.min(next - Date.now(), 2_147_483_647));
    }
    message(this.el('pending'), approvals.length ? '待处理 ' + approvals.length : '');
    const body = this.el('drawer-body');
    if (this.drawer.open && body.hasAttribute('data-pending')) this.pendingButtons(body, approvals);
    this.el('approvals').hidden = this.phase !== 'current';
    if (this.phase !== 'current') return;
    const visible = approvals.filter((a) => a.session_id === this.selected);
    for (const [key, form] of this.cards) {
      if (!visible.some((a) => a.approval_id === key)) {
        form.remove();
        this.cards.delete(key);
      }
    }
    for (const item of visible) {
      if (this.cards.has(item.approval_id)) continue;
      const place = [this.scope.endpoint.displayName, this.workspace.selectedOptions[0]?.text].join(' · ');
      const card = approvalCard(item, place, (decision) => this.respond(item, decision));
      this.cards.set(item.approval_id, card);
      this.el('approvals').append(card);
      card.scrollIntoView({ block: 'nearest' });
    }
  }

  private pending() {
    const body = this.open('待处理请求');
    body.setAttribute('data-pending', '');
    this.pendingButtons(body, present(this.state, this.phase).approvals);
  }

  private pendingButtons(body: HTMLElement, approvals: Approval[]) {
    body.replaceChildren();
    if (!approvals.length) body.append(element('p', '暂无待处理请求。'));
    for (const approval of approvals) {
      const session = this.state.sessions.find((s) => s.session_id === approval.session_id);
      if (!session) continue;
      body.append(button(approval.title + ' · ' + this.name(session), () => {
        if (this.selected !== session.session_id) this.choose(session);
        this.drawer.close();
        this.cards.get(approval.approval_id)?.scrollIntoView({ block: 'nearest' });
      }, 'session'));
    }
  }

  private open(title: string) {
    this.menu(false);
    const body = this.el('drawer-body');
    body.removeAttribute('data-pending');
    body.replaceChildren();
    this.el('drawer-title').textContent = title;
    this.drawer.showModal();
    return body;
  }

  private async settings() {
    const driver = this.harness;
    if (!driver) return;
    const body = this.open('Skill、文件与参数');
    const loading = element('p', '正在读取工作区文件…');
    body.append(loading);
    let files: string[] = [];
    let warning = '';
    if (driver.slots.attachments) {
      try {
        const data = await this.connection.api('files?' + new URLSearchParams({ workspace_id: this.workspace.value }));
        files = strings(data.files);
      } catch (error) {
        warning = '无法读取工作区文件。' + failure(error);
      }
    }
    if (!this.drawer.open || !loading.isConnected) return;
    loading.remove();
    if (warning) body.append(element('p', warning));
    this.options.show(body, driver, this.skills, files, this.prompt, !this.current?.native_ref);
    body.append(button('完成', () => this.drawer.close(), 'primary'));
  }

  private async diff() {
    const body = this.open('Git 差异 · ' + this.workspace.selectedOptions[0]?.text);
    const loading = element('p', '正在读取差异…');
    body.append(loading);
    try {
      const data = await this.connection.api('diff?' + new URLSearchParams({ workspace_id: this.workspace.value }));
      if (typeof data.diff !== 'string') throw new Error('差异格式无效。');
      loading.replaceWith(diffView(data.diff));
    } catch (error) {
      loading.textContent = failure(error);
    }
  }

  private takeover() {
    const body = this.open('接管原生会话 · ' + this.harness?.name);
    if (!this.native.length) body.append(element('p', '没有发现此工作区的原生会话。请刷新或切换驱动。'));
    for (const item of this.native) {
      body.append(button(item.title || item.native_ref, () => {
        const existing = this.state.sessions.find((session) => session.workspace_id === this.workspace.value &&
          session.driver_id === this.driver.value && session.native_ref === item.native_ref && session.state !== 'closed');
        this.drawer.close();
        if (existing) this.choose(existing);
        else void this.create(item.native_ref);
      }, 'session'));
    }
  }

  private confirmClose() {
    const body = this.open('关闭当前会话？');
    body.append(element('p', '关闭后会话将从列表移除，原生历史仍然保留。'),
      button('确认关闭', () => {
        this.drawer.close();
        void this.control('close');
      }, 'danger'));
  }

  private async create(nativeRef?: string) {
    this.firstLoad = false;
    const selected = this.selection;
    try {
      const result = await this.commands.send('sessions', {
        workspace_id: this.workspace.value, driver_id: this.driver.value, native_ref: nativeRef,
      });
      if (selected !== this.selection) return;
      if (typeof result.session_id !== 'string') throw new Error('缺少会话标识。');
      this.selected = result.session_id;
      this.historyVersion++;
      if (this.visible) this.connection.viewSession(this.selected);
      this.timeline.replace([]);
      if (nativeRef) {
        this.options.clear();
        this.prompt.value = '';
        await this.sync(true);
      }
      return result.session_id;
    } catch (error) {
      if (selected === this.selection) this.notice(failure(error));
    }
  }

  private async send() {
    const text = this.prompt.value;
    if (this.loading || !this.harness) return;
    if (!text.trim() && (active(this.current) || !this.options.config.has('action'))) {
      this.prompt.focus();
      this.notice('请输入消息。');
      return;
    }
    if (active(this.current)) return this.control('steer', text);
    if (this.cards.size) {
      this.notice('请先处理当前会话的审批或提问，再发送新消息。');
      return;
    }
    this.notice('');
    const selected = this.selection;
    let outgoing: HTMLElement | undefined;
    this.loading = true;
    this.paint();
    const epoch = this.current?.lease_epoch ?? 0;
    const patch = new Map(this.options.config);
    if (this.model.value) patch.set('model', this.model.value);
    const config = turnFields(this.harness.config_schema, patch, !this.current?.native_ref);
    try {
      const id = this.selected || await this.create();
      if (!id || selected !== this.selection) return;
      this.el('intro').hidden = true;
      this.historyVersion++;
      outgoing = this.timeline.outgoing(text || config.action || '');
      await this.commands.send('turns', {
        session_id: id, lease_epoch: epoch, text,
        skills: [...this.options.skills], attachments: [...this.options.files], config,
      });
      if (selected !== this.selection) return;
      this.prompt.value = '';
      this.options.clear();
      await this.sync();
    } catch (error) {
      outgoing?.remove();
      if (selected === this.selection) {
        this.notice(failure(error));
        await this.sync(true);
      }
    } finally {
      this.loading = false;
      this.paint();
    }
  }

  private async control(path: 'steer' | 'interrupt' | 'close', text?: string) {
    const session = this.current;
    if (!session || this.loading) return;
    this.notice('');
    this.loading = true;
    this.paint();
    try {
      await this.commands.send(path, { session_id: session.session_id, lease_epoch: session.lease_epoch, text });
      if (path === 'steer' && this.selected === session.session_id) this.prompt.value = '';
    } catch (error) {
      if (this.selected === session.session_id) this.notice(failure(error));
    } finally {
      this.loading = false;
      await this.sync();
      this.paint();
    }
  }

  private async respond(item: Approval, decision: Decision) {
    if (!present(this.state, this.phase).approvals.some((a) => a.approval_id === item.approval_id)) {
      this.paint();
      return;
    }
    this.notice('');
    try {
      await this.commands.send('approvals', { approval_id: item.approval_id, lease_epoch: item.lease_epoch, ...decision });
    } catch (error) {
      this.notice(failure(error));
    }
    await this.sync();
  }
}
