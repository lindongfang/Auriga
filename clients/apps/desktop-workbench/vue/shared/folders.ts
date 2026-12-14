export function folderError(name: string) {
  if (!name.trim()) return "请输入文件夹名称";
  if (/[. ]$/.test(name)) return "名称不能以句点或空格结尾";
  if (/[\\/<>:"|?*\p{Cc}]/u.test(name)) return "名称不能包含路径分隔符、控制字符或特殊符号";
  if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\.|$)/i.test(name)) return "名称不能使用系统保留设备名";
  if (new TextEncoder().encode(name).length > 255) return "名称不能超过 255 字节";
  return "";
}

export function breadcrumbs(path: string) {
  const root = /^(?:[a-z]:[\\/]|(?:\\\\|\/\/)[^\\/]+[\\/][^\\/]+|\/)/i.exec(path)?.[0];
  if (!root) return [];
  const steps = [{ label: root, path: root }];
  const parts = root === "/" ? /[^/]+/g : /[^\\/]+/g;
  parts.lastIndex = root.length;
  for (const match of path.matchAll(parts)) {
    steps.push({ label: match[0], path: path.slice(0, match.index + match[0].length) });
  }
  return steps;
}

export function matchesFolder(name: string, query: string) {
  return name.toLowerCase().includes(query.trim().toLowerCase());
}

export function createdChild(parent: string, name: string, path: string) {
  const separator = parent.startsWith("/") && !parent.startsWith("//") ? "/" : /\\/.test(parent) ? "\\" : "/";
  return path === parent + (parent.endsWith(separator) ? "" : separator) + name;
}
