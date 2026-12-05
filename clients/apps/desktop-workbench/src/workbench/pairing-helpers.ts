/**
 * 前端侧配对码解析、SPKI 指纹格式化、断线分类标签与远程运维校验纯函数辅助。
 *
 * 严格零 DOM / `@tauri-apps/*` 耦合，供组件与 Vitest 单元测试共用。
 */

import type { RemoteDisconnectCategory } from "@auriga/contract-client";

export const PAIRING_CODE_PREFIX = "auriga-pair:v1:";
export const PAIRING_TTL_MIN_SECONDS = 30;
export const PAIRING_TTL_MAX_SECONDS = 600;

/** 脱敏后的配对码预览信息（严禁包含 `pairingToken` 原文）。 */
export interface ParsedPairingPreview {
  readonly nodeId: string;
  readonly url: string;
  readonly spkiSha256: string;
  readonly spkiGroupedFingerprint: string;
  readonly expiresAtMs: number;
}

export type ParsePairingCodeOutcome =
  | { readonly ok: true; readonly preview: ParsedPairingPreview }
  | { readonly ok: false; readonly message: string };

/** 将 64 位小写十六进制 SHA-256 指纹每 4 字符分组展示。 */
export function formatSpkiGrouped(hex: string): string {
  const clean = hex.trim().toLowerCase();
  if (!clean) {
    return "未提供";
  }
  const groups: string[] = [];
  for (let i = 0; i < clean.length; i += 4) {
    groups.push(clean.slice(i, i + 4));
  }
  return groups.join(" ");
}

function decodeBase64UrlUtf8(rawB64Url: string): string {
  const normalized = rawB64Url.replace(/-/g, "+").replace(/_/g, "/");
  if (!/^[A-Za-z0-9+/=]+$/.test(normalized)) {
    throw new Error("Base64URL 字符无效");
  }
  const padLen = (4 - (normalized.length % 4)) % 4;
  const padded = normalized + "=".repeat(padLen);

  if (typeof globalThis.atob === "function") {
    const bin = globalThis.atob(padded);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) {
      bytes[i] = bin.charCodeAt(i);
    }
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  }
  throw new Error("当前运行时缺少 Base64 解码器");
}

function isValidHex64(input: string): boolean {
  return /^[0-9a-fA-F]{64}$/.test(input);
}

/**
 * 在前端对粘贴的 `auriga-pair:v1:...` 配对码执行严格预检：
 * - 拒绝空串、非前缀、畸形 Base64/JSON；
 * - 仅允许 `https://` 或 `wss://`，明确拦截 `http://`、`ws://`、含 query/fragment 或缺少端口/主机；
 * - 强制要求 `spkiSha256` 为 64 位十六进制指纹、`nodeId` 与 `pairingToken` 非空；
 * - 返回结果不包含 `pairingToken` 原文，确保 UI 渲染不会落入 DOM。
 */
export function parsePairingCodeClientSide(rawCode: string): ParsePairingCodeOutcome {
  const trimmed = rawCode.trim();
  if (!trimmed) {
    return { ok: false, message: "请输入或粘贴短期加密配对码" };
  }
  if (!trimmed.startsWith(PAIRING_CODE_PREFIX)) {
    return {
      ok: false,
      message: "配对码前缀无效，请确认已完整复制远端宿主签发的短期配对码",
    };
  }
  const encoded = trimmed.slice(PAIRING_CODE_PREFIX.length);
  if (!encoded) {
    return { ok: false, message: "配对码载荷为空" };
  }

  let parsedUnknown: unknown;
  try {
    const jsonText = decodeBase64UrlUtf8(encoded);
    parsedUnknown = JSON.parse(jsonText);
  } catch (err) {
    return {
      ok: false,
      message: `配对码解码失败：${err instanceof Error ? err.message : String(err)}`,
    };
  }

  if (!parsedUnknown || typeof parsedUnknown !== "object") {
    return { ok: false, message: "配对码内容必须为 JSON 对象" };
  }

  const obj = parsedUnknown as Record<string, unknown>;
  const urlStr = typeof obj.url === "string" ? obj.url.trim() : "";
  const nodeId = typeof obj.nodeId === "string" ? obj.nodeId.trim() : "";
  const spki = typeof obj.spkiSha256 === "string" ? obj.spkiSha256.trim().toLowerCase() : "";
  const pairingToken = typeof obj.pairingToken === "string" ? obj.pairingToken.trim() : "";
  const expiresAtMs =
    typeof obj.expiresAtMs === "number" && Number.isFinite(obj.expiresAtMs)
      ? obj.expiresAtMs
      : 0;

  if (!urlStr) {
    return { ok: false, message: "配对码缺少 url 字段" };
  }
  let parsedUrl: URL;
  try {
    parsedUrl = new URL(urlStr);
  } catch {
    return { ok: false, message: "配对码目标 URL 格式无效" };
  }
  if (parsedUrl.protocol !== "https:" && parsedUrl.protocol !== "wss:") {
    return {
      ok: false,
      message: `安全策略仅允许 https:// 或 wss:// 加密连接（已拒绝 ${parsedUrl.protocol}）`,
    };
  }
  if (parsedUrl.search || parsedUrl.hash) {
    return { ok: false, message: "配对码目标 URL 不得携带 query 或 fragment 参数" };
  }
  if (!parsedUrl.hostname) {
    return { ok: false, message: "配对码目标 URL 缺少有效主机名" };
  }
  if (!nodeId) {
    return { ok: false, message: "配对码缺少 nodeId 字段" };
  }
  if (!isValidHex64(spki)) {
    return {
      ok: false,
      message: "SPKI 指纹必须为 64 位十六进制 SHA-256 字符串",
    };
  }
  if (!pairingToken) {
    return { ok: false, message: "配对码缺少 pairingToken 字段" };
  }

  return {
    ok: true,
    preview: {
      nodeId,
      url: urlStr,
      spkiSha256: spki,
      spkiGroupedFingerprint: formatSpkiGrouped(spki),
      expiresAtMs,
    },
  };
}

/** 格式化远程断连或拒连分类说明（精准区分四类典型故障及用户断开）。 */
export function formatDisconnectCategoryLabel(
  category: RemoteDisconnectCategory | string | null | undefined,
): string {
  switch (category) {
    case "tls_spki_mismatch":
      return "证书指纹不匹配 (tls_spki_mismatch)：已拦截连接并停止自动重连，请核对远端叶证书指纹。";
    case "auth_rejected":
      return "设备认证被拒绝或已撤销 (auth_rejected)：请在本机宿主重新签发配对码并完成 2A 审批。";
    case "self_loopback":
      return "检测到本机自连回环 (self_loopback)：已自动断开同节点远程链路，请直接使用本机节点。";
    case "network_unreachable":
      return "网络不可达或心跳超时 (network_unreachable)：将在网络恢复时自动探活重连。";
    case "protocol_incompatible":
      return "协议版本或帧尺寸不兼容 (protocol_incompatible)：请升级桌面工作台或目标宿主。";
    case "user_disconnected":
      return "已由用户手动断开连接 (user_disconnected)。";
    default:
      return "连接已断开。";
  }
}

/** 校验 `remote_pairing_code` 的 TTL 边界（30..=600 秒）与通告 URL 前缀。 */
export function validatePairingIssueParams(
  advertiseUrlRaw: string,
  ttlRaw: string,
): { readonly ok: true; readonly advertiseUrl: string | null; readonly ttlSeconds: number }
  | { readonly ok: false; readonly message: string } {
  const cleanUrl = advertiseUrlRaw.trim();
  if (cleanUrl) {
    let parsed: URL;
    try {
      parsed = new URL(cleanUrl);
    } catch {
      return { ok: false, message: "通告地址格式无效，请输入完整 https:// 或 wss:// 地址" };
    }
    if (parsed.protocol !== "https:" && parsed.protocol !== "wss:") {
      return {
        ok: false,
        message: "通告地址仅允许 https:// 或 wss://（明文 http:// / ws:// 已拦截）",
      };
    }
  }

  const parsedTtl = Number(ttlRaw.trim() || "300");
  if (
    !Number.isInteger(parsedTtl) ||
    parsedTtl < PAIRING_TTL_MIN_SECONDS ||
    parsedTtl > PAIRING_TTL_MAX_SECONDS
  ) {
    return {
      ok: false,
      message: `有效时长（TTL）必须为 ${PAIRING_TTL_MIN_SECONDS}～${PAIRING_TTL_MAX_SECONDS} 秒之间的整数`,
    };
  }

  return {
    ok: true,
    advertiseUrl: cleanUrl || null,
    ttlSeconds: parsedTtl,
  };
}
