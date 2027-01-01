/**
 * Auriga Web PWA Service Worker 最小安全骨架。
 *
 * 硬性护栏（F10）：`fetch` 监听入口第一行必须直接放行 `/api/` 与非 GET 请求，
 * 避免拦截控制命令或因 SW 空闲回收干扰实时通信。
 */

self.addEventListener('fetch', (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.pathname.startsWith('/api/')) {
    return;
  }
});
