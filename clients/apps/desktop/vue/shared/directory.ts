import type { NativeOption, OptionValues } from "./native-options";

export type DirectoryStatus = "connecting" | "disconnected" | "restricted" | "loading" | "ready" | "failed";

export interface RunOptions {
  readonly descriptors?: readonly NativeOption[];
  models: readonly string[];
  permissions: readonly { id: string; label: string; dangerous: boolean; description?: string | null | undefined }[];
  efforts: readonly string[];
  defaultModel: string | null;
  defaultPermission: string | null;
}
export interface Selection { model?: string; permissionMode?: string; sessionOptions?: OptionValues }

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
  readonly canManageConnections?: boolean;
  readonly host?: { active: number; degraded: boolean; tampered: number } | undefined;
  readonly driverNames?: Readonly<Record<string, string>> | undefined;
  readonly settings?: "local" | "remote" | "basic" | undefined;
  readonly status: DirectoryStatus;
  readonly authorizationLost?: boolean;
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
    readonly sessionOptions?: Readonly<OptionValues> | undefined;
    readonly model?: string | null | undefined;
    readonly permissionMode?: string | null | undefined;
  }[];
}

export type SessionRow = DirectoryNode["sessions"][number];

export function canResume(node: DirectoryNode) {
  return !node.authorizationLost && ["disconnected", "connecting", "loading"].includes(node.status);
}

export function sameRegistration(a: DirectoryNode, b: DirectoryNode) {
  return a.local === b.local && a.nodeId === b.nodeId && a.remote?.added === b.remote?.added &&
    a.remote?.fingerprint.toLowerCase() === b.remote?.fingerprint.toLowerCase();
}

export type DirectoryEvent =
  | { type: "node"; node: DirectoryNode }
  | { type: "enumerated"; nodeIds: readonly string[] }
  | { type: "host"; nodeId: string; epoch: string; host: DirectoryNode["host"] }
  | { type: "drivers"; nodeId: string; epoch: string; driverNames: Readonly<Record<string, string>> }
  | { type: "removed"; nodeId: string }
  | { type: "error"; source: "host" | "remotes" };
