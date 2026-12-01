/**
 * Auriga Tauri v2 桌面全功能工作台入口骨架（@auriga/desktop-workbench）。
 *
 * 职责定位：
 * - 面向本机 Owner 的宽屏多栏控制台（会话树、分屏时间线、Raw 载荷检查器）；
 * - 承载本机宿主专属管控中心（可视化配对公钥指纹审批弹窗、Tailscale/TLS 远程开关、原生目录选择、备份向导）。
 */

import { BLOB_URI_SCHEME } from "@auriga/contract-client";
import { ALLOW_RAW_HTML_INJECTION } from "@auriga/timeline-kit";
import type { HostPlatformTag } from "@auriga/ui-theme";

export const DESKTOP_APP_ID = "auriga-desktop-workbench" as const;
export const DEFAULT_DESKTOP_PLATFORM: HostPlatformTag = "tauri-windows";
export const DESKTOP_BLOB_SCHEME = BLOB_URI_SCHEME;
export const DESKTOP_XSS_GUARD = !ALLOW_RAW_HTML_INJECTION;
