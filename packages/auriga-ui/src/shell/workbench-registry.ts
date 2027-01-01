/**
 * 工作台板块与上下文扩展注册表骨架。
 *
 * 边界纪律：
 * - 阶段 1 仅注册 `nodes` / `sessions` / `approvals` / `workspace` 四个真实业务域，
 *   绝不提前创建阶段 2/3 空壳页面或占位菜单；
 * - 阶段 2（群聊）与阶段 3（流程编排）通过同一注册位与上下文沉淀钩子零返工增量接入。
 */

import { PROTOCOL_VERSION } from '@auriga/client';
import type { AurigaHostBridge, CredentialStorageMode, HostTarget } from '../host/bridge.js';

/** 阶段 1 共享工作台模块列表。 */
export const STAGE1_WORKSPACE_SECTIONS = [
  'nodes',
  'sessions',
  'approvals',
  'workspace',
] as const;

export type Stage1WorkspaceSection = (typeof STAGE1_WORKSPACE_SECTIONS)[number];

/** 阶段增量注册的工作台导航贡献描述。 */
export interface WorkbenchSectionContribution {
  readonly id: string;
  readonly label: string;
  readonly order: number;
}

/** 支撑阶段 3“从直聊/群聊沉淀发起流程”的来源上下文扩展动作描述。 */
export interface ContextLaunchAction {
  readonly id: string;
  readonly label: string;
  readonly sourceKind: 'direct_session' | 'group_room';
}

/** 工作台增量注册表（阶段 1 仅承载四大真实域）。 */
export class WorkbenchRegistry {
  readonly #sections: WorkbenchSectionContribution[] = [];
  readonly #launchActions: ContextLaunchAction[] = [];

  /** 注册一个工作台导航板块。 */
  registerSection(contribution: WorkbenchSectionContribution): void {
    this.#sections.push(contribution);
    this.#sections.sort((a, b) => a.order - b.order);
  }

  /** 注册一个上下文发起动作（如阶段 3 从对话沉淀流程）。 */
  registerContextLaunchAction(action: ContextLaunchAction): void {
    this.#launchActions.push(action);
  }

  /** 返回有序导航板块列表。 */
  listSections(): readonly WorkbenchSectionContribution[] {
    return [...this.#sections];
  }

  /** 返回已注册的上下文发起动作。 */
  listContextLaunchActions(): readonly ContextLaunchAction[] {
    return [...this.#launchActions];
  }
}

/** 创建包含阶段 1 四个真实业务域的默认工作台注册表。 */
export function createStage1WorkbenchRegistry(): WorkbenchRegistry {
  const registry = new WorkbenchRegistry();
  registry.registerSection({ id: 'nodes', label: '节点', order: 10 });
  registry.registerSection({ id: 'sessions', label: '会话', order: 20 });
  registry.registerSection({ id: 'approvals', label: '审批', order: 30 });
  registry.registerSection({ id: 'workspace', label: '工作区', order: 40 });
  return registry;
}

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
