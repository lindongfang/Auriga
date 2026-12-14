/**
 * 纯受控只读源码视图组件（Rank 2，零 `innerHTML`、零 `workbench/*` 导入）。
 *
 * 支持：
 * - 安全拦截卡（`isBinary` 二进制拦截、`exceedsSizeLimit` > 512 KiB 超限拦截）；
 * - 已删文件引导卡片（提供一键切换至 `Split` 查看旧版基线）；
 * - 加载中与加载失败重试态；
 * - 新版行号单击与 `Shift + 单击` 闭区间选择、变更行左侧色条及页内搜索高亮定位。
 */

import { For, Show, createEffect, createMemo } from "solid-js";
import { WORKSPACE_READ_FILE_MAX_BYTES } from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import { CodeLineText } from "./CodeLineText.js";
import type { NormalizedChangeKind, SourceCodeLine } from "./diff-engine.js";
import {
  buildRenderedCodeSegments,
  type RenderedCodeSegment,
} from "./highlight-segments.js";

/** 选中的新版行号闭区间。 */
export interface CodeLineSelectionRange {
  readonly start: number | null;
  readonly end: number | null;
}

export interface SourceCodeViewProps {
  readonly filePath: string;
  readonly lines: readonly SourceCodeLine[];
  readonly changeKind: NormalizedChangeKind;
  readonly addedLineNumbers?: ReadonlySet<number> | undefined;
  readonly isBinary?: boolean | undefined;
  readonly exceedsSizeLimit?: boolean | undefined;
  readonly byteLen?: number | undefined;
  readonly loading?: boolean | undefined;
  readonly errorMessage?: string | null | undefined;
  readonly wrapLines?: boolean | undefined;
  readonly selection?: CodeLineSelectionRange | undefined;
  readonly searchQuery?: string | undefined;
  readonly activeSearchHitIndex?: number | undefined;
  readonly onSelectLine: (lineNumber: number, shiftKey: boolean) => void;
  readonly onSwitchToSplit?: (() => void) | undefined;
  readonly onRetryLoad?: (() => void) | undefined;
  readonly onSearchStatsChange?:
    | ((stats: { readonly hitCount: number; readonly changeBlockCount: number }) => void)
    | undefined;
}

interface PreparedSourceRow {
  readonly lineNumber: number;
  readonly isAdded: boolean;
  readonly changeBlockIdx: number | null;
  readonly segments: readonly RenderedCodeSegment[];
}

export function SourceCodeView(props: SourceCodeViewProps) {
  const prepared = createMemo(() => {
    const addedSet = props.addedLineNumbers ?? new Set<number>();
    const query = props.searchQuery ?? "";
    const rows: PreparedSourceRow[] = [];
    let searchCursor = 0;
    let changeBlockCounter = 0;
    let prevLineAdded = false;
    let prevLineNumber = -1;

    for (const line of props.lines) {
      const isAdded = addedSet.has(line.lineNumber);
      const isContiguous = prevLineAdded && line.lineNumber === prevLineNumber + 1;
      const changeBlockIdx =
        isAdded && !isContiguous ? changeBlockCounter++ : null;
      prevLineAdded = isAdded;
      prevLineNumber = line.lineNumber;

      const rendered = buildRenderedCodeSegments({
        line: line.text,
        filePath: props.filePath,
        searchQuery: query,
        startSearchHitIndex: searchCursor,
      });
      searchCursor = rendered.nextSearchHitIndex;

      rows.push({
        lineNumber: line.lineNumber,
        isAdded,
        changeBlockIdx,
        segments: rendered.segments,
      });
    }

    return {
      rows,
      hitCount: searchCursor,
      changeBlockCount: changeBlockCounter,
    };
  });

  createEffect(() => {
    const p = prepared();
    if (props.onSearchStatsChange) {
      props.onSearchStatsChange({
        hitCount: p.hitCount,
        changeBlockCount: p.changeBlockCount,
      });
    }
  });

  const isLineSelected = (ln: number): boolean => {
    const sel = props.selection;
    if (!sel || sel.start === null || sel.end === null) return false;
    return ln >= sel.start && ln <= sel.end;
  };

  const maxLimitKib = Math.round(WORKSPACE_READ_FILE_MAX_BYTES / 1024);

  return (
    <Show
      when={!props.loading}
      fallback={
        <div class="insp-guard-card" data-testid="code-view-loading">
          <div class="insp-guard-icon">
            <Icon name="loader-2" size={20} />
          </div>
          <div style={{ "font-weight": "600", "font-size": "14px" }}>
            正在加载只读源码…
          </div>
          <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
            正在解析文件内容（大文件将通过受鉴权 Blob 通道流式拉取）
          </div>
        </div>
      }
    >
      <Show
        when={!props.errorMessage}
        fallback={
          <div class="insp-guard-card" data-testid="code-view-error">
            <div class="insp-guard-icon is-danger">
              <Icon name="alert-triangle" size={20} />
            </div>
            <div style={{ "font-weight": "600", "font-size": "14px" }}>
              文件内容加载失败
            </div>
            <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
              {props.errorMessage}
            </div>
            <Show when={props.onRetryLoad}>
              <button
                type="button"
                class="insp-capsule-btn is-primary"
                data-testid="code-view-retry-btn"
                onClick={() => props.onRetryLoad?.()}
              >
                重新加载
              </button>
            </Show>
          </div>
        }
      >
        <Show
          when={!props.isBinary && !props.exceedsSizeLimit}
          fallback={
            <div class="insp-guard-card" data-testid="code-view-security-guard">
              <div class="insp-guard-icon">
                <Icon name="file-warning" size={20} />
              </div>
              <div style={{ "font-weight": "600", "font-size": "14px" }}>
                只读安全保护已拦截预览
              </div>
              <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
                {props.isBinary
                  ? "检测到二进制文件字节流，为保护渲染性能与编码安全已阻止文本解码。"
                  : `文件体积 ${Math.max(1, Math.round((props.byteLen ?? 0) / 1024))} KiB 超出单文件只读传输上限（${maxLimitKib} KiB）。`}
              </div>
            </div>
          }
        >
          <Show
            when={props.changeKind !== "deleted"}
            fallback={
              <div class="insp-guard-card" data-testid="code-view-deleted-guide">
                <div class="insp-guard-icon is-danger">
                  <Icon name="file-minus-2" size={20} />
                </div>
                <div style={{ "font-weight": "600", "font-size": "14px" }}>
                  该文件已在本轮删除
                </div>
                <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
                  当前工作区已移除此文件。请切换至顶栏「Split」对比视图查看旧版基线源码（旧版行号仅作只读对照）。
                </div>
                <Show when={props.onSwitchToSplit}>
                  <button
                    type="button"
                    class="insp-capsule-btn is-primary"
                    data-testid="code-view-switch-split-btn"
                    onClick={() => props.onSwitchToSplit?.()}
                  >
                    切换至 Split 查看被删代码
                  </button>
                </Show>
              </div>
            }
          >
            <Show
              when={prepared().rows.length > 0}
              fallback={
                <div class="insp-empty-state" data-testid="code-view-empty">
                  <span>当前文件为空（0 行）</span>
                </div>
              }
            >
              <div class="insp-source-table" data-testid="source-code-table">
                <For each={prepared().rows}>
                  {(row) => {
                    const selected = () => isLineSelected(row.lineNumber);
                    const rowClass = () => {
                      const cls = ["insp-code-row"];
                      if (selected()) cls.push("is-selected");
                      else if (row.isAdded) cls.push("is-added");
                      return cls.join(" ");
                    };
                    return (
                      <div
                        class={rowClass()}
                        data-line-number={row.lineNumber}
                        data-diff-change-block={
                          row.changeBlockIdx !== null
                            ? row.changeBlockIdx
                            : undefined
                        }
                      >
                        <button
                          type="button"
                          class="insp-gutter-btn"
                          data-testid={`source-line-btn-${row.lineNumber}`}
                          data-select-line={`new:${row.lineNumber}`}
                          title={`点击选中第 ${row.lineNumber} 行 · Shift+点击区间连选`}
                          onClick={(e) =>
                            props.onSelectLine(row.lineNumber, e.shiftKey)
                          }
                        >
                          <span>{row.lineNumber}</span>
                        </button>
                        <div
                          class={`insp-code-cell ${
                            props.wrapLines ? "insp-code-wrap" : "insp-code-nowrap"
                          }`}
                        >
                          <CodeLineText
                            segments={row.segments}
                            activeSearchHitIndex={props.activeSearchHitIndex ?? 0}
                          />
                        </div>
                      </div>
                    );
                  }}
                </For>
              </div>
            </Show>
          </Show>
        </Show>
      </Show>
    </Show>
  );
}
