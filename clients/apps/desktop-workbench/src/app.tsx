/**
 * SolidJS + Vite 桌面壳浏览器运行时挂载入口（输出至 `dist/web/`，与 `tsc` `dist/main.js` 物理隔离）。
 *
 * 约定：
 * - `?sidebar-preview=1` 挂载 F-03 左侧导航树与四类会话生命周期弹窗独立验证视图 `SidebarPreviewApp`；
 * - `?conversation-preview=1` 挂载 F-04 对话时间线与卡片套件独立验证视图 `ConversationPreview`；
 * - `?composer-preview=1` 挂载 F-05 弹性输入坞、@文件引用浮层与排队/转向控制独立验证视图 `ComposerPreview`；
 * - `?inspector-preview=1` 挂载 F-06 右侧检视面板与双栏审阅/子 Agent 协同工作台独立验证视图 `InspectorPreview`；
 * - `?settings-preview=1` 挂载 F-07 弹窗式设置中心与 ⌘K 全局命令面板独立验证视图 `SettingsCenterPreview`；
 * - `?shell-preview=1` 挂载 F-01 三栏壳层与三主题独立验证视图 `WorkbenchShellPreview`；
 * - `?smoke=1` 隔离挂载 M3-1 纯冒烟验证壳 `DesktopSmokeApp`；
 * - 默认 `/` 干净挂载正式工作台 `DesktopWorkbenchApp`（最终根入口切换统一由 #316 I-01 收口）。
 */

import "./styles/tokens.css";
import "./styles/shell.css";
import "./styles/sidebar.css";
import "./styles/timeline.css";
import "./styles/composer.css";
import "./styles/inspector.css";
import "./styles/settings.css";
import { render } from "solid-js/web";
import { DesktopSmokeApp } from "./workbench/DesktopSmokeApp.js";
import { DesktopWorkbenchApp } from "./workbench/DesktopWorkbenchApp.js";
import { ComposerPreview } from "./workbench/composer/ComposerPreview.js";
import { ConversationPreview } from "./workbench/conversation/ConversationPreview.js";
import { InspectorPreview } from "./workbench/inspector/InspectorPreview.js";
import { WorkbenchShellPreview } from "./workbench/layout/WorkbenchShellPreview.js";
import { SettingsCenterPreview } from "./workbench/settings/SettingsCenterPreview.js";
import { SidebarPreviewApp } from "./workbench/sidebar/SidebarPreviewApp.js";

const rootEl = document.getElementById("root");
if (rootEl) {
  const params =
    typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;
  const isSidebarPreview = params?.get("sidebar-preview") === "1";
  const isShellPreview = params?.get("shell-preview") === "1";
  const isConversationPreview = params?.get("conversation-preview") === "1";
  const isComposerPreview = params?.get("composer-preview") === "1";
  const isInspectorPreview = params?.get("inspector-preview") === "1";
  const isSettingsPreview = params?.get("settings-preview") === "1";
  const isSmokeMode = params?.get("smoke") === "1";

  render(
    () =>
      isSidebarPreview ? (
        <SidebarPreviewApp />
      ) : isShellPreview ? (
        <WorkbenchShellPreview />
      ) : isConversationPreview ? (
        <ConversationPreview />
      ) : isComposerPreview ? (
        <ComposerPreview />
      ) : isInspectorPreview ? (
        <InspectorPreview />
      ) : isSettingsPreview ? (
        <SettingsCenterPreview />
      ) : isSmokeMode ? (
        <DesktopSmokeApp />
      ) : (
        <DesktopWorkbenchApp />
      ),
    rootEl,
  );
}
