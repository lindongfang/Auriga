export interface Driver {
  id: string;
  name: string;
  program: string;
  detected: string;
  enabled: boolean;
  custom: boolean;
  removable: boolean;
  args: string[] | undefined;
  permission: string;
  modes: { id: string; label: string; description?: string | null; dangerous: boolean }[];
}

export function draftFor(row?: Driver) {
  return { id: row?.id ?? "", name: row?.name ?? "", program: row?.program ?? "",
    args: JSON.stringify(row?.args ?? []), enabled: row?.enabled ?? true, permission: row?.permission ?? "" };
}

export type DriverDraft = ReturnType<typeof draftFor>;
const control = /[\p{Cc}\u2028\u2029]/u;
const length = (text: string) => new TextEncoder().encode(text).length;

export function driverUpdate(draft: DriverDraft, row?: Driver) {
  const harnessId = draft.id.trim();
  const customProgram = draft.program.trim() || null;
  const displayName = draft.name.trim();
  if (control.test(draft.id) || !/^[a-z0-9][a-z0-9_-]{0,31}$/.test(harnessId) || (row && row.id !== harnessId))
    return "标识需为 1–32 位小写字母、数字、连字符或下划线，以字母或数字开头";
  if ((!row || row.custom) && (length(displayName) > 128 || control.test(draft.name)))
    return "名称不能含控制字符或超过 128 字节";
  if (control.test(draft.program) || /\.(bat|cmd)[\s.'"]*$/i.test(draft.program))
    return "程序路径不能包含控制字符或指向 .cmd、.bat 批处理文件";
  const defaultPermissionMode = draft.permission || null;
  if (defaultPermissionMode && (control.test(defaultPermissionMode) || !row?.modes.some(m => m.id === defaultPermissionMode)))
    return "请选择当前驱动支持的权限模式";
  let customArgs: string[] | undefined;
  if (!row || row.args !== undefined) {
    const message = "请输入 JSON 字符串数组，最多 64 项，每项不超过 1024 字节且不含控制字符";
    try {
      const parsed: unknown = JSON.parse(draft.args);
      if (!Array.isArray(parsed) || parsed.length > 64 ||
          parsed.some(v => typeof v !== "string" || control.test(v) || length(v) > 1024)) return message;
      if (!row || JSON.stringify(parsed) !== JSON.stringify(row.args)) customArgs = parsed;
    } catch { return message; }
  }
  return { harnessId, enabled: draft.enabled, customProgram, defaultPermissionMode,
    ...(!row ? { source: "declarative_acp" as const } : {}),
    ...(!row || (row.custom && displayName !== row.name) ? { displayName } : {}),
    ...(customArgs ? { customArgs } : {}) };
}
