import { shallowReactive } from "vue";

export type Progress = "pending" | "accepted" | "unknown" | "rejected" | "opened";
export function operations() {
  return shallowReactive(new Map<string, { progress: Progress }>());
}
