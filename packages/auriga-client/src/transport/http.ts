/**
 * 节点控制面 HTTP 请求 URL 规范化与命令传输基础工具。
 */

import { PROTOCOL_VERSION } from '../protocol/version.js';
import type { NodeEndpointConfig } from '../protocol/types.js';

/** 构造规范化的节点控制面 API URL，自动去除基础地址尾斜杠与路径前导重复斜杠。 */
export function buildNodeApiUrl(endpoint: NodeEndpointConfig, apiPath: string): string {
  const normalizedBase = endpoint.baseUrl.replace(/\/+$/, '');
  const trimmedPath = apiPath.replace(/^\/+/, '');
  if (trimmedPath.length === 0) {
    return `${normalizedBase}/api/${PROTOCOL_VERSION}`;
  }
  return `${normalizedBase}/api/${PROTOCOL_VERSION}/${trimmedPath}`;
}
