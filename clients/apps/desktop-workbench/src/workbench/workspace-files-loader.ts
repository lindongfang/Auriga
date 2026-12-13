import type { WorkspaceFilesListResult } from "@auriga/contract-client";

type Context = { nodeId: string; sessionId: string | null; readable: boolean };

export function createWorkspaceFilesLoader(
  context: () => Context,
  publish: (result?: WorkspaceFilesListResult, error?: string) => void,
  loading: (active: boolean) => void,
) {
  let generation = 0;
  let disposed = false;
  let previous: Context | undefined;

  const clear = () => {
    generation++;
    publish();
    loading(false);
  };
  const sync = () => {
    const next = context();
    if (!next.readable || !next.sessionId || previous?.nodeId !== next.nodeId ||
        previous.sessionId !== next.sessionId) clear();
    previous = { ...next };
  };
  const dispose = () => {
    disposed = true;
    generation++;
  };
  const load = async (nodeId: string, sessionId: string, fetch: () => Promise<WorkspaceFilesListResult>) => {
    const selected = () => {
      const active = context();
      return !disposed && active.readable && nodeId === active.nodeId && sessionId === active.sessionId;
    };
    if (!selected()) return;
    previous = { ...context() };
    const request = ++generation;
    const current = () => request === generation && selected();
    loading(true);
    try {
      const result = await fetch();
      if (current() && result.sessionId === sessionId) publish(result);
    } catch (err) {
      if (current()) publish(undefined, err instanceof Error ? err.message : String(err));
    } finally {
      if (current()) loading(false);
    }
  };
  return { clear, load, sync, dispose };
}
