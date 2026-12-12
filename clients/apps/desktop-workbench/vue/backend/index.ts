type Subscribe<T> = (receive: (event: T) => void) => () => void;

export function createWindowBackend<T>(subscribe: Subscribe<T>) {
  let active = true;
  const releases = new Set<() => void>();
  const listen: Subscribe<T> = (receive) => {
    if (!active) throw new Error("窗口已关闭");
    let bound = true;
    const unsubscribe = subscribe((event) => {
      if (active && bound) receive(event);
    });
    function release() {
      if (!bound) return;
      bound = false;
      releases.delete(release);
      unsubscribe();
    }
    releases.add(release);
    return release;
  };
  return {
    listen,
    dispose() {
      active = false;
      for (const release of releases) release();
    },
  };
}
