/**
 * L2-3 多栏生产力外壳与本机宿主管控中心骨架。
 *
 * 汇聚多节点会话树侧栏、分屏时间线、原始 ACP 载荷检查器（RawInspector）、双模连接状态、
 * 配对 SPKI 指纹审批弹窗、免配证书远程网关热开关与一致性备份向导。
 */

import { BLOB_URI_SCHEME, PROTOCOL_VERSION, type HelloFrame } from "@auriga/contract-client";
import type { TimelineItemModel } from "../components/timeline/model.js";
import type { DesktopPlatformTag } from "../styles/theme.js";

export * from "./layout/escape-stack.js";
export * from "./layout/layout-model.js";

export const DESKTOP_APP_ID = "auriga-desktop-workbench" as const;
export const DEFAULT_DESKTOP_PLATFORM: DesktopPlatformTag = "tauri-windows";
export const DESKTOP_BLOB_SCHEME = BLOB_URI_SCHEME;

/** 构造桌面工作台连接首帧 Hello 握手载荷。 */
export function createDesktopHello(productVersion: string): HelloFrame {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion,
    clientKind: "local_workbench",
    features: [],
  };
}

/** 工作台激活会话视图最小骨架状态（按 `(nodeId, sessionId)` 命名空间隔离，见 ADR-0006）。 */
export interface WorkbenchSessionPaneState {
  readonly nodeId: string;
  readonly sessionId: string;
  readonly items: readonly TimelineItemModel[];
}
