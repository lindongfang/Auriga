import { shallowReactive } from "vue";
import { TimelineIndex, type SessionTimelineState } from "@auriga/contract-client";

export function feedMap<T>() {
  return shallowReactive(new Map<string, T>());
}

export type History = SessionTimelineState;
export type Message = History["mainItems"][number];
export type Generation = History["generation"];

export function timeline(nodeId: string, sessionId: string) {
  return shallowReactive({
    index: new TimelineIndex(nodeId, sessionId),
    history: null as History | null,
    emptyFor: null as string | null,
    get displayGeneration(): string | null { return this.index.generation ?? this.emptyFor; },
    childEpoch: 0,
    expanded: new Set<string>(),
    restartEarlier: false,
    reading: false,
    readError: false,
    notice: "",
    mode: "snapshot" as "snapshot" | "following" | "recovering" | "interrupted" | "gap",
  });
}
export type Timeline = ReturnType<typeof timeline>;
export function freshIndex(nodeId: string, sessionId: string) {
  return new TimelineIndex(nodeId, sessionId);
}
