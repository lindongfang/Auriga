import { element } from '../../shell/dom.js';
import { diffView } from '../workspace/diff.js';

const fileChanges = new Map([['add', '新增'], ['update', '修改'], ['delete', '删除']]);

function object(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' ? value as Record<string, unknown> : {};
}

export function toolDetails(details: Record<string, unknown>) {
  const item = object(details.item);
  const changes = Array.isArray(item.changes) ? item.changes : [];
  const files = changes.map((raw: unknown) => {
    const change = object(raw);
    const kind = object(change.kind);
    const path = typeof change.path === 'string' ? change.path : '未知文件';
    const destination = typeof kind.move_path === 'string' ? kind.move_path : undefined;
    return {
      path,
      destination,
      action: destination ? '移动' : fileChanges.get(String(kind.type)) ?? '变更',
      diff: typeof change.diff === 'string' ? change.diff : '',
    };
  });
  const command = details.command ?? item.command;
  return {
    files,
    command: typeof command === 'string' ? command : '',
    cwd: details.cwd ?? item.cwd,
    permissions: details.permissions ?? details.additionalPermissions,
    grantRoot: details.grantRoot,
    reason: details.reason,
  };
}

export function renderTool(form: HTMLElement, title: string, details: Record<string, unknown>) {
  const { files, command, cwd, permissions, grantRoot, reason } = toolDetails(details);
  form.append(element('h3', command && command === title ? '执行命令' : title));
  if (typeof reason === 'string') form.append(element('p', reason));
  if (typeof cwd === 'string') form.append(element('p', cwd, 'filepath'));
  if (typeof grantRoot === 'string') form.append(element('p', '授权目录 · ' + grantRoot, 'filepath'));
  if (command) form.append(element('pre', command, 'command'));
  if (permissions) {
    form.append(element('b', '请求权限'), element('pre', JSON.stringify(permissions, null, 2)));
  }
  for (const file of files) {
    const label = element('div', undefined, 'file-change');
    label.append(element('b', file.action), element('span', file.path, 'filepath'));
    if (file.destination) label.append(element('span', '移至 ' + file.destination, 'filepath'));
    form.append(label, file.diff ? diffView(file.diff) : element('p', '节点没有提供内容差异。'));
  }
  const raw = element('details');
  raw.open = !files.length && !command && !permissions;
  raw.append(element('summary', '原始审批请求'), element('pre', JSON.stringify(details, null, 2)));
  form.append(raw);
}
