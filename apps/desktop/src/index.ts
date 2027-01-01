/**
 * Auriga Tauri 2 桌面壳前端入口骨架。
 *
 * 边界纪律：桌面产物绝不注册或打包 Service Worker，刷新凭证经宿主 OS 密钥环存储。
 */

import { describeWorkbenchShell, type AurigaHostBridge } from '@auriga/ui';

/** 桌面宿主桥接描述。 */
export const desktopHostBridge: AurigaHostBridge = {
  target: 'desktop',
  storageMode: 'os-keyring',
  supportsServiceWorker: false,
};

/** 生成桌面端工作台引导描述。 */
export function bootstrapDesktopApp() {
  return describeWorkbenchShell(desktopHostBridge);
}
