export function nextRequestId(): string {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  // 部分 WebView 只提供 getRandomValues。仍使用系统随机源生成独立的 128 位请求号。
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), byte =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
}
