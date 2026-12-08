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
