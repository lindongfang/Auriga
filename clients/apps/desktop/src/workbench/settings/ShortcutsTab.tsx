/**
 * 设置 → 快捷键标签页（按桌面运行平台自适应修饰符）。
 */

import { For, createMemo } from "solid-js";
import {
  formatShortcutHint,
  getPlatformShortcutModifier,
  type DesktopPlatformTag,
} from "../../styles/theme.js";

export interface ShortcutsTabProps {
  readonly platform: DesktopPlatformTag;
}

export function ShortcutsTab(props: ShortcutsTabProps) {
  const mod = createMemo(() => getPlatformShortcutModifier(props.platform));
  const items = createMemo(() => [
    { desc: "打开 / 关闭全局命令与搜索中心（↑ / ↓ 导航，Enter 执行）", key: formatShortcutHint(props.platform, "K") },
    { desc: "折叠 / 展开左侧会话树", key: formatShortcutHint(props.platform, "B") },
    { desc: "折叠 / 展开右侧代码与子 Agent 面板", key: formatShortcutHint(props.platform, "J") },
    { desc: "打开 / 关闭设置中心", key: formatShortcutHint(props.platform, ",") },
    { desc: "输入框内唤起工作区文件引用浮层", key: "@" },
    { desc: "运行时打断当前输出并立即转向新指令", key: `${mod()}Enter` },
    { desc: "LIFO 焦点栈按层级关闭浮层、子确认或当前弹窗（绝不误杀活跃回合）", key: "Esc" },
  ]);

  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-shortcuts">
      <div>
        <h3 class="aw-settings-h3">快捷键一览</h3>
        <p class="aw-settings-desc">根据当前宿主平台（{props.platform}）自动映射修饰键。</p>
      </div>

      <div class="aw-settings-card">
        <For each={items()}>
          {(row) => (
            <div class="aw-settings-row">
              <span class="aw-settings-shortcut-desc">{row.desc}</span>
              <kbd class="aw-kbd">{row.key}</kbd>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
