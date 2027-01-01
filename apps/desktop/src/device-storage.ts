type Credential = string | null;

/** Keep a rotated credential usable while the OS store is temporarily unavailable. */
export async function deviceStorage(
  read: () => Promise<Credential>,
  write: (value: Credential) => Promise<void>,
  warn: (text: string) => void,
) {
  let persisted = await read();
  let current = persisted;
  let pending = false;
  let queue = Promise.resolve();

  function sync() {
    const next = queue.then(async () => {
      const latest = await read();
      if (!pending || latest !== persisted) {
        // Another instance has already rotated or replaced this binding.
        current = persisted = latest;
        pending = false;
        return;
      }
      const value = current;
      try {
        await write(value);
        persisted = value;
        pending = current !== value;
      } catch {
        warn('Windows 凭据管理器写入失败。已保留本次连接，稍后会重试保存。');
      }
    });
    queue = next.catch(() => {});
    return next;
  }

  function update(value: Credential) {
    current = value;
    pending = true;
  }
  return {
    sync,
    getItem: () => current,
    setItem: (_key: string, value: string) => update(value),
    removeItem: () => update(null),
  };
}
