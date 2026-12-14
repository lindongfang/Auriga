export type Role = "client" | "notifier";
export interface Identity { device: string; role: Role; fingerprint: string }
export interface Request extends Identity { id: string; expires: number }
export interface Device extends Identity { generation: number; bound: boolean | null; count: number | null }
export interface Gateway { enabled: boolean; address: string; fingerprint: string; mode: string; connections: number; windows: number }
export type Confirmation = { kind: "toggle"; gateway: Gateway } |
  { kind: "decide"; item: Request; approve: boolean } | { kind: "revoke"; item: Device };

export function fingerprint(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{64}$/i.test(value);
}
export function grouped(value: string) {
  return fingerprint(value) ? value.match(/.{4}/g)?.join(" ") : "未提供";
}
export function label(id: string) {
  return /^[\p{L}\p{N}_.-]{1,64}$/u.test(id) && !/pt_|token|secret|hpke|[a-f0-9]{64}/i.test(id) ? id : "标识已隐藏";
}
export function address(value: string) {
  if (typeof value !== "string" || !/^(\[[a-f0-9:.]+\]|\d{1,3}(\.\d{1,3}){3}):\d{1,5}$/i.test(value)) return false;
  const port = Number(value.slice(value.lastIndexOf(":") + 1));
  if (port > 65535) return false;
  try {
    const host = value.slice(0, value.lastIndexOf(":"));
    return new URL("https://" + value).hostname === host || host.startsWith("[");
  } catch { return false; }
}

export function pairingPreview(code: string, note = "") {
  try {
    if (code.length > 16384 || !/^auriga-pair:v1:[a-zA-Z0-9_-]+$/.test(code)) return;
    const bytes = Uint8Array.from(atob(code.slice("auriga-pair:v1:".length).replaceAll("-", "+").replaceAll("_", "/")),
      ch => ch.charCodeAt(0));
    const data = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)) as Record<string, unknown>;
    if (data.v !== 1 || typeof data.nodeId !== "string" || !data.nodeId || /[\s/\\]|\.\./.test(data.nodeId) ||
        !fingerprint(data.spkiSha256) || typeof data.pairingToken !== "string" || !data.pairingToken.trim() ||
        typeof data.expiresAtMs !== "number" || !Number.isSafeInteger(data.expiresAtMs) || data.expiresAtMs <= Date.now() ||
        typeof data.url !== "string" || !/^(https|wss):\/\/(\[[a-f0-9:.]+\]|[\w.-]+):\d{1,5}\/?$/i.test(data.url)) return;
    if (!/^(https|wss):\/\//.test(data.url) || /[\p{Cc}]/u.test(data.nodeId) ||
        data.pairingToken.trim() !== data.pairingToken || /\p{Cc}/u.test(data.pairingToken) ||
        [data.url, data.nodeId, data.spkiSha256, note].some(v => v.includes(String(data.pairingToken)))) return;
    const url = new URL(data.url);
    if (url.port === "0") return;
    return { node: data.nodeId, url: data.url, fingerprint: data.spkiSha256, expires: data.expiresAtMs };
  } catch { return; }
}
