/**
 * Auriga 轻量同源 Web 远程/移动伴侣端入口骨架（@auriga/remote-companion）。
 *
 * 严格约束：
 * - 零 Tauri API 依赖，作为纯标准现代 Web 应用编译内嵌至 auriga-host HTTPS 服务；
 * - 聚焦远程高频协同（配对认证、会话流浏览、controlEpoch 接管、队列输入与严格权限审批）；
 * - 物理裁剪本机路径配置、TLS 配置与底层备份恢复等高危宿主运维面板。
 */

import { BLOB_HTTP_PREFIX } from "@auriga/contract-client";
import type { HostPlatformTag } from "@auriga/ui-theme";

export const REMOTE_APP_ID = "auriga-remote-companion" as const;
export const REMOTE_PLATFORM: HostPlatformTag = "browser";
export const REMOTE_BLOB_PREFIX = BLOB_HTTP_PREFIX;
export const ALLOW_HOST_OWNER_MUTATION_PANELS = false as const;
