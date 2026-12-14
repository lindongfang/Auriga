/**
 * 受控结构化代码变更 Diff 视图（逐行渲染结构化数据节点，零 HTML 字符串拼装）。
 */

import { For } from "solid-js";
import type { StructuredDiffBlock } from "@auriga/contract-client";

export interface DiffViewProps {
  readonly blocks: readonly StructuredDiffBlock[];
}

export function DiffView(props: DiffViewProps) {
  return (
    <div class="tl-diff-list" data-testid="diff-view">
      <For each={props.blocks}>
        {(block) => (
          <div class="tl-diff-block">
            <div class="tl-diff-header">{block.header}</div>
            <div class="tl-diff-lines scroll-region selectable-content">
              <For each={block.lines}>
                {(line) => (
                  <div
                    class={`tl-diff-line tl-diff-${line.type}`}
                    data-diff-type={line.type}
                  >
                    <span class="tl-diff-ln">
                      {line.oldLineNumber !== null ? line.oldLineNumber : ""}
                    </span>
                    <span class="tl-diff-ln">
                      {line.newLineNumber !== null ? line.newLineNumber : ""}
                    </span>
                    <span class="tl-diff-sign">
                      {line.type === "add"
                        ? "+"
                        : line.type === "del"
                          ? "-"
                          : line.type === "hunk"
                            ? "@"
                            : " "}
                    </span>
                    <code class="tl-diff-code">{line.content}</code>
                  </div>
                )}
              </For>
            </div>
          </div>
        )}
      </For>
    </div>
  );
}
