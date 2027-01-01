/**
 * 阶段 1 `sessions` 域双模态会话视图契约。
 *
 * 从阶段 1 起即将 `SessionView` 锚定为 `standalone`（直聊全屏）与 `embedded`（嵌入式）双模态：
 * 阶段 2 群聊成员抽屉与阶段 3 `ApprovalGate` 分支纠偏可直接复用，避免推翻重写会话视图。
 */

/** 会话视图挂载模式。 */
export type SessionViewMode = 'standalone' | 'embedded';

/** `SessionView` 核心属性契约。 */
export interface SessionViewSpec {
  readonly nodeId: string;
  readonly sessionId: string;
  readonly mode: SessionViewMode;
  readonly interventionGateId?: string;
}
