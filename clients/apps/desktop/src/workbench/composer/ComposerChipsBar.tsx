/**
 * 单一事实源 `@` 工作区相对路径引用芯片与待发送临时附件租约芯片栏。
 */

import { For, Show } from "solid-js";
import { Icon } from "../../components/ui/index.js";
import type {
  PendingAttachmentChip,
  WorkspaceMentionChip,
} from "../workbench-store.js";
import { formatByteSize, middleTruncateWorkspacePath } from "./composer-model.js";

export interface ComposerChipsBarProps {
  readonly mentions: readonly WorkspaceMentionChip[];
  readonly attachments: readonly PendingAttachmentChip[];
  readonly archived: boolean;
  readonly locked?: boolean | undefined;
  readonly onOpenFileRef?: ((refPath: string) => void) | undefined;
  readonly onRemoveMention: (path: string) => void;
  readonly onRemoveAttachment: (blobId: string) => void;
}

export function ComposerChipsBar(props: ComposerChipsBarProps) {
  const isLocked = () => Boolean(props.locked || props.archived);

  return (
    <Show when={props.mentions.length > 0 || props.attachments.length > 0}>
      <div class="awc-chips" data-testid="composer-chips-bar">
        <For each={props.mentions}>
          {(chip) => (
            <span
              class="awc-chip awc-chip-ref"
              title={`点击只读检视工作区引用：${chip.path}`}
              data-ref-path={chip.path}
              data-testid={`composer-mention-chip-${chip.path}`}
            >
              <button
                type="button"
                class="awc-chip-open-btn"
                data-testid={`composer-mention-open-${chip.path}`}
                onClick={() => props.onOpenFileRef?.(chip.path)}
              >
                <Icon name="file-code-2" size={12} class="awc-chip-ref-icon" />
                <span class="awc-chip-label">
                  @{middleTruncateWorkspacePath(chip.path, 34)}
                </span>
              </button>
              <Show when={!isLocked()}>
                <button
                  type="button"
                  class="awc-chip-remove"
                  aria-label={`移除引用 ${chip.path}`}
                  title="移除引用"
                  data-testid={`composer-mention-remove-${chip.path}`}
                  onClick={() => props.onRemoveMention(chip.path)}
                >
                  <Icon name="x" size={12} />
                </button>
              </Show>
            </span>
          )}
        </For>

        <For each={props.attachments}>
          {(att) => {
            const isImage = () => att.mediaType.toLowerCase().startsWith("image/");
            return (
              <span
                class="awc-chip awc-chip-att"
                title={`待发送附件（单文件上限 16 MiB）：${att.name}`}
                data-blob-id={att.blobId}
                data-testid={`composer-attachment-chip-${att.blobId}`}
              >
                <Icon
                  name={isImage() ? "image" : "file-text"}
                  size={12}
                  class="awc-chip-att-icon"
                />
                <span class="awc-chip-label">{att.name}</span>
                <span class="awc-chip-size">{formatByteSize(att.byteLen)}</span>
                <Show when={!isLocked()}>
                  <button
                    type="button"
                    class="awc-chip-remove"
                    aria-label={`移除附件 ${att.name}`}
                    title="移除附件并释放暂存空间"
                    data-testid={`composer-attachment-remove-${att.blobId}`}
                    onClick={() => props.onRemoveAttachment(att.blobId)}
                  >
                    <Icon name="x" size={12} />
                  </button>
                </Show>
              </span>
            );
          }}
        </For>
      </div>
    </Show>
  );
}
