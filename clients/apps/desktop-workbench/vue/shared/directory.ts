export type DirectoryStatus = "connecting" | "disconnected" | "restricted" | "loading" | "ready" | "failed";

export interface DirectoryNode {
  readonly nodeId: string;
  readonly label: string;
  readonly local: boolean;
  readonly status: DirectoryStatus;
  readonly sessions: readonly {
    readonly sessionId: string;
    readonly title: string | null;
    readonly isRunning: boolean;
  }[];
}

export type DirectoryEvent =
  | { type: "node"; node: DirectoryNode }
  | { type: "error"; source: "host" | "remotes" };
