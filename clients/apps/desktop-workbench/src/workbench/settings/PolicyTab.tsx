/**
 * 设置 → 会话与权限标签页。
 */

import { For } from "solid-js";
import {
  DEFAULT_PERMISSION_PRESETS,
  type DefaultPermissionPreset,
} from "./settings-helpers.js";

export interface PolicyTabProps {
  readonly defaultPermission: DefaultPermissionPreset;
  readonly defaultWorktree: boolean;
  readonly onChangeDefaultPermission: (preset: DefaultPermissionPreset) => void;
  readonly onToggleDefaultWorktree: (next: boolean) => void;
}

export function PolicyTab(props: PolicyTabProps) {
  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-policy">
      <div>
        <h3 class="aw-settings-h3">会话与默认权限模式</h3>
        <p class="aw-settings-desc">控制新建会话的初始权限模式与 Git Worktree 隔离策略，不影响已有存量会话。</p>
      </div>

      <div class="aw-settings-card">
        <strong>新建会话默认权限模式</strong>
        <div class="aw-settings-grid-2">
          <For each={DEFAULT_PERMISSION_PRESETS}>
            {(preset) => (
              <button
                type="button"
                class="aw-settings-choice-card"
                data-active={props.defaultPermission === preset.id ? "true" : "false"}
                data-testid={`policy-preset-${preset.id}`}
                onClick={() => props.onChangeDefaultPermission(preset.id)}
              >
                <div class="aw-settings-row" style={{ width: "100%" }}>
                  <strong>{preset.label}</strong>
                  <span class="aw-mono-code aw-settings-desc">{preset.subtitle}</span>
                </div>
                <span class="aw-settings-desc">{preset.description}</span>
              </button>
            )}
          </For>
        </div>
      </div>

      <div class="aw-settings-card">
        <div class="aw-settings-row">
          <div>
            <strong>新建会话默认启用 Git Worktree 隔离</strong>
            <div class="aw-settings-desc">为并发工作会话分配独立分支目录，避免工作区互相污染</div>
          </div>
          <button
            type="button"
            class="aw-settings-btn"
            data-active={props.defaultWorktree ? "true" : "false"}
            data-testid="policy-default-worktree-toggle"
            onClick={() => props.onToggleDefaultWorktree(!props.defaultWorktree)}
          >
            {props.defaultWorktree ? "已开启" : "已关闭"}
          </button>
        </div>
      </div>
    </div>
  );
}
