/**
 * 全前端唯一允许访问 `navigator.locks` 的受控刷新协调模块。
 *
 * 边界纪律：由 `scripts/arch-check.mjs` 的 TypeScript AST 门禁守护，
 * 其余任何前端文件严禁以任何形式裸调 `navigator.locks`。
 */

/** 浏览器多标签页静默续期协调策略。 */
export type TokenRefreshCoordinationStrategy = 'web-locks+broadcast' | 'broadcast+server-grace';

/** 最小化的 Web Locks 兼容接口，避免引入完整 DOM 类型依赖。 */
export interface WebLockManagerLike {
  request<T>(name: string, callback: () => Promise<T> | T): Promise<T>;
}

/** 可注入的宿主运行时上下文（默认读取 `globalThis`）。 */
export interface RefreshLockRuntimeLike {
  readonly isSecureContext?: unknown;
  readonly navigator?:
    | {
        readonly locks?: WebLockManagerLike | undefined;
      }
    | undefined;
}

/**
 * 按浏览器运行上下文特征选择多标签页刷新策略。
 *
 * 安全上下文（Tailscale HTTPS / localhost）使用 `navigator.locks` + `BroadcastChannel`；
 * 局域网明文 HTTP 非安全上下文严禁调用 Web Locks（避免 `TypeError`），
 * 降级为 `BroadcastChannel` 协调并由服务端 10–15 秒并发宽限期兜底。
 */
export function selectTokenRefreshStrategy(
  isSecureContext: boolean,
  hasNavigatorLocks: boolean
): TokenRefreshCoordinationStrategy {
  if (isSecureContext && hasNavigatorLocks) {
    return 'web-locks+broadcast';
  }
  return 'broadcast+server-grace';
}

/**
 * 受控执行多标签页刷新临界区：安全上下文且存在 Web Locks 时加互斥锁，
 * 局域网明文 HTTP 或宿主无 Web Locks 时无异常安全降级执行。
 */
export async function withTokenRefreshLock<T>(
  nodeId: string,
  task: () => Promise<T> | T,
  runtime: RefreshLockRuntimeLike = globalThis as RefreshLockRuntimeLike
): Promise<{ readonly strategy: TokenRefreshCoordinationStrategy; readonly value: T }> {
  const isSecureContext = runtime.isSecureContext === true;
  const lockManager = runtime.navigator?.locks;
  const hasLocks = typeof lockManager?.request === 'function';
  const strategy = selectTokenRefreshStrategy(isSecureContext, hasLocks);

  if (strategy === 'web-locks+broadcast' && lockManager) {
    const value = await lockManager.request(`auriga:refresh:${nodeId}`, () => task());
    return { strategy, value };
  }

  const value = await task();
  return { strategy, value };
}
