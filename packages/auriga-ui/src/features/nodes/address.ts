export function nodeAddress(raw: string) {
  let url: URL;
  try {
    url = new URL(raw.trim());
  } catch {
    throw new Error('请输入完整的 HTTP 或 HTTPS 节点地址。');
  }
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password ||
      url.pathname !== '/' || url.search || url.port === '0') {
    throw new Error('请输入节点根地址，不含路径、用户名、密码或查询参数。');
  }
  const code = new URLSearchParams(url.hash.slice(1)).get('pair') ?? '';
  if (url.hash && !/^[a-f\d]{32}$/i.test(code)) throw new Error('配对链接无效。');
  return { origin: url.origin, code };
}

const nodePrefix = 'auriga:endpoint:v1:';

export function rememberNode(storage: Pick<Storage, 'setItem'>, origin: string) {
  storage.setItem(nodePrefix + origin, '1');
}

export function savedNodes(storage: Pick<Storage, 'key' | 'length'>) {
  const origins: string[] = [];
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index);
    if (!key?.startsWith(nodePrefix)) continue;
    const origin = key.slice(nodePrefix.length);
    if (nodeAddress(origin).origin === origin) origins.push(origin);
  }
  return origins;
}

export function pairingCode(raw: string, origin: string) {
  let code = raw.trim();
  if (/^https?:/i.test(code)) {
    const link = nodeAddress(code);
    if (link.origin !== origin) throw new Error('配对地址不一致。请通过右上角的加号添加新节点。');
    code = link.code;
  }
  if (!/^[a-f\d]{32}$/i.test(code)) throw new Error('请粘贴 32 位配对码或此节点的配对链接。');
  return code.toLowerCase();
}
