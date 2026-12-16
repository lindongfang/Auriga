export function windowsPath(path: string) {
  return /^[a-z]:[\\/]/i.test(path) || path.startsWith("\\\\");
}

export function backupPath(path: string) {
  if (!path || path !== path.trim() || /[\p{Cc}\u2028\u2029]/u.test(path)) return false;
  if (path.endsWith("\\")) return false;
  const windows = windowsPath(path);
  const unc = path.startsWith("\\\\");
  if (!windows && !path.startsWith("/")) return false;
  const parts = windows ? path.slice(unc ? 2 : 3).split(/[\\/]/) : path.slice(1).split("/");
  if (unc && parts.length < 3) return false;
  return parts.every(part => part && part !== "." && part !== ".." &&
    (!windows || (!/[<>:"|?*‘’‚‛“”„‟]|[. ]$/.test(part) && !/^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(part))));
}

export function restoreHint(path: string) {
  if (!backupPath(path)) return "";
  const win = windowsPath(path);
  const quoted = path.replaceAll("'", win ? "''" : "'\\''");
  return "auri backup restore --input '" + quoted + "'";
}
