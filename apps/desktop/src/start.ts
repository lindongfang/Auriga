import { deviceStorageKey } from '@auriga/client';
import { mountAuriga } from '@auriga/ui';
import { deviceStorage } from './device-storage.js';

declare global {
  interface Window {
    __TAURI__: {
      core: { invoke<T>(command: string, args: object): Promise<T> };
    };
  }
}

const { invoke } = window.__TAURI__.core;

mountAuriga({
  defaultOrigin: '',
  deviceName: '我的电脑',
  code: '',
  storage(scope, warn) {
    const key = deviceStorageKey(scope);
    return deviceStorage(
      () => invoke<string | null>('read_device', { key }),
      (value) => invoke<void>('write_device', { key, value }),
      warn,
    );
  },
});
