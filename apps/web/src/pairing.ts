import { NodeConnection, discoverNode, type NodeConnectionState } from '@auriga/client';

const element = (id: string) => document.getElementById(id)!;
const form = element('pair') as HTMLFormElement;
const code = element('code') as HTMLInputElement;
const device = element('device') as HTMLInputElement;
const submit = element('submit') as HTMLButtonElement;
const error = element('error');
const status = element('status');
const retry = element('retry');
const title = element('heading');
const description = element('description');
const list = element('workspaces');
element('host').textContent = location.host;
element('risk').hidden = location.protocol === 'https:';
code.value = new URLSearchParams(location.hash.slice(1)).get('pair') ?? '';
if (location.hash) history.replaceState(null, '', location.pathname + location.search);
device.value = matchMedia('(pointer: coarse)').matches ? '我的移动设备' : '我的浏览器';

if (isSecureContext && 'serviceWorker' in navigator) {
  const link = document.createElement('link');
  link.rel = 'manifest';
  link.href = '/manifest.webmanifest';
  document.head.append(link);
  void navigator.serviceWorker.register('/sw.js').catch(() => {
    link.remove();
  });
}

function show(state: NodeConnectionState) {
  const { status: phase } = state;
  status.dataset.state = phase;
  list.replaceChildren();
  element('device-id').textContent = '';
  element('connected').hidden = phase !== 'online';
  form.hidden = phase === 'connecting' || phase === 'online' || phase === 'offline';
  retry.hidden = phase !== 'offline';
  error.textContent = '';
  if (phase === 'online') {
    const { deviceId, workspaces } = state;
    code.value = '';
    status.textContent = '已连接';
    title.textContent = '已授权工作区';
    description.textContent = workspaces.length
      ? `此设备可访问以下 ${workspaces.length} 个工作区。`
      : '节点尚未授权工作区。请在启动节点时指定 --workspace。';
    element('device-id').textContent = deviceId;
    for (const workspace of workspaces) {
      const item = document.createElement('li');
      item.textContent = workspace.name;
      item.title = workspace.workspaceId;
      list.append(item);
    }
  } else if (phase === 'offline') {
    status.textContent = '已断开';
    title.textContent = '节点暂时离线';
    description.textContent = '正在自动重连。请检查网络和节点进程。';
  } else if (phase === 'connecting') {
    code.value = '';
    status.textContent = '连接中';
    title.textContent = '正在连接节点';
    description.textContent = '正在确认设备授权并获取工作区。';
  } else {
    submit.disabled = phase === 'pairing';
    code.disabled = device.disabled = submit.disabled;
    status.textContent = phase === 'revoked' ? '授权失效' : submit.disabled ? '配对中' : '等待配对';
    title.textContent = phase === 'revoked' ? '设备授权已失效' : '配对此设备';
    element('action').textContent = submit.disabled ? '正在配对…' : '配对并连接';
    description.textContent = phase === 'revoked'
      ? '授权已过期或被吊销。请在节点终端输入 pair，获取新的配对码。'
      : code.value ? '确认节点地址和设备名称后，完成配对。'
        : '扫描节点终端的二维码，或粘贴一次性配对码。';
    if (phase === 'pair-failed') {
      error.textContent = {
        invalid: '配对码无效或已过期。请在节点终端输入 pair 获取新码。',
        storage: '浏览器无法保存凭证。请允许此网站存储数据后重新配对。',
        network: '配对失败。请检查节点连接后重试。',
      }[state.reason];
    }
  }
}

let connection: NodeConnection | undefined;
let pendingRetry: ReturnType<typeof setTimeout>;
async function start() {
  try {
    const scope = await discoverNode(location.origin);
    element('node-id').textContent = scope.endpoint.nodeId;
    connection = new NodeConnection(scope, localStorage, show);
    if (code.value) show({ status: 'unpaired' });
    else await connection.connect();
  } catch (cause) {
    if (cause instanceof DOMException && cause.name === 'SecurityError') {
      status.textContent = '存储受限';
      title.textContent = '浏览器已禁止存储';
      description.textContent = '请允许此网站保存设备信息，然后重新打开配对链接。';
      return;
    }
    show({ status: 'offline' });
    pendingRetry = setTimeout(start, 5_000);
  }
}

form.addEventListener('submit', (event) => {
  event.preventDefault();
  let value = code.value.trim();
  if (/^https?:/i.test(value)) {
    try {
      const url = new URL(value);
      value = url.origin === location.origin ? new URLSearchParams(url.hash.slice(1)).get('pair') ?? '' : '';
    } catch {
      value = '';
    }
  }
  if (!/^[a-f\d]{32}$/i.test(value)) {
    error.textContent = '请粘贴 32 位配对码或此节点的配对链接。';
    code.focus();
    return;
  }
  if (!device.value.trim()) {
    error.textContent = '请输入设备名称。';
    device.focus();
    return;
  }
  void connection?.pair(value.toLowerCase(), device.value.trim());
});

retry.addEventListener('click', () => location.reload());
window.addEventListener('pagehide', () => {
  clearTimeout(pendingRetry);
  connection?.close();
});
window.addEventListener('pageshow', (event) => {
  if (event.persisted) location.reload();
});
void start();
