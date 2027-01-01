/**
 * Auriga 纯 TypeScript 多节点客户端 SDK 公共导出门面。
 *
 * 边界纪律：严禁依赖或导入任何 `@tauri-apps/*`、React 或后端插件运行时；
 * 浏览器 `navigator.locks` 特征检测与受控封装唯一收口于 `./auth/refresh-lock.ts`。
 */

export { PROTOCOL_VERSION } from './protocol/version.js';
export type {
  ActionDescriptor,
  ApprovalMediation,
  ApprovalScope,
  CapabilitySupport,
  ConfigFieldDescriptor,
  CoreCapabilities,
  DriverCapabilities,
  ExtensionEvent,
  ExtensionValue,
  IntervenableTarget,
  IsolationLevel,
  NodeCursor,
  NodeEndpointConfig,
  OpenExtensions,
  OwnerKind,
  PluginRuntimeTopology,
  SecurityPosture,
  StandardSlots,
} from './protocol/types.js';
export {
  selectTokenRefreshStrategy,
  withTokenRefreshLock,
  type RefreshLockRuntimeLike,
  type TokenRefreshCoordinationStrategy,
  type WebLockManagerLike,
} from './auth/refresh-lock.js';
export { buildNodeApiUrl } from './transport/http.js';
export { createNodeQueryKey, createNodeScope, type NodeScope } from './nodes/node-scope.js';
export {
  deviceStorageKey,
  discoverNode,
  NodeConnection,
  type AuthorizedWorkspace,
  type NodeConnectionState,
} from './nodes/connection.js';
