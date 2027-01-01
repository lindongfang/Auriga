import { mountAuriga } from '@auriga/ui';

const code = new URLSearchParams(location.hash.slice(1)).get('pair') ?? '';
if (location.hash) history.replaceState(null, '', location.pathname + location.search);

if (isSecureContext && 'serviceWorker' in navigator) {
  const link = document.createElement('link');
  link.rel = 'manifest';
  link.href = '/manifest.webmanifest';
  document.head.append(link);
  void navigator.serviceWorker.register('/sw.js').catch(() => link.remove());
}

mountAuriga({
  defaultOrigin: location.origin,
  deviceName: matchMedia('(pointer: coarse)').matches ? '我的移动设备' : '我的浏览器',
  code,
  storage: async () => localStorage,
});
