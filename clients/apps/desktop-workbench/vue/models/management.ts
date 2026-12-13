import { shallowReactive } from "vue";
import { TimelineIndex, type SessionTimelineState } from "@auriga/contract-client";
import type { SessionRow } from "../shared/directory";

export type Operation = "create" | "rename" | "archive" | "restore" | "delete";
export interface Editor {
  kind: Operation;
  target: SessionRow | null;
  drivers: readonly { id: string; name: string }[] | null;
  error: string;
}

export function managementState() {
  return shallowReactive({
    archived: false,
    archives: [] as readonly SessionRow[],
    listing: false,
    selected: null as SessionRow | null,
    history: null as SessionTimelineState | null,
    reading: false,
    readError: false,
    editor: null as Editor | null,
    submitting: false,
    feedback: "",
    warning: "",
  });
}

export function newIndex(nodeId: string, row: SessionRow) {
  return new TimelineIndex(nodeId, row.sessionId);
}
