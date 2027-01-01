import { type Entry } from '../../query/direct.js';
import { element } from '../../shell/dom.js';

const roleLabels = new Map([
  ['assistant', '助手'], ['tool', '工具输出'], ['reasoning', '推理摘要'],
  ['user', '你'], ['error', '错误'], ['extension', '扩展事件'], ['diverged', '历史发生分叉'],
]);

function overlap(prior: string, incoming: string) {
  const size = Math.min(prior.length, incoming.length);
  const prefix = new Uint32Array(size);
  function advance(matched: number, char: string) {
    while (matched && char !== incoming[matched]) matched = prefix[matched - 1] ?? 0;
    return char === incoming[matched] ? matched + 1 : matched;
  }
  for (let i = 1; i < size; i++) prefix[i] = advance(prefix[i - 1] ?? 0, incoming.charAt(i));
  let shared = 0;
  for (let i = prior.length - size; i < prior.length; i++) shared = advance(shared, prior.charAt(i));
  return shared;
}

export function mergeHistory(history: Entry[], live: Entry[]) {
  const result = history.slice();
  let cursor = history.length;
  while (cursor > 0 && history[cursor - 1]?.role !== 'user') cursor--;
  for (const entry of live) {
    let matched = false;
    for (let index = cursor; index < history.length; index++) {
      const prior = history[index];
      if (!prior || prior.role !== entry.role) continue;
      if (!prior.text.includes(entry.text)) {
        if (index !== history.length - 1) continue;
        const shared = overlap(prior.text, entry.text);
        if (!shared) continue;
        result[index] = { role: entry.role, text: prior.text + entry.text.slice(shared) };
      }
      cursor = index + 1;
      matched = true;
      break;
    }
    if (!matched) result.push(entry);
  }
  return result;
}

export class Timeline {
  private last?: { role: string; text: Text };
  private readonly live: Entry[] = [];

  constructor(private readonly log: HTMLElement, private readonly scroll: HTMLElement) {}

  replace(entries: Entry[], running = false) {
    if (!running) this.live.length = 0;
    this.log.replaceChildren();
    delete this.last;
    for (const entry of mergeHistory(entries, this.live)) this.append(entry);
    if (!running) delete this.last;
    this.scroll.scrollTop = this.scroll.scrollHeight;
  }

  stream(entry: Entry) {
    const stick = this.scroll.scrollHeight - this.scroll.scrollTop - this.scroll.clientHeight < 90;
    const previous = this.live.at(-1);
    const continuous = !['extension', 'error', 'diverged'].includes(entry.role);
    if (continuous && previous?.role === entry.role) previous.text += entry.text;
    else this.live.push(entry);
    if (continuous && this.last?.role === entry.role) {
      this.last.text.appendData(entry.text);
    } else {
      this.append(entry);
    }
    if (stick) this.scroll.scrollTop = this.scroll.scrollHeight;
  }

  outgoing(text: string) {
    this.live.length = 0;
    const item = this.append({ role: 'user', text });
    delete this.last;
    this.scroll.scrollTop = this.scroll.scrollHeight;
    return item;
  }

  private append({ role, text }: Entry) {
    const article = element('article');
    article.dataset.role = role;
    const caption = roleLabels.get(role) ?? role;
    const node = document.createTextNode(text);
    this.last = { role, text: node };
    if (['tool', 'reasoning', 'extension'].includes(role)) {
      const details = element('details');
      const pre = element('pre');
      pre.append(node);
      details.append(element('summary', caption), pre);
      article.append(details);
    } else {
      const body = element('div', undefined, 'content');
      body.append(node);
      article.append(element('b', caption), body);
    }
    this.log.append(article);
    return article;
  }
}
