export type DirectoryStatus = "connecting" | "disconnected" | "restricted" | "loading" | "ready" | "failed";

export interface RunOptions {
  models: readonly string[];
  permissions: readonly { id: string; label: string; dangerous: boolean; description?: string | null | undefined }[];
  efforts: readonly string[];
  defaultModel: string | null;
  defaultPermission: string | null;
}
export interface Selection { model?: string; permissionMode?: string }

export interface DirectoryNode {
  readonly epoch: string;
  readonly remote?: {
    readonly generation: number;
    readonly added: number;
    readonly reason: string;
    readonly fingerprint: string;
    readonly status: "connected" | "connecting" | "disconnected";
  } | undefined;
  readonly nodeId: string;
  readonly label: string;
  readonly local: boolean;
  readonly host?: { active: number; degraded: boolean; tampered: number } | undefined;
  readonly settings?: "local" | "remote" | "basic" | undefined;
  readonly status: DirectoryStatus;
  readonly sessions: readonly {
    readonly sessionId: string;
    readonly workspacePath?: string;
    readonly gitBranch?: string | null | undefined;
    readonly harnessId?: string;
    readonly generation: string | null;
    readonly title: string | null;
    readonly isRunning: boolean;
    readonly queuedInputs?: number;
    readonly pendingApprovals?: number;
    readonly images?: boolean;
    readonly supportsNativeResume?: boolean;
    readonly idleSecs?: number;
    readonly supportsFork?: boolean;
    readonly supportsRevert?: boolean;
    readonly isWorktree?: boolean;
    readonly worktreePath?: string | null | undefined;
    readonly worktreeCleaned?: boolean;
    readonly supportsReview?: boolean;
    readonly options?: RunOptions | undefined;
    readonly model?: string | null | undefined;
    readonly permissionMode?: string | null | undefined;
  }[];
}

export type SessionRow = DirectoryNode["sessions"][number];

export type DirectoryEvent =
  | { type: "node"; node: DirectoryNode }
  | { type: "host"; nodeId: string; epoch: string; host: DirectoryNode["host"] }
  | { type: "removed"; nodeId: string }
  | { type: "error"; source: "host" | "remotes" };
