export type DirectoryStatus = "connecting" | "disconnected" | "restricted" | "loading" | "ready" | "failed";

export interface DirectoryNode {
  readonly epoch: string;
  readonly nodeId: string;
  readonly label: string;
  readonly local: boolean;
  readonly status: DirectoryStatus;
  readonly sessions: readonly {
    readonly sessionId: string;
    readonly generation: string | null;
    readonly title: string | null;
    readonly isRunning: boolean;
    readonly queuedInputs?: number;
    readonly pendingApprovals?: number;
    readonly images?: boolean;
  }[];
}

export type SessionRow = DirectoryNode["sessions"][number];

export type DirectoryEvent =
  | { type: "node"; node: DirectoryNode }
  | { type: "error"; source: "host" | "remotes" };
