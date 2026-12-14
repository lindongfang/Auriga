/**
 * 受控 5 格增删比例条组件（Rank 2，零 `workbench/*` 导入、零 `innerHTML`）。
 */

import { For, Show, createMemo } from "solid-js";
import { computeDiffStatBlocks } from "./diff-engine.js";

export interface DiffStatMeterProps {
  readonly additions: number;
  readonly deletions: number;
  readonly testId?: string | undefined;
}

/** 渲染 5 格受控增删比例色块条（`additions + deletions === 0` 时不渲染）。 */
export function DiffStatMeter(props: DiffStatMeterProps) {
  const blocks = createMemo(() =>
    computeDiffStatBlocks(props.additions, props.deletions),
  );

  return (
    <Show when={blocks().length > 0}>
      <span
        class="insp-diff-meter"
        data-testid={props.testId ?? "code-modal-diff-stat-meter"}
        aria-label={`新增 ${props.additions} 行，删除 ${props.deletions} 行`}
      >
        <For each={blocks()}>
          {(kind) => (
            <span
              class={`insp-diff-meter-block ${kind === "add" ? "is-add" : "is-del"}`}
              data-block-kind={kind}
            />
          )}
        </For>
      </span>
    </Show>
  );
}
