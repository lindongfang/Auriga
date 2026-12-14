/**
 * 设置 → 会话与权限标签页（跨驱动通用会话策略）。
 * 默认权限模式已下沉至「Harness」标签页按驱动真实能力独立配置。
 */

export interface PolicyTabProps {
  readonly defaultWorktree: boolean;
  readonly onToggleDefaultWorktree: (next: boolean) => void;
}

export function PolicyTab(props: PolicyTabProps) {
  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-policy">
      <div>
        <h3 class="aw-settings-h3">会话策略</h3>
        <p class="aw-settings-desc">
          控制新建会话的跨驱动通用策略，不影响已有存量会话；各驱动默认权限模式请在「Harness」标签页按驱动独立配置。
        </p>
      </div>

      <div class="aw-settings-card">
        <div class="aw-settings-row">
          <div>
            <strong class="aw-settings-card-title">新建会话默认启用 Git Worktree 隔离</strong>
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
