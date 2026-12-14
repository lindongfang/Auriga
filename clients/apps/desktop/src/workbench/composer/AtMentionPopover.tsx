/**
 * 相对锚定于输入坞上方的 `@` 工作区文件引用浮层。
 *
 * 自动过滤二进制文件与 `deleted` 已删文件，接入全局 LIFO `EscapeStack`（`tier: "floating_menu"`）。
 */

import { For, Show } from "solid-js";
import { Icon } from "../../components/ui/index.js";
import { useEscapeHandler } from "../layout/index.js";
import {
  middleTruncateWorkspacePath,
  type WorkspaceFileCandidate,
} from "./composer-model.js";

export interface AtMentionPopoverProps {
  readonly open: boolean;
  readonly query: string;
  readonly matches: readonly WorkspaceFileCandidate[];
  readonly selectedIndex: number;
  readonly onSelectFile: (file: WorkspaceFileCandidate) => void;
  readonly onClose: () => void;
}

export function AtMentionPopover(props: AtMentionPopoverProps) {
  useEscapeHandler(() =>
    props.open && props.matches.length > 0
      ? {
          id: "composer-at-mention-popover",
          tier: "floating_menu",
          onEscape: () => {
            props.onClose();
          },
        }
      : null,
  );

  return (
    <Show when={props.open && props.matches.length > 0}>
      <div
        class="awc-at-popover"
        role="listbox"
        aria-label="工作区文件引用候选项"
        data-testid="composer-at-popover"
      >
        <div class="awc-at-header">
          <span>引用工作区文件 · ↑↓ 选择 · Enter 插入</span>
          <span class="awc-at-query" data-testid="composer-at-query">
            @{props.query}
          </span>
        </div>
        <div class="awc-at-list" data-testid="composer-at-list">
          <For each={props.matches}>
            {(file, idx) => {
              const fileName = () => file.path.replace(/\\/g, "/").split("/").pop() ?? file.path;
              const additions = () => file.additions ?? 0;
              const deletions = () => file.deletions ?? 0;
              return (
                <button
                  type="button"
                  role="option"
                  aria-selected={idx() === props.selectedIndex}
                  class="awc-at-item"
                  data-active={idx() === props.selectedIndex ? "true" : "false"}
                  data-file-path={file.path}
                  data-testid={`composer-at-item-${file.path}`}
                  onMouseDown={(e) => {
                    // 阻止点击候选项导致输入框提前失焦触发外部点击收起
                    e.preventDefault();
                  }}
                  onClick={() => {
                    props.onSelectFile(file);
                  }}
                >
                  <span class="awc-at-item-main">
                    <Icon name="file-code-2" size={14} class="awc-chip-ref-icon" />
                    <span class="awc-at-item-name">{fileName()}</span>
                    <span class="awc-at-item-path">
                      {middleTruncateWorkspacePath(file.path, 32)}
                    </span>
                  </span>
                  <Show when={additions() > 0 || deletions() > 0}>
                    <span class="awc-at-item-stats">
                      <Show when={additions() > 0}>
                        <span class="awc-stat-add">+{additions()}</span>
                      </Show>
                      <Show when={deletions() > 0}>
                        <span class="awc-stat-del">-{deletions()}</span>
                      </Show>
                    </span>
                  </Show>
                </button>
              );
            }}
          </For>
        </div>
      </div>
    </Show>
  );
}
