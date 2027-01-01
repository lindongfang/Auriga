/**
 * Auriga 跨端共享工作台 UI 骨架。
 *
 * 边界纪律：零 Tauri 依赖；阶段 1 仅保留 nodes / sessions / approvals / workspace 四个真实业务域，
 * 不提前创建阶段 2/3 空壳页面。
 */

import { PROTOCOL_VERSION } from '@auriga/client';

/** 宿主运行形态。 */
export type HostTarget = 'web' | 'desktop';

/** 宿主长期刷新凭证存储方式。 */
export type CredentialStorageMode = 'cookie-or-body' | 'os-keyring';

/** 共享 UI 依赖的极薄宿主桥接契约。 */
export interface AurigaHostBridge {
  readonly target: HostTarget;
  readonly storageMode: CredentialStorageMode;
  readonly supportsServiceWorker: boolean;
}

/** 阶段 1 共享工作台模块列表。 */
export const STAGE1_WORKSPACE_SECTIONS = [
  'nodes',
  'sessions',
  'approvals',
  'workspace',
] as const;

export type Stage1WorkspaceSection = (typeof STAGE1_WORKSPACE_SECTIONS)[number];

/** 返回当前工作台宿主摘要信息，用于启动自检与跨端渲染测试。 */
export function describeWorkbenchShell(host: AurigaHostBridge): {
  readonly protocolVersion: string;
  readonly target: HostTarget;
  readonly storageMode: CredentialStorageMode;
  readonly supportsServiceWorker: boolean;
  readonly sections: readonly Stage1WorkspaceSection[];
} {
  return {
    protocolVersion: PROTOCOL_VERSION,
    target: host.target,
    storageMode: host.storageMode,
    supportsServiceWorker: host.supportsServiceWorker,
    sections: STAGE1_WORKSPACE_SECTIONS,
  };
}
