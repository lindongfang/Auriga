/**
 * Auriga 纯净 Web / PWA 前端应用入口骨架。
 *
 * 边界纪律：严禁依赖或导入任何 `@tauri-apps/*` 包；
 * 仅在安全上下文（Tailscale HTTPS / localhost）启用 PWA Service Worker，
 * 局域网明文 HTTP 诚实降级为普通网页。
 */

import { selectTokenRefreshStrategy } from '@auriga/client';
import { describeWorkbenchShell, type AurigaHostBridge } from '@auriga/ui';

/** 判断 Service Worker `fetch` 事件是否必须首行直接放行。 */
export function shouldBypassServiceWorker(method: string, pathname: string): boolean {
  return method.toUpperCase() !== 'GET' || pathname.startsWith('/api/');
}

/** 按当前浏览器上下文构造 Web 宿主桥接描述。 */
export function createWebHostBridge(
  isSecureContext: boolean,
  hasNavigatorLocks: boolean
): {
  readonly bridge: AurigaHostBridge;
  readonly refreshStrategy: ReturnType<typeof selectTokenRefreshStrategy>;
  readonly pwaEnabled: boolean;
} {
  const bridge: AurigaHostBridge = {
    target: 'web',
    storageMode: 'cookie-or-body',
    supportsServiceWorker: isSecureContext,
  };
  return {
    bridge,
    refreshStrategy: selectTokenRefreshStrategy(isSecureContext, hasNavigatorLocks),
    pwaEnabled: isSecureContext,
  };
}

/** 生成 Web 端工作台引导描述。 */
export function bootstrapWebApp(isSecureContext: boolean, hasNavigatorLocks: boolean) {
  const host = createWebHostBridge(isSecureContext, hasNavigatorLocks);
  return {
    ...describeWorkbenchShell(host.bridge),
    refreshStrategy: host.refreshStrategy,
    pwaEnabled: host.pwaEnabled,
  };
}
