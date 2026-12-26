export const marker = '<!-- html-canvas:standalone -->';
export function isPortable(html) {
  return html.slice(0, 100).includes(marker);
}

function decode(text) {
  const entities = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' };
  return text.replace(/&(amp|lt|gt|quot|apos|nbsp|#(?:x[\da-f]+|\d+));/gi, (match, name) => {
    if (name[0] !== '#') return entities[name.toLowerCase()];
    const hex = name[1].toLowerCase() === 'x';
    const n = Number.parseInt(name.slice(hex ? 2 : 1), hex ? 16 : 10);
    return n > 0 && n <= 0x10ffff ? String.fromCodePoint(n) : match;
  }).trim();
}

export function parseFrame(id, html) {
  // Limit the metadata pass even when a prototype contains large inline assets.
  const head = html.slice(0, 65536)
    .replace(/<!--[\s\S]*?-->|<(script|style)\b[^>]*>[\s\S]*?<\/\1\s*>/gi, '')
    .split(/<\/head\s*>|<body\b/i, 1)[0];
  const meta = new Map();
  for (const [tag] of head.matchAll(/<meta\b(?:[^'"<>]|"[^"]*"|'[^']*')*>/gi)) {
    const data = new Map();
    for (const [, key, dbl, single, bare] of tag.matchAll(/\s([^\s"'=<>]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g)) {
      data.set(key.toLowerCase(), decode(dbl ?? single ?? bare));
    }
    const name = data.get('name')?.toLowerCase();
    if (name?.startsWith('canvas-')) meta.set(name.slice(7), data.get('content') || '');
  }
  const size = (key, fallback) => {
    const n = Number(meta.get(key));
    return Number.isInteger(n) && n >= 100 && n <= 4096 ? n : fallback;
  };
  const title = decode(head.match(/<title\b[^>]*>([\s\S]*?)<\/title\s*>/i)?.[1] || '');
  const slash = id.lastIndexOf('/');
  const basename = id.slice(slash + 1).replace(/\.html?$/i, '');
  const rawParent = meta.get('parent') || '';
  const parents = [...new Set(rawParent.split(/[,，]/).map(s => s.trim()).filter(Boolean))];
  return {
    id, title: title || basename, group: slash < 0 ? '' : id.slice(0, slash), html,
    width: size('width', 1280), height: size('height', 800),
    parent: parents[0] ?? null, parents, description: meta.get('description') || '',
    status: 'keep', x: null, y: null, notes: [],
  };
}
