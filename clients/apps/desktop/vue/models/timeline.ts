import { shallowReactive } from "vue";
import { TimelineIndex, type SessionTimelineState } from "@auriga/contract-client";

export function feedMap<T>() {
  return shallowReactive(new Map<string, T>());
}

export type History = SessionTimelineState;
export type Message = History["mainItems"][number];
export type Generation = History["generation"];

export interface HistorySeam {
  readonly token: string;
  readonly boundary: number;
  readonly gap: boolean;
  readonly complete: boolean;
  readonly turn: number;
  readonly anchor: number;
  readonly seen: ReadonlySet<string>;
}

export function timeline(nodeId: string, sessionId: string) {
  return shallowReactive({
    index: new TimelineIndex(nodeId, sessionId),
    history: null as History | null,
    historySeams: new Map<string | null, HistorySeam>(),
    summaryFor: null as string | null,
    get displayGeneration(): string | null { return this.summaryFor ?? this.index.generation; },
    childEpoch: 0,
    expandedScopes: new Set<string>(),
    recoveryBatches: 0,
    recoveryNotice: "",
    reading: false,
    readError: false,
    mode: "snapshot" as "snapshot" | "following" | "recovering" | "interrupted" | "gap",
  });
}
export type Timeline = ReturnType<typeof timeline>;
export function freshIndex(nodeId: string, sessionId: string) {
  return new TimelineIndex(nodeId, sessionId);
}
