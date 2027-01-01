export const states = {
  idle: '等待发送', running: '执行中', waiting_approval: '等待审批', waiting_input: '等待回复',
  completed: '已完成', failed: '运行失败', cancelled: '已中断', interrupted: '意外中断', closed: '已关闭',
};

export type Session = {
  session_id: string;
  driver_id: string;
  workspace_id: string;
  native_ref?: string | null;
  state: keyof typeof states;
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
export type Snapshot = { sessions: Session[]; approvals: Approval[] };

export function active(session: Session | undefined): boolean {
  return !!session && ['running', 'waiting_approval', 'waiting_input'].includes(session.state);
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
    if (!Object.hasOwn(states, item.state) || !Number.isSafeInteger(item.lease_epoch)) {
      throw new Error('会话状态无效，请刷新。');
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
