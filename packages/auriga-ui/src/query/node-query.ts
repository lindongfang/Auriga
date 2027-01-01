/**
 * 强制按 `node_id` 隔离的查询键构造封装，防止 Node A 状态泄漏至 Node B。
 */

import { createNodeQueryKey } from '@auriga/client';

/** 构造带 `['auriga', 'node', nodeId, ...]` 强前缀的节点域查询键。 */
export function buildNodeQueryKey(
  nodeId: string,
  section: string,
  ...parts: readonly string[]
): readonly [string, string, string, string, ...string[]] {
  return createNodeQueryKey(nodeId, section, ...parts);
}
