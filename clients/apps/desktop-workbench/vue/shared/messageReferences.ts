import { relativeFile } from "./review";

function canonical(token: string, explicit: boolean) {
  if (!token.startsWith("@") || /[\s,[\]\p{Cc}\p{Cf}]/u.test(token)) return;
  const match = /^([^:]+)(?::L?(\d+)(?:-L?(\d+))?)?$/.exec(token.slice(1));
  if (!match || /^@[a-z]:/i.test(token)) return;
  const path = match[1]!.replaceAll("\\", "/").replace(/^\.\//, "");
  if (!relativeFile(path) || path.startsWith("~") || /[?#]/.test(path) ||
      (path.includes("@") && !/^@[^@/]+\//.test(path))) return;
  if (!match[2]) return explicit || path.includes("/") || /\.[a-z0-9]{1,12}$/i.test(path) ? path : undefined;
  // 文件页将 old: 保留给旧版坐标，不生成无法定位的按钮。
  if (/^old$/i.test(path)) return;
  const a = Number(match[2]);
  const b = Number(match[3] ?? a);
  if (!Number.isSafeInteger(a) || !Number.isSafeInteger(b) || a < 1 || b < 1) return;
  return path + ":L" + Math.min(a, b) + (a === b ? "" : "-L" + Math.max(a, b));
}

export function messageReferences(text: string) {
  const refs = new Set<string>();
  // 只解析有界前缀，拒绝在截断处推断文件名。
  const head = text.slice(0, 4097);
  const block = /^\[引用工作区文件: *([^\]\r\n]+)\](?:\r?\n|$)/.exec(head);
  if (block) {
    if (block[0].length > 4096) return [];
    for (const part of block[1]!.split(/, */)) {
      const ref = canonical(part, true);
      if (!ref || refs.size >= 32) return [];
      refs.add(ref);
    }
  } else {
    const next = /(@[^ \t\r\n]+)(?:[ \t]+|\r?\n|$)/y;
    while (next.lastIndex < head.length) {
      const token = next.exec(head);
      if (!token) break;
      if (next.lastIndex > 4096 || refs.size >= 32) return [];
      const ref = canonical(token[1]!, false);
      if (!ref) break;
      refs.add(ref);
      if (token[0].endsWith("\n")) break;
    }
  }
  return [...refs];
}
