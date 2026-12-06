/**
 * 纯受控只读双栏 `Split Diff` 视图组件（Rank 2，零 `innerHTML`、零 `workbench/*` 导入）。
 *
 * 严格约束：
 * - 左栏（变更前 Base / Old）行号始终渲染为不可交互的只读 `<span>`，禁止选中或生成当前文件坐标；
 * - 右栏（变更后 Working Tree / New）行号为可点击 `<button>`，支持单击及 `Shift + 单击` 区间连选；
 * - 支持行内词级差异高亮、连续 >5 行未修改上下文折叠/展开、自动换行、页内搜索高亮与空变更引导。
 */

import { For, Show, createEffect, createMemo } from "solid-js";
import { WORKSPACE_READ_FILE_MAX_BYTES } from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import { CodeLineText } from "./CodeLineText.js";
import type { CodeLineSelectionRange } from "./SourceCodeView.js";
import {
  foldSplitContext,
  type NormalizedChangeKind,
  type SplitDiffPair,
  type SplitViewSegment,
} from "./diff-engine.js";
import {
  buildRenderedCodeSegments,
  type RenderedCodeSegment,
} from "./highlight-segments.js";

export interface SplitDiffViewProps {
  readonly filePath: string;
  readonly fileKey: string;
  readonly pairs: readonly SplitDiffPair[];
  readonly changeKind: NormalizedChangeKind;
  readonly additions: number;
  readonly deletions: number;
  readonly isBinary?: boolean | undefined;
  readonly exceedsSizeLimit?: boolean | undefined;
  readonly byteLen?: number | undefined;
  readonly loading?: boolean | undefined;
  readonly errorMessage?: string | null | undefined;
  readonly leftHeaderLabel?: string | undefined;
  readonly rightHeaderLabel?: string | undefined;
  readonly wrapLines?: boolean | undefined;
  readonly expandAllContext?: boolean | undefined;
  readonly expandedHunkKeys: Readonly<Record<string, boolean>>;
  readonly selection?: CodeLineSelectionRange | undefined;
  readonly searchQuery?: string | undefined;
  readonly activeSearchHitIndex?: number | undefined;
  readonly onSelectNewLine: (lineNumber: number, shiftKey: boolean) => void;
  readonly onToggleHunk: (hunkKey: string) => void;
  readonly onSwitchToSource?: (() => void) | undefined;
  readonly onRetryLoad?: (() => void) | undefined;
  readonly onSearchStatsChange?:
    | ((stats: { readonly hitCount: number; readonly changeBlockCount: number }) => void)
    | undefined;
}

type PreparedSplitItem =
  | {
      readonly kind: "hunk_fold";
      readonly key: string;
      readonly expanded: boolean;
      readonly hiddenCount: number;
      readonly scopeSignature: string;
    }
  | {
      readonly kind: "pair";
      readonly pair: SplitDiffPair;
      readonly leftSegments: readonly RenderedCodeSegment[];
      readonly rightSegments: readonly RenderedCodeSegment[];
    };

export function SplitDiffView(props: SplitDiffViewProps) {
  const prepared = createMemo(() => {
    const query = props.searchQuery ?? "";
    const searchActive = query.trim().length > 0;
    const rawSegments: readonly SplitViewSegment[] = foldSplitContext(
      props.pairs,
      {
        fileKey: props.fileKey,
        expandAll: props.expandAllContext ?? false,
        searchActive,
        expandedHunkKeys: props.expandedHunkKeys,
      },
    );

    const items: PreparedSplitItem[] = [];
    let searchCursor = 0;
    let changeBlockCount = 0;

    for (const seg of rawSegments) {
      if (seg.kind === "hunk_fold") {
        items.push(seg);
        continue;
      }
      const pair = seg.pair;
      if (pair.changeBlockIdx !== null) {
        changeBlockCount += 1;
      }

      let leftSegments: readonly RenderedCodeSegment[] = [];
      let rightSegments: readonly RenderedCodeSegment[] = [];

      if (pair.left) {
        const resL = buildRenderedCodeSegments({
          line: pair.left.text,
          filePath: props.filePath,
          wordSegments: pair.leftWordSegments,
          searchQuery: query,
          startSearchHitIndex: searchCursor,
        });
        leftSegments = resL.segments;
        searchCursor = resL.nextSearchHitIndex;
      }
      if (pair.right) {
        const resR = buildRenderedCodeSegments({
          line: pair.right.text,
          filePath: props.filePath,
          wordSegments: pair.rightWordSegments,
          searchQuery: query,
          startSearchHitIndex: searchCursor,
        });
        rightSegments = resR.segments;
        searchCursor = resR.nextSearchHitIndex;
      }

      items.push({
        kind: "pair",
        pair,
        leftSegments,
        rightSegments,
      });
    }

    return {
      items,
      hitCount: searchCursor,
      changeBlockCount,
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

  const isNewLineSelected = (ln: number | null): boolean => {
    if (ln === null) return false;
    const sel = props.selection;
    if (!sel || sel.start === null || sel.end === null) return false;
    return ln >= sel.start && ln <= sel.end;
  };

  const maxLimitKib = Math.round(WORKSPACE_READ_FILE_MAX_BYTES / 1024);

  return (
    <Show
      when={!props.loading}
      fallback={
        <div class="insp-guard-card" data-testid="split-view-loading">
          <div class="insp-guard-icon">
            <Icon name="loader-2" size={20} />
          </div>
          <div style={{ "font-weight": "600", "font-size": "14px" }}>
            正在加载 Split Diff 对比…
          </div>
        </div>
      }
    >
      <Show
        when={!props.errorMessage}
        fallback={
          <div class="insp-guard-card" data-testid="split-view-error">
            <div class="insp-guard-icon is-danger">
              <Icon name="alert-triangle" size={20} />
            </div>
            <div style={{ "font-weight": "600", "font-size": "14px" }}>
              对比内容加载失败
            </div>
            <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
              {props.errorMessage}
            </div>
            <Show when={props.onRetryLoad}>
              <button
                type="button"
                class="insp-capsule-btn is-primary"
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
            <div class="insp-guard-card" data-testid="split-view-security-guard">
              <div class="insp-guard-icon">
                <Icon name="file-warning" size={20} />
              </div>
              <div style={{ "font-weight": "600", "font-size": "14px" }}>
                只读安全保护已拦截预览
              </div>
              <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
                {props.isBinary
                  ? "检测到二进制文件字节流，为保护渲染性能与编码安全已阻止文本解码。"
                  : `文件体积超出单文件只读传输上限（${maxLimitKib} KiB）。`}
              </div>
            </div>
          }
        >
          <Show
            when={props.changeKind !== null && props.pairs.length > 0}
            fallback={
              <div class="insp-guard-card" data-testid="split-view-no-changes">
                <div class="insp-guard-icon">
                  <Icon name="check-circle-2" size={20} />
                </div>
                <div style={{ "font-weight": "600", "font-size": "14px" }}>
                  工作区内容与基线分支一致
                </div>
                <div style={{ color: "var(--text-secondary)", "font-size": "12px" }}>
                  当前文件无增删行变更，可在「源码」视图阅读完整代码。
                </div>
                <Show when={props.onSwitchToSource}>
                  <button
                    type="button"
                    class="insp-capsule-btn"
                    data-testid="split-view-back-source-btn"
                    onClick={() => props.onSwitchToSource?.()}
                  >
                    返回源码视图
                  </button>
                </Show>
              </div>
            }
          >
            <div class="insp-split-root" data-testid="split-diff-table">
              <div class="insp-split-head">
                <div class="insp-split-head-pane is-left">
                  <span style={{ display: "inline-flex", "align-items": "center", gap: "6px" }}>
                    <span class="insp-dot insp-dot-del" />
                    <span>{props.leftHeaderLabel ?? "变更前 (Base / Old)"}</span>
                  </span>
                  <span class="insp-stat-del" style={{ "font-family": "var(--font-mono)" }}>
                    -{props.deletions}
                  </span>
                </div>
                <div class="insp-split-head-pane">
                  <span style={{ display: "inline-flex", "align-items": "center", gap: "6px" }}>
                    <span class="insp-dot insp-dot-add" />
                    <span>{props.rightHeaderLabel ?? "变更后 (Working Tree / New)"}</span>
                  </span>
                  <span class="insp-stat-add" style={{ "font-family": "var(--font-mono)" }}>
                    +{props.additions}
                  </span>
                </div>
              </div>

              <For each={prepared().items}>
                {(item) => (
                  <Show
                    when={item.kind === "pair"}
                    fallback={(() => {
                      const fold = item as Extract<
                        PreparedSplitItem,
                        { readonly kind: "hunk_fold" }
                      >;
                      return (
                        <button
                          type="button"
                          class="insp-hunk-bar"
                          data-testid={`split-hunk-fold-${fold.key}`}
                          data-hunk-expanded={fold.expanded ? "true" : "false"}
                          onClick={() => props.onToggleHunk(fold.key)}
                        >
                          <span style={{ display: "inline-flex", "align-items": "center", gap: "6px" }}>
                            <Icon
                              name={
                                fold.expanded
                                  ? "chevrons-down-up"
                                  : "chevrons-up-down"
                              }
                              size={13}
                            />
                            <span>
                              {fold.expanded
                                ? `收起 ${fold.hiddenCount} 行已展开上下文`
                                : `展开 ${fold.hiddenCount} 行未修改上下文代码`}
                            </span>
                          </span>
                          <Show when={fold.scopeSignature}>
                            <span style={{ color: "var(--text-muted)" }}>
                              {fold.scopeSignature}
                            </span>
                          </Show>
                        </button>
                      );
                    })()}
                  >
                    {(() => {
                      const rowItem = item as Extract<
                        PreparedSplitItem,
                        { readonly kind: "pair" }
                      >;
                      const left = rowItem.pair.left;
                      const right = rowItem.pair.right;
                      const wrapCls = () =>
                        props.wrapLines ? "insp-code-wrap" : "insp-code-nowrap";
                      const leftClass = () => {
                        if (!left) return "insp-split-pane is-left is-empty";
                        return left.type === "del"
                          ? "insp-split-pane is-left is-del"
                          : "insp-split-pane is-left";
                      };
                      const rightClass = () => {
                        if (!right) return "insp-split-pane is-empty";
                        if (isNewLineSelected(right.newLineNumber)) {
                          return "insp-split-pane is-selected";
                        }
                        return right.type === "add"
                          ? "insp-split-pane is-add"
                          : "insp-split-pane";
                      };

                      return (
                        <div
                          class="insp-split-pair"
                          data-diff-change-block={
                            rowItem.pair.changeBlockIdx !== null
                              ? rowItem.pair.changeBlockIdx
                              : undefined
                          }
                        >
                          {/* 左栏：旧版/删除行号严格保持只读不可点击 */}
                          <div class={leftClass()}>
                            <Show
                              when={left}
                              fallback={
                                <>
                                  <span class="insp-gutter-readonly" aria-hidden="true" />
                                  <div class="insp-code-cell" />
                                </>
                              }
                            >
                              {(l) => (
                                <>
                                  <span
                                    class="insp-gutter-readonly"
                                    data-testid={`split-old-line-${l().oldLineNumber ?? 0}`}
                                    aria-disabled="true"
                                    title="已删除或旧版行号不可作为当前文件引用坐标"
                                  >
                                    {l().oldLineNumber ?? ""}
                                  </span>
                                  <span
                                    class={`insp-diff-sign ${
                                      l().type === "del" ? "is-del" : ""
                                    }`}
                                  >
                                    {l().type === "del" ? "-" : " "}
                                  </span>
                                  <div class={`insp-code-cell ${wrapCls()}`}>
                                    <CodeLineText
                                      segments={rowItem.leftSegments}
                                      activeSearchHitIndex={
                                        props.activeSearchHitIndex ?? 0
                                      }
                                    />
                                  </div>
                                </>
                              )}
                            </Show>
                          </div>

                          {/* 右栏：新版工作树行号支持点击及 Shift+点击区间连选 */}
                          <div class={rightClass()}>
                            <Show
                              when={right && right.newLineNumber !== null}
                              fallback={
                                <>
                                  <span class="insp-gutter-readonly" aria-hidden="true" />
                                  <div class="insp-code-cell" />
                                </>
                              }
                            >
                              {(() => {
                                const r = right!;
                                const newLn = r.newLineNumber!;
                                return (
                                  <>
                                    <button
                                      type="button"
                                      class="insp-gutter-btn"
                                      data-testid={`split-new-line-btn-${newLn}`}
                                      data-select-line={`new:${newLn}`}
                                      title={`选中新版本第 ${newLn} 行 · Shift+点击区间连选`}
                                      onClick={(e) =>
                                        props.onSelectNewLine(newLn, e.shiftKey)
                                      }
                                    >
                                      {newLn}
                                    </button>
                                    <span
                                      class={`insp-diff-sign ${
                                        r.type === "add" ? "is-add" : ""
                                      }`}
                                    >
                                      {r.type === "add" ? "+" : " "}
                                    </span>
                                    <div class={`insp-code-cell ${wrapCls()}`}>
                                      <CodeLineText
                                        segments={rowItem.rightSegments}
                                        activeSearchHitIndex={
                                          props.activeSearchHitIndex ?? 0
                                        }
                                      />
                                    </div>
                                  </>
                                );
                              })()}
                            </Show>
                          </div>
                        </div>
                      );
                    })()}
                  </Show>
                )}
              </For>
            </div>
          </Show>
        </Show>
      </Show>
    </Show>
  );
}
