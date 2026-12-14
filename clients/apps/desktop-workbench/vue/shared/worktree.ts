import type { SessionRow } from "./directory";

export interface TreeRequest { useWorktree: true; baseBranch: string | null; newBranch: string }

export function canFork(row: SessionRow | null, archived: boolean) {
  return !archived && !!row?.harnessId && !!row.workspacePath?.trim() && !row.worktreeCleaned;
}

export function nativeFork(row: SessionRow, driver: string) {
  return row.supportsFork === true && row.harnessId === driver;
}

export function managedPath(row: SessionRow) {
  return row.isWorktree && row.worktreeCleaned === false && row.worktreePath?.trim() ? row.worktreePath : null;
}

function directoryKey(path: string) {
  const normalized = path.replaceAll("\\", "/").replace(/\/+$/, "");
  return /^(?:[a-z]:|\/\/)/i.test(normalized) ? normalized.toLowerCase() : normalized;
}

function valid(name: string) {
  return /^[a-z0-9_][a-z0-9_./-]{0,254}$/i.test(name) && !name.includes("..") &&
    name.split("/").every(part => part && !part.startsWith(".") && !part.endsWith(".") && !/\.lock$/i.test(part));
}

export function worktree(path: string, base: string, branch: string, rows: readonly SessionRow[]): TreeRequest | string {
  const name = branch.trim();
  const from = base.trim();
  if (!name) return "请输入新分支名称";
  if (!valid(name) || name === "HEAD" || (from && !valid(from))) return "分支名格式无效，请使用字母、数字、点、斜线、短横线或下划线";
  if (from.toLowerCase() === name.toLowerCase() || rows.some(row =>
    directoryKey(row.workspacePath ?? "") === directoryKey(path.trim()) &&
    row.gitBranch?.toLowerCase() === name.toLowerCase())) return "当前目录已有同名分支，请更换名称";
  return { useWorktree: true, baseBranch: from || null, newBranch: name };
}
