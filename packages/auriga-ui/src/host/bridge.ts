/**
 * 共享工作台依赖的极薄跨端宿主桥接契约（隔离 Web/PWA 与 Tauri 桌面端约 5% 平台差异）。
 */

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
