/**
 * 本轮结构化文件变更摘要卡（`FileDiffPayload`）：
 * - 展示变更文件列表、变更类型徽标与基于 Diff 预览统计的增删行数；
 * - 点击文件条目触发 `onOpenFileDiff` 回调由外层打开代码审阅视图。
 */

import { For, Show, createMemo } from "solid-js";
import type {
  FileDiffChangeKind,
  FileDiffEntry,
  FileDiffPayload,
} from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";

export interface FileDiffLineStats {
  readonly additions: number;
  readonly deletions: number;
}

/** 统计单文件 Diff 预览中的新增与删除行数（排除 `+++`/`---` 头行）。 */
export function countDiffPreviewLines(preview: string): FileDiffLineStats {
  let additions = 0;
  let deletions = 0;
  const lines = preview.replace(/\r\n?/g, "\n").split("\n");
  for (const line of lines) {
    if (line.startsWith("+++") || line.startsWith("---")) {
      continue;
    }
    if (line.startsWith("+")) {
      additions += 1;
    } else if (line.startsWith("-")) {
      deletions += 1;
    }
  }
  return { additions, deletions };
}

/** 汇总整张 `FileDiffPayload` 卡片的总增删行数。 */
export function summarizeFileDiffTotals(payload: FileDiffPayload): FileDiffLineStats {
  let additions = 0;
  let deletions = 0;
  for (const entry of payload.files) {
    const stats = countDiffPreviewLines(entry.preview);
    additions += stats.additions;
    deletions += stats.deletions;
  }
  return { additions, deletions };
}

function changeKindBadge(kind: FileDiffChangeKind): string {
  switch (kind) {
    case "add":
      return "新增";
    case "delete":
      return "删除";
    case "update":
      return "修改";
    case "unknown":
    default:
      return "变更";
  }
}

export interface TurnFileChangesCardProps {
  readonly itemKey: string;
  readonly fileDiff: FileDiffPayload;
  readonly showIcons?: boolean | undefined;
  readonly onOpenFileDiff?:
    | ((entry: FileDiffEntry, payload: FileDiffPayload) => void)
    | undefined;
}

export function TurnFileChangesCard(props: TurnFileChangesCardProps) {
  const totals = createMemo(() => summarizeFileDiffTotals(props.fileDiff));

  return (
    <section
      class="tl-card tl-card-file-changes"
      data-testid={`file-changes-card-${props.itemKey}`}
    >
      <header class="tl-card-header tl-file-changes-header">
        <div class="tl-file-changes-title-group">
          <Show when={props.showIcons}>
            <span class="tl-file-changes-icon" aria-hidden="true">
              <Icon name="file-diff" size={14} />
            </span>
          </Show>
          <strong class="tl-file-changes-title">本轮文件变更</strong>
          <span class="tl-meta-muted tl-tabular">
            {props.fileDiff.files.length} 个文件
          </span>
        </div>
        <div class="tl-file-changes-totals tl-tabular">
          <span class="tl-stat-add">+{totals().additions}</span>
          <span class="tl-stat-del">-{totals().deletions}</span>
        </div>
      </header>

      <div class="tl-file-changes-list">
        <For each={props.fileDiff.files}>
          {(entry) => {
            const stats = countDiffPreviewLines(entry.preview);
            const displayPath = entry.movePath
              ? `${entry.path} → ${entry.movePath}`
              : entry.path || "(工作区补丁)";
            return (
              <button
                type="button"
                class="tl-file-change-row"
                data-testid={`file-change-row-${props.itemKey}-${entry.path}`}
                onClick={() => props.onOpenFileDiff?.(entry, props.fileDiff)}
              >
                <span class="tl-file-change-main">
                  <span
                    class={`tl-file-kind-badge tl-file-kind-${entry.kind}`}
                  >
                    {changeKindBadge(entry.kind)}
                  </span>
                  <span class="tl-file-change-path selectable-content">
                    {displayPath}
                  </span>
                  <Show when={entry.truncated}>
                    <span class="tl-meta-muted">已截断</span>
                  </Show>
                </span>
                <span class="tl-file-change-stats tl-tabular">
                  <span class="tl-stat-add">+{stats.additions}</span>
                  <span class="tl-stat-del">-{stats.deletions}</span>
                  <Show when={props.showIcons} fallback={<span>›</span>}>
                    <Icon name="chevron-right" size={13} />
                  </Show>
                </span>
              </button>
            );
          }}
        </For>
      </div>
    </section>
  );
}
