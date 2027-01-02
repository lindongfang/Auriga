import { discoverNode, NodeConnection, type NodeConnectionState, type NodeScope } from '@auriga/client';
import { byId, message } from '../../shell/dom.js';
import { Workbench } from '../../shell/workbench.js';
import { nodeAddress, pairingCode, rememberNode, savedNodes } from './address.js';

type StorageAdapter = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
interface ClientHost {
  defaultOrigin: string;
  code: string;
  deviceName: string;
  storage(scope: NodeScope, warn: (text: string) => void): Promise<StorageAdapter>;
}

interface NodeTab {
  origin: string;
  status: NodeConnectionState;
  scope?: NodeScope;
  connection?: NodeConnection;
  view?: Workbench;
  retry?: ReturnType<typeof setTimeout>;
  code: string;
  remembered: boolean;
}

const phases: Record<NodeConnectionState['status'], string> = {
  unpaired: '等待配对', pairing: '配对中', 'pair-failed': '配对失败',
  connecting: '连接中', online: '已连接', revoked: '授权失效', offline: '已断开',
};

const registryKey = 'auriga:endpoints:v1';

export function mountAuriga(host: ClientHost) {
  const tabs = new Map<string, NodeTab>();
  let current: NodeTab | undefined;
  const code = byId<HTMLInputElement>('code');
  const form = byId<HTMLFormElement>('pair');
  const device = byId<HTMLInputElement>('device');
  const submit = byId<HTMLButtonElement>('submit');
  const nodes = byId<HTMLSelectElement>('nodes');
  const add = byId<HTMLDialogElement>('add-node');
  const address = byId<HTMLInputElement>('address');
  const status = byId('status');
  const panel = byId('connected');
  const warn = (text: string) => message(byId('persistence'), text);
  device.value = host.deviceName;

  function refreshTabs() {
    const endpoints = [...tabs.values()];
    nodes.replaceChildren(...endpoints.map((tab) => {
      const host = new URL(tab.origin).host;
      return new Option(tab === current ? host : host + ' · ' + phases[tab.status.status], tab.origin);
    }));
    nodes.hidden = endpoints.length === 0;
    nodes.value = current?.origin ?? '';
    try {
      if (current?.remembered) sessionStorage.setItem(registryKey, current.origin);
    } catch {
      warn('无法保存节点地址。请允许此网站存储数据。');
    }
  }

  function render(tab: NodeTab) {
    refreshTabs();
    if (current !== tab) return;
    const state = tab.status;
    const phase = state.status;
    const online = phase === 'online';
    status.dataset.state = phase;
    status.textContent = phases[phase];
    byId('host').textContent = new URL(tab.origin).host;
    byId('risk').hidden = !tab.origin.startsWith('http:');
    byId('choose').hidden = phase !== 'offline';
    panel.hidden = !online;
    byId('setup').hidden = online;
    document.body.classList.toggle('online', online);
    document.title = online ? 'Auriga · ' + new URL(tab.origin).host : 'Auriga · 节点连接';
    byId('error').textContent = '';
    if (online && tab.scope && tab.connection) {
      tab.code = code.value = '';
      if (!tab.view) tab.view = new Workbench(tab.scope, tab.connection, state);
      panel.replaceChildren(tab.view.root);
      tab.view.activate(state);
      return;
    }
    tab.view?.deactivate();
    panel.replaceChildren();
    form.hidden = phase === 'connecting' || phase === 'offline';
    byId('retry').hidden = phase !== 'offline';
    submit.disabled = phase === 'pairing';
    code.disabled = device.disabled = submit.disabled;
    byId('action').textContent = submit.disabled ? '正在配对…' : '配对并连接';
    byId('heading').textContent = phase === 'revoked' ? '设备授权已失效'
      : phase === 'offline' ? '暂时无法连接此节点'
        : phase === 'connecting' ? '正在连接节点' : '配对此设备';
    byId('description').textContent = phase === 'revoked' ? '请在节点终端输入 pair，获取新的配对码。'
      : phase === 'offline' ? '正在自动重连。请检查节点地址、网络和允许的来源。'
        : phase === 'connecting' ? '正在确认设备授权并获取工作区。'
          : code.value ? '确认节点地址和设备名称后，完成配对。' : '扫描节点终端的二维码，或粘贴一次性配对码。';
    if (phase === 'pair-failed') {
      byId('error').textContent = {
        invalid: '配对码无效或已过期。请在节点终端输入 pair 获取新码。',
        storage: '无法保存凭据。请检查存储权限后重新配对。',
        network: '配对失败。请检查网络后重新获取配对码。',
      }[state.reason];
    }
  }

  function stop(tab: NodeTab) {
    clearTimeout(tab.retry);
    tab.view?.dispose();
    tab.connection?.close();
    if (tabs.get(tab.origin) === tab) tabs.delete(tab.origin);
  }

  function select(tab: NodeTab) {
    if (current !== tab) {
      current?.view?.deactivate();
      if (current && !current.remembered && current.status.status !== 'pairing') stop(current);
      current = tab;
      code.value = tab.code;
    }
    render(tab);
  }

  async function discover(tab: NodeTab) {
    try {
      const scope = await discoverNode(tab.origin);
      const storage = await host.storage(scope, warn);
      if (tabs.get(tab.origin) !== tab) return;
      tab.scope = scope;
      tab.connection = new NodeConnection(scope, storage, (state) => {
        if (tabs.get(tab.origin) !== tab) return;
        tab.status = state;
        if (state.status === 'online' && !tab.remembered) {
          tab.remembered = true;
          try {
            rememberNode(localStorage, tab.origin);
          } catch {
            warn('无法保存节点地址。请允许此网站存储数据。');
          }
        }
        if (state.status === 'revoked') {
          tab.view?.dispose();
          delete tab.view;
        }
        render(tab);
      });
      if (tab.code) {
        tab.status = { status: 'unpaired' };
        render(tab);
      } else {
        await tab.connection.connect();
      }
    } catch (cause) {
      if (tabs.get(tab.origin) !== tab) return;
      if (cause instanceof DOMException && cause.name === 'SecurityError' || typeof cause === 'string') {
        warn('无法打开设备存储。请检查权限后重试。');
      }
      tab.status = { status: 'offline' };
      render(tab);
      tab.retry = setTimeout(() => void discover(tab), 5_000);
    }
  }

  function register(origin: string, value = '', remembered = false) {
    const tab: NodeTab = { origin, code: value, status: { status: 'connecting' }, remembered };
    tabs.set(origin, tab);
    void discover(tab);
    return tab;
  }

  form.onsubmit = (event) => {
    event.preventDefault();
    if (!current?.connection) return;
    const name = device.value.trim();
    if (!name) {
      byId('error').textContent = '请输入设备名称。';
      device.focus();
      return;
    }
    try {
      const value = pairingCode(code.value, current.origin);
      current.code = code.value = '';
      void current.connection.pair(value, name);
    } catch (error) {
      byId('error').textContent = (error as Error).message;
      code.focus();
    }
  };

  nodes.onchange = () => {
    const next = tabs.get(nodes.value);
    if (next) select(next);
  };
  byId('add').onclick = byId('choose').onclick = () => {
    byId('address-error').textContent = '';
    address.value = '';
    add.showModal();
    address.focus();
  };
  byId('cancel-node').onclick = () => add.close();
  byId<HTMLFormElement>('address-form').onsubmit = (event) => {
    event.preventDefault();
    try {
      const link = nodeAddress(address.value);
      if (location.protocol === 'https:' && link.origin.startsWith('http:')) {
        throw new Error('此页面使用 HTTPS。请使用 HTTPS 节点地址，或在桌面端连接明文节点。');
      }
      const existing = tabs.get(link.origin);
      if (existing && link.code && existing.status.status !== 'online') stop(existing);
      const next = tabs.get(link.origin) ?? register(link.origin, link.code, existing?.remembered);
      add.close();
      address.value = '';
      select(next);
    } catch (error) {
      byId('address-error').textContent = (error as Error).message;
    }
  };
  byId('retry').onclick = () => {
    if (!current) return;
    const { origin, remembered, code } = current;
    stop(current);
    select(register(origin, code, remembered));
  };

  let last = '';
  try {
    for (const origin of savedNodes(localStorage)) {
      register(origin, origin === host.defaultOrigin ? host.code : '', true);
    }
    last = sessionStorage.getItem(registryKey) ?? '';
  } catch {
    warn('无法读取节点列表。请检查存储权限。');
  }
  const preferred = host.code ? tabs.get(host.defaultOrigin)
    : tabs.get(last) ?? tabs.get(host.defaultOrigin) ?? tabs.values().next().value;
  if (preferred) select(preferred);
  else if (host.defaultOrigin) select(register(host.defaultOrigin, host.code));
  else {
    byId('heading').textContent = '连接第一台节点';
    byId('description').textContent = '粘贴节点终端显示的配对链接，或输入节点地址后手动填写配对码。';
    status.textContent = '尚未连接';
    byId('host').textContent = 'Windows';
    byId('choose').hidden = false;
  }

  window.addEventListener('pagehide', () => {
    for (const tab of tabs.values()) stop(tab);
  });
  window.addEventListener('pageshow', (event) => {
    if (event.persisted) location.reload();
  });
}
