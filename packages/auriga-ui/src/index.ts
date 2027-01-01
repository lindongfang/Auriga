/**
 * Auriga 跨端共享工作台 UI 公共导出门面。
 *
 * 边界纪律：零 `@tauri-apps/*` 依赖；阶段 1 仅保留 `nodes / sessions / approvals / workspace`
 * 四个真实业务域，严禁提前创建阶段 2/3 空壳页面。
 */

export type { AurigaHostBridge, CredentialStorageMode, HostTarget } from './host/bridge.js';
export { buildNodeQueryKey } from './query/node-query.js';
export {
  buildHarnessUiRenderPlan,
  type HarnessUiRenderPlan,
} from './harness-renderer/index.js';
export {
  STAGE1_WORKSPACE_SECTIONS,
  WorkbenchRegistry,
  createStage1WorkbenchRegistry,
  describeWorkbenchShell,
  type ContextLaunchAction,
  type Stage1WorkspaceSection,
  type WorkbenchSectionContribution,
} from './shell/workbench-registry.js';
export type { SessionViewMode, SessionViewSpec } from './features/sessions/session-view.js';
export { NODES_FEATURE_ID } from './features/nodes/index.js';
export { APPROVALS_FEATURE_ID } from './features/approvals/index.js';
export { WORKSPACE_FEATURE_ID } from './features/workspace/index.js';
export { mountAuriga } from './features/nodes/mount.js';
