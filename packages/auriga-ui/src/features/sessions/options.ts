import { type ConfigField, type Driver } from '../../query/direct.js';
import { button, element } from '../../shell/dom.js';

const suggested = new Map([
  ['effort', ['minimal', 'low', 'medium', 'high', 'xhigh']],
  ['thinkingLevel', ['off', 'minimal', 'low', 'medium', 'high', 'xhigh']],
  ['autoCompaction', ['true', 'false']],
  ['steeringMode', ['all', 'one-at-a-time']],
  ['followUpMode', ['all', 'one-at-a-time']],
]);

function picker(parent: HTMLElement, title: string, values: string[], selected: Set<string>, changed: () => void, single = false) {
  if (!values.length) return;
  const search = element('input');
  search.type = 'search';
  search.setAttribute('aria-label', '查找' + title);
  search.placeholder = '查找' + title;
  const list = element('div', undefined, 'picker');
  function filter() {
    const query = search.value.trim().toLowerCase();
    list.replaceChildren();
    for (const value of values.filter((value) => value.toLowerCase().includes(query)).slice(0, 100)) {
      const label = element('label');
      const checkbox = element('input');
      checkbox.type = 'checkbox';
      checkbox.checked = selected.has(value);
      checkbox.onchange = () => {
        if (single) selected.clear();
        if (checkbox.checked) selected.add(value);
        else selected.delete(value);
        if (single) filter();
        changed();
      };
      label.append(checkbox, value);
      list.append(label);
    }
    if (!list.childElementCount) list.append(element('p', '没有匹配的选项。'));
  }
  search.oninput = filter;
  parent.append(element('h3', title), search, list);
  filter();
}

export function turnFields(schema: ConfigField[], config: Map<string, string | null>, creating: boolean) {
  const fields = schema.filter((field) => creating || field.scope === 'NextTurn');
  return Object.fromEntries([...config].filter(([key, value]) =>
    key === 'action' ? !!value : fields.some((field) => field.key === key && (value !== null || field.clearable))));
}

export class Options {
  readonly skills = new Set<string>();
  readonly files = new Set<string>();
  readonly config = new Map<string, string | null>();

  constructor(private readonly chips: HTMLElement) {}

  clear() {
    this.skills.clear();
    this.files.clear();
    this.config.clear();
    this.chips.replaceChildren();
  }

  show(parent: HTMLElement, driver: Driver, skills: string[], files: string[], prompt: HTMLTextAreaElement, creating: boolean) {
    const render = () => {
      this.chips.replaceChildren();
      for (const [source, prefix] of [[this.skills, 'Skill · '], [this.files, '@']] as const) {
        for (const name of source) {
          this.chips.append(button(prefix + name + ' ×', () => {
            source.delete(name);
            render();
          }, 'chip'));
        }
      }
      for (const [key, value] of this.config) {
        this.chips.append(button(key + ' = ' + (value ?? '恢复默认') + ' ×', () => {
          this.config.delete(key);
          render();
        }, 'chip'));
      }
    };
    parent.append(element('p', driver.notes.join(' ')));
    picker(parent, 'Skill', skills, this.skills, render, true);
    picker(parent, '工作区文件', files, this.files, render);
    for (const [index, { key, scope, clearable }] of driver.config_schema.entries()) {
      if (key === 'model' || key === 'action' || scope === 'SessionCreate' && !creating) continue;
      const label = element('label', scope === 'SessionCreate' ? key + ' · 仅新建时' : key);
      const field = element('input');
      field.autocomplete = 'off';
      field.placeholder = this.config.get(key) === null ? '将恢复默认' : '留空不更改';
      field.value = this.config.get(key) ?? '';
      field.maxLength = 256;
      const choices = suggested.get(key);
      if (choices) {
        const suggestions = element('datalist');
        suggestions.id = 'choices-' + index;
        for (const value of choices) suggestions.append(new Option(value, value));
        field.setAttribute('list', suggestions.id);
        label.append(suggestions);
      }
      field.oninput = () => {
        field.placeholder = '留空不更改';
        if (field.value.trim()) this.config.set(key, field.value.trim());
        else this.config.delete(key);
        render();
      };
      label.append(field);
      parent.append(label);
      if (clearable) {
        const reset = button('恢复默认', () => {
          this.config.set(key, null);
          field.value = '';
          field.placeholder = '将恢复默认';
          render();
        }, 'chip');
        reset.setAttribute('aria-label', key + ' 恢复默认');
        parent.append(reset);
      }
    }
    for (const action of driver.actions) {
      parent.append(button(action, () => {
        if (action.startsWith('/')) prompt.value = action + ' ' + prompt.value;
        else {
          this.config.set('action', action);
          render();
        }
        parent.closest('dialog')?.close();
        prompt.focus();
      }, 'chip'));
    }
  }
}
