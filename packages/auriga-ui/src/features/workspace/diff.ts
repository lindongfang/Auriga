import { element } from '../../shell/dom.js';

export function diffView(text: string) {
  if (!text.trim()) return element('p', '没有可展示的 Git 差异。');
  const pre = element('pre', undefined, 'patch');
  let inserted = 0;
  let removed = 0;
  for (const line of text.split('\n')) {
    const span = element('span', line + '\n');
    if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff --git')) {
      span.className = 'path';
    } else if (line.startsWith('+')) {
      span.className = 'insert';
      inserted++;
    } else if (line.startsWith('-')) {
      span.className = 'remove';
      removed++;
    }
    pre.append(span);
  }
  const result = element('div');
  result.append(element('p', '新增 ' + inserted + ' 行 · 删除 ' + removed + ' 行'), pre);
  return result;
}
