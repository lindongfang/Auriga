export function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string) {
  const el = document.createElement(tag);
  if (text !== undefined) el.textContent = text;
  if (className) el.className = className;
  return el;
}

export function button(text: string, action: () => void, className = 'outline') {
  const control = element('button', text, className);
  control.type = 'button';
  control.addEventListener('click', action);
  return control;
}

export function byId<T extends HTMLElement = HTMLElement>(id: string, root: ParentNode = document): T {
  const el = root.querySelector<T>('#' + id);
  if (!el) throw new Error('缺少界面元素 ' + id);
  return el;
}

export function message(el: HTMLElement, text: string) {
  el.textContent = text;
  el.hidden = !text;
}
