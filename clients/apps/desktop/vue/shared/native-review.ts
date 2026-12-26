export const targets = [
  ["uncommittedChanges", "未提交变更"], ["baseBranch", "对比基准分支"],
  ["commit", "指定提交"], ["custom", "自定义指令"],
] as const;

export interface ReviewForm {
  kind: typeof targets[number][0];
  branch: string;
  sha: string;
  title: string;
  instructions: string;
}

export function reviewTarget({ kind, branch, sha, title, instructions }: ReviewForm) {
  switch (kind) {
    case "uncommittedChanges": return { type: kind };
    case "baseBranch": return branch.trim() ? { type: kind, branch: branch.trim() } : "请输入基准分支";
    case "commit": return sha.trim()
      ? { type: kind, sha: sha.trim(), ...(title.trim() ? { title: title.trim() } : {}) }
      : "请输入提交哈希";
    case "custom": return instructions.trim() ? { type: kind, instructions } : "请输入审查指令";
  }
}
