import type {
  MultiNodeSessionManager, SessionSummary, TimelineGenerationToken,
} from "@auriga/contract-client";

export function sessionApi(manager: MultiNodeSessionManager, nodeId: string, valid: () => boolean,
  refresh: () => Promise<void>) {
  function id() {
    if (!valid()) throw new Error("连接已变更");
    return crypto.randomUUID();
  }

  return {
    refresh,
    async archived() {
      const result = await manager.sendCommand(nodeId, id(), "session_list", { includeArchived: true });
      return result.sessions.filter(row => row.archived).map(summary);
    },
    async drivers() {
      const result = await manager.sendCommand(nodeId, id(), "harness_config_list", {});
      return result.harnesses.filter(h => h.enabled).map(h => ({
        id: h.harnessId, name: h.displayName || h.harnessId,
      }));
    },
    create(workspacePath: string, harnessId: string, title: string | null) {
      return manager.sendCommand(nodeId, id(), "session_create", { workspacePath, harnessId, title });
    },
    rename(sessionId: string, title: string) {
      return manager.sendCommand(nodeId, id(), "session_rename", { sessionId, title });
    },
    archive(sessionId: string, archived: boolean) {
      return manager.sendCommand(nodeId, id(), "session_archive", { sessionId, archived, cleanupWorktree: false });
    },
    remove(sessionId: string) {
      return manager.sendCommand(nodeId, id(), "session_delete_hard", { sessionId, cleanupWorktree: false });
    },
    history(sessionId: string, generation: TimelineGenerationToken | null, cursorTurn: number | null) {
      return manager.sendCommand(nodeId, id(), "session_history_page", {
        sessionId, generation, subagentSessionId: null, direction: "backward_from_latest", cursorTurn, turnsPerPage: 10,
      });
    },
    children(sessionId: string, generation: TimelineGenerationToken | null) {
      return manager.sendCommand(nodeId, id(), "session_subagents_list", {
        sessionId, generation, parentSessionId: null,
      });
    },
  };
}

export function summary({ sessionId, title, isRunning, generation }: SessionSummary) {
  return { sessionId, title, isRunning, generation };
}

export type SessionApi = ReturnType<typeof sessionApi>;
