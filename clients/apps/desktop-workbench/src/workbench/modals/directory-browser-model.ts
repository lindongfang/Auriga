/**
 * 受控宿主机目录浏览弹窗的纯 ES2023 模型与路径面包屑辅助函数（零 DOM 依赖）。
 */

import { ContractCommandError, type HostDirectoryEntryWire } from "@auriga/contract-client";

export interface DirectoryBreadcrumbSegment {
  readonly label: string;
  readonly path: string;
}

/**
 * 将宿主机规范绝对路径拆分为可点击的面包屑导航段（兼容 Windows 盘符、UNC 与 POSIX `/` 路径）。
 */
export function buildDirectoryBreadcrumbs(rawPath: string): readonly DirectoryBreadcrumbSegment[] {
  const trimmed = rawPath.trim();
  if (!trimmed) {
    return [];
  }

  // UNC 路径：`\\server\share\sub`
  if (trimmed.startsWith("\\\\") || trimmed.startsWith("//")) {
    const normalized = trimmed.replace(/\//g, "\\");
    const parts = normalized.replace(/^\\+/, "").split("\\").filter(Boolean);
    if (parts.length < 2) {
      return [{ label: normalized, path: normalized }];
    }
    const shareRoot = `\\\\${parts[0]}\\${parts[1]}`;
    const segments: DirectoryBreadcrumbSegment[] = [{ label: shareRoot, path: shareRoot }];
    let acc = shareRoot;
    for (const part of parts.slice(2)) {
      acc = `${acc}\\${part}`;
      segments.push({ label: part, path: acc });
    }
    return segments;
  }

  // Windows 盘符路径：`C:\Users\jack\Projects` 或 `D:/Workspace`
  if (/^[a-zA-Z]:/.test(trimmed)) {
    const useForwardSlash = trimmed.includes("/") && !trimmed.includes("\\");
    const sep = useForwardSlash ? "/" : "\\";
    const drive = trimmed.slice(0, 2).toUpperCase();
    const rootPath = `${drive}${sep}`;
    const rest = trimmed
      .slice(2)
      .split(/[\\/]/)
      .filter((s) => s.length > 0);
    const segments: DirectoryBreadcrumbSegment[] = [{ label: drive, path: rootPath }];
    let acc = drive;
    for (const part of rest) {
      acc = `${acc}${sep}${part}`;
      segments.push({ label: part, path: acc });
    }
    return segments;
  }

  // POSIX 路径：`/Users/alice/projects`
  const parts = trimmed.split("/").filter((s) => s.length > 0);
  const segments: DirectoryBreadcrumbSegment[] = [{ label: "/", path: "/" }];
  let acc = "";
  for (const part of parts) {
    acc = `${acc}/${part}`;
    segments.push({ label: part, path: acc });
  }
  return segments;
}

/** 按关键词大小写不敏感过滤当前目录下的直接子目录列表。 */
export function filterDirectoryEntries(
  entries: readonly HostDirectoryEntryWire[],
  rawQuery: string,
): readonly HostDirectoryEntryWire[] {
  const query = rawQuery.trim().toLowerCase();
  if (!query) {
    return entries;
  }
  return entries.filter((entry) => entry.name.toLowerCase().includes(query));
}

/** 将目录浏览请求错误映射为脱敏可读的中文提示。 */
export function normalizeDirectoryErrorMessage(err: unknown): string {
  if (err instanceof ContractCommandError) {
    switch (err.category) {
      case "unauthorized":
        return "当前连接无权浏览该节点的宿主机目录";
      case "invalid_request":
        return "目标路径不存在、不是目录或无法读取";
      case "capability_unsupported":
        return "当前宿主节点暂不支持受控目录浏览协议";
      default:
        return err.publicMessage || "浏览宿主机目录失败，请重试";
    }
  }
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  return "浏览宿主机目录失败，请重试";
}

const MAX_NEW_DIRECTORY_NAME_BYTES = 255;
const WINDOWS_RESERVED_DEVICE_NAMES = new Set([
  "CON",
  "PRN",
  "AUX",
  "NUL",
  "COM1",
  "COM2",
  "COM3",
  "COM4",
  "COM5",
  "COM6",
  "COM7",
  "COM8",
  "COM9",
  "LPT1",
  "LPT2",
  "LPT3",
  "LPT4",
  "LPT5",
  "LPT6",
  "LPT7",
  "LPT8",
  "LPT9",
]);

function hasControlCharacter(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code <= 0x1f || (code >= 0x7f && code <= 0x9f)) {
      return true;
    }
  }
  return false;
}

/**
 * 校验单层新文件夹名称（与宿主 `validate_single_directory_name` 保持同一跨平台规则，不做隐式 trim）：
 * 返回 `null` 表示合法，否则返回面向用户的脱敏中文错误提示。
 */
export function validateNewDirectoryName(rawName: string): string | null {
  if (rawName.trim().length === 0) {
    return "请输入新文件夹名称";
  }
  if (rawName === "." || rawName === "..") {
    return "文件夹名称不能为 . 或 ..";
  }
  if (rawName.endsWith(" ") || rawName.endsWith(".")) {
    return "文件夹名称不能以空格或句点结尾";
  }
  if (hasControlCharacter(rawName)) {
    return "文件夹名称不能包含控制字符";
  }
  if (/[\\/<>:"|?*]/.test(rawName)) {
    return "文件夹名称不能包含 / \\ < > : \" | ? * 等非法字符";
  }
  const utf8Bytes = new TextEncoder().encode(rawName).length;
  if (utf8Bytes > MAX_NEW_DIRECTORY_NAME_BYTES) {
    return "文件夹名称过长，请控制在 255 字节以内";
  }
  const stem = (rawName.split(".")[0] ?? rawName).toUpperCase();
  if (WINDOWS_RESERVED_DEVICE_NAMES.has(stem)) {
    return "文件夹名称不能使用系统保留设备名（如 CON、NUL、COM1）";
  }
  return null;
}

/** 将目录创建请求错误映射为脱敏可读的中文提示。 */
export function normalizeCreateDirectoryErrorMessage(err: unknown): string {
  if (err instanceof ContractCommandError) {
    switch (err.category) {
      case "unauthorized":
        return "当前连接无权在该节点创建宿主机目录";
      case "capability_unsupported":
        return "当前宿主节点暂不支持受控创建目录协议";
      default:
        return err.publicMessage.trim() || "创建文件夹失败，请检查名称或目录权限后重试";
    }
  }
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  return "创建文件夹失败，请检查名称或目录权限后重试";
}
