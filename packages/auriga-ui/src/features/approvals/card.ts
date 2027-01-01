import { element, button } from '../../shell/dom.js';
import { type Approval } from '../../query/direct.js';
import { renderTool } from './tool.js';

export type Decision = { decision: 'approve' | 'deny' } | { decision: 'input'; value: string };

const captions = {
  tool_call: '工具审批', confirm: '确认操作', input: '回答问题', editor: '编辑文本', select: '选择一项',
};

type Question = {
  id: string;
  header?: string;
  question: string;
  isSecret?: boolean;
  isOther?: boolean;
  options?: Array<{ label: string; description?: string }>;
};

function inputFor(form: HTMLElement, question: Question) {
  const label = element('label', [question.header, question.question].filter(Boolean).join(' · '));
  const text = element('input');
  text.type = question.isSecret ? 'password' : 'text';
  text.autocomplete = 'off';
  text.required = true;
  const choices = question.options ?? [];
  const select = element('select');
  if (choices.length) {
    select.add(new Option('请选择', ''));
    for (const item of choices) {
      select.add(new Option([item.label, item.description].filter(Boolean).join(' · '), item.label));
    }
    if (question.isOther) select.add(new Option('其他回答', ''));
    text.hidden = text.disabled = true;
    select.onchange = () => {
      text.hidden = text.disabled = select.selectedIndex <= choices.length;
      select.required = text.hidden;
    };
    select.required = true;
    label.append(select);
  }
  label.append(text);
  form.append(label);
  return () => text.disabled ? select.value : text.value;
}

function answer(form: HTMLElement, item: Approval, details: Record<string, unknown>) {
  if (Array.isArray(details.questions) && details.questions.length) {
    const fields = (details.questions as Question[]).map((q) => ({ id: q.id, read: inputFor(form, q) }));
    return () => fields.length === 1 ? fields[0]!.read()
      : JSON.stringify(Object.fromEntries(fields.map((f) => [f.id, f.read()])));
  }
  if (item.kind === 'select') {
    const select = element('select');
    select.setAttribute('aria-label', '可选回复');
    select.required = true;
    select.add(new Option('请选择', ''));
    for (const choice of item.options) select.add(new Option(choice, choice));
    form.append(select);
    return () => select.value;
  }
  const input = element('textarea');
  input.setAttribute('aria-label', '回复内容');
  input.required = true;
  input.rows = item.kind === 'editor' ? 6 : 2;
  input.value = typeof details.prefill === 'string' ? details.prefill : '';
  input.placeholder = typeof details.placeholder === 'string' ? details.placeholder : '输入回复';
  form.append(input);
  return () => input.value;
}

export function approvalCard(item: Approval, location: string, submit: (decision: Decision) => Promise<void>) {
  const form = element('form', undefined, 'approval');
  form.autocomplete = 'off';
  const expires = new Date(item.expires_at * 1000).toLocaleTimeString('zh-CN');
  form.append(element('div', captions[item.kind] + ' · ' + location, 'eyebrow'));
  let details: Record<string, unknown> = {};
  try {
    details = JSON.parse(item.detail_json) ?? {};
  } catch {
    details = { message: item.detail_json };
  }
  if (item.kind === 'tool_call') renderTool(form, item.title, details);
  else {
    form.append(element('h3', item.title));
    if (typeof details.message === 'string') form.append(element('p', details.message));
  }
  const asks = item.kind !== 'confirm' && item.kind !== 'tool_call';
  const read = asks ? answer(form, item, details) : undefined;
  const actions = element('div', undefined, 'actions');
  const allow = element('button', asks ? '提交回复' : item.kind === 'confirm' ? '确认' : '批准', 'primary');
  allow.hidden = item.kind === 'tool_call' && !!item.options.length && !item.options.includes('approve');
  const deny = button(asks ? '取消' : '拒绝', () => void respond({ decision: 'deny' }), 'danger');
  async function respond(decision: Decision) {
    allow.disabled = deny.disabled = true;
    try {
      await submit(decision);
    } finally {
      allow.disabled = deny.disabled = false;
    }
  }
  actions.append(element('small', expires + ' 到期'), deny, allow);
  form.append(actions);
  form.onsubmit = (event) => {
    event.preventDefault();
    if (allow.hidden || allow.disabled) return;
    const value = read?.();
    if (value !== undefined && !value.trim()) return;
    void respond(value !== undefined ? { decision: 'input', value } : { decision: 'approve' });
  };
  return form;
}
