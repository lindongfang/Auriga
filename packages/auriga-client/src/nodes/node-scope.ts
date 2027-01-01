/**
 * 按 `node_id` 严格物理隔离的多节点运行时作用域骨架。
 *
 * 边界纪律：每个已登记节点拥有独立的刷新锁名、广播频道名、游标状态与缓存前缀，
 * 切换或注销节点时绝不向其他节点泄漏会话、审批、事件或工作区状态。
 */

import type { NodeCursor, NodeEndpointConfig } from '../protocol/types.js';

/** 单节点完全隔离的客户端作用域状态。 */
export interface NodeScope {
  readonly endpoint: NodeEndpointConfig;
  readonly refreshLockName: string;
  readonly authBroadcastChannel: string;
  readonly queryKeyPrefix: readonly ['auriga', 'node', string];
  cursor: NodeCursor | null;
}

/**
 * 为指定节点创建物理隔离的客户端运行时作用域（审查 #3 修复）。
 *
 * 构造时立即复制并冻结端点快照，确保调用方后续复用并修改原配置对象时，
 * 已创建的旧 `NodeScope` 绝不会发生地址、游标、缓存键与刷新锁错配。
 */
export function createNodeScope(endpoint: NodeEndpointConfig): NodeScope {
  const snapshot: NodeEndpointConfig = Object.freeze({
    nodeId: endpoint.nodeId,
    baseUrl: endpoint.baseUrl,
    displayName: endpoint.displayName,
  });
  const queryKeyPrefix = Object.freeze(['auriga', 'node', snapshot.nodeId] as const);
  return {
    endpoint: snapshot,
    refreshLockName: `auriga:refresh:${snapshot.nodeId}`,
    authBroadcastChannel: `auriga:auth:${snapshot.nodeId}`,
    queryKeyPrefix,
    cursor: null,
  };
}

/** 生成强绑定 `node_id` 的查询缓存键，防止多节点切换时缓存串扰。 */
export function createNodeQueryKey(
  nodeId: string,
  domain: string,
  ...segments: readonly string[]
): readonly [string, string, string, string, ...string[]] {
  return ['auriga', 'node', nodeId, domain, ...segments];
}
