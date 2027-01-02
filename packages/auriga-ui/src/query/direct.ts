export const statuses = {
  idle: '空闲', running: '运行中', waiting_approval: '待审批', waiting_input: '待回复',
};

const results = {
  completed: '主回合已完成', failed: '主回合失败', cancelled: '主回合已取消', interrupted: '主回合意外中断',
};

type Activity = {
  status: keyof typeof statuses | null;
  scope: 'main' | 'tasks';
  sync: 'current' | 'unknown';
};

export type Session = {
  session_id: string;
  driver_id: string;
  workspace_id: string;
  native_ref?: string | null;
  state: keyof typeof statuses | keyof typeof results | 'closed';
  activity?: Activity;
  lease_epoch: number;
  input_tokens: number;
  output_tokens: number;
};

export type Approval = {
  approval_id: string;
  session_id: string;
  lease_epoch: number;
  kind: 'tool_call' | 'input' | 'editor' | 'select' | 'confirm';
  title: string;
  detail_json: string;
  options: string[];
  expires_at: number;
};

export type ConfigField = { key: string; clearable: boolean; scope: 'NextTurn' | 'SessionCreate' };

export type Driver = {
  driver_id: string;
  name: string;
  isolation_level: string;
  approval_mediation: string;
  notes: string[];
  config_schema: ConfigField[];
  actions: string[];
  slots: { skills: boolean; attachments: boolean; models: boolean; native_sessions: boolean };
  core: { steer: string; interrupt: string };
};

export type NativeSession = { native_ref: string; title: string };
export type Entry = { role: string; text: string };
export type Snapshot = { sessions: Session[]; approvals: Approval[]; syncing?: ReadonlySet<string> };

export function active(session: Session | undefined): boolean {
  return !!session && ['running', 'waiting_approval', 'waiting_input'].includes(session.state);
}

export type SyncPhase = 'current' | 'syncing' | 'failed';
export type ActivityView = { status: Activity['status']; note: string; result: string };

export function present(state: Snapshot, phase: SyncPhase, now = Date.now()) {
  const { syncing } = state;
  const leases = new Map(state.sessions.filter((s) => s.state !== 'closed').map((s) => [s.session_id, s.lease_epoch]));
  const approvals = phase !== 'current' ? [] : state.approvals.filter((a) =>
    !syncing?.has(a.session_id) && leases.get(a.session_id) === a.lease_epoch && now < a.expires_at * 1000);
  const pending = new Map<string, 'waiting_approval' | 'waiting_input'>();
  for (const a of approvals) {
    if (a.kind === 'tool_call') pending.set(a.session_id, 'waiting_approval');
    else if (!pending.has(a.session_id)) pending.set(a.session_id, 'waiting_input');
  }
  const activities = new Map<string, ActivityView>();
  for (const session of state.sessions) {
    const { state, session_id, activity } = session;
    const result = Object.hasOwn(results, state) ? results[state as keyof typeof results] : '';
    if (phase !== 'current' || syncing?.has(session_id)) {
      activities.set(session_id, { status: null, note: phase === 'failed' ? '同步失败' : '同步中', result: '' });
      continue;
    }
    const unknown = activity?.sync === 'unknown' || state === 'interrupted';
    const idle = !unknown && (!activity || activity.status === 'idle');
    const status = pending.get(session_id) ?? (active(session) || activity?.status === 'running' ? 'running'
      : idle ? 'idle' : null);
    const note = [activity?.scope !== 'tasks' && '仅主回合', (unknown || !status) && '状态未同步']
      .filter(Boolean).join(' · ');
    activities.set(session_id, { status, note, result });
  }
  return { activities, approvals };
}

export function rows<T>(value: unknown, fields: Array<keyof T>): T[] {
  if (!Array.isArray(value) || value.some((row) => !row || typeof row !== 'object' ||
      fields.some((field) => typeof row[field] !== 'string'))) {
    throw new Error('节点返回的列表格式无效。');
  }
  return value;
}

export function strings(value: unknown): string[] {
  if (!Array.isArray(value) || value.some((item) => typeof item !== 'string')) {
    throw new Error('节点返回的选项格式无效。');
  }
  return value;
}

export function snapshot(data: Record<string, unknown>): Snapshot {
  const sessions = rows<Session>(data.sessions, ['session_id', 'workspace_id', 'driver_id', 'state']);
  const approvals = rows<Approval>(data.approvals, ['approval_id', 'session_id', 'title', 'kind', 'detail_json']);
  for (const item of sessions) {
    if ((!Object.hasOwn(statuses, item.state) && !Object.hasOwn(results, item.state) && item.state !== 'closed')
        || !Number.isSafeInteger(item.lease_epoch)) {
      throw new Error('会话状态无效，请刷新。');
    }
    const activity = item.activity;
    if (activity !== undefined && (!activity || !['main', 'tasks'].includes(activity.scope)
        || !['current', 'unknown'].includes(activity.sync)
        || (activity.status !== null && (typeof activity.status !== 'string' || !Object.hasOwn(statuses, activity.status))))) {
      throw new Error('会话活动无效，请刷新。');
    }
  }
  for (const item of approvals) {
    strings(item.options);
    if (!Number.isSafeInteger(item.expires_at) || !Number.isSafeInteger(item.lease_epoch) ||
        !['tool_call', 'input', 'editor', 'select', 'confirm'].includes(item.kind)) {
      throw new Error('审批请求无效，请刷新。');
    }
  }
  return { sessions, approvals };
}

export function commandKey() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (n) => n.toString(16).padStart(2, '0')).join('');
}

export function security(driver: Pick<Driver, 'name' | 'isolation_level' | 'approval_mediation'>) {
  const warnings = [];
  if (driver.isolation_level.toLowerCase() === 'unisolated') warnings.push('没有沙箱，工具以节点账户权限直接执行。');
  if (driver.approval_mediation.toLowerCase() === 'unsupported') warnings.push('不支持原生工具审批。');
  return warnings.length ? driver.name + ' ' + warnings.join('') +
    ' [' + driver.isolation_level + ' / ' + driver.approval_mediation + ']' : '';
}
