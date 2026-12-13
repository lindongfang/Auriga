export function backupPath(path: string) {
  if (!path || path !== path.trim() || /[\p{Cc}\u2028\u2029]/u.test(path)) return false;
  const windows = /^[a-z]:[\\/]/i.test(path);
  if (!windows && !path.startsWith("/")) return false;
  const parts = windows ? path.slice(3).split(/[\\/]/) : path.slice(1).split("/");
  return parts.every(part => part && part !== "." && part !== ".." && !part.startsWith("~") &&
    (!windows || (!/[<>:"|?*‘’“”]|[. ]$/.test(part) && !/^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(part))));
}

export function restoreHint(path: string) {
  if (!backupPath(path)) return "";
  const win = /^[a-z]:/i.test(path);
  const quoted = path.replaceAll("'", win ? "''" : "'\\''");
  return "auri backup restore --input '" + quoted + "'";
}
