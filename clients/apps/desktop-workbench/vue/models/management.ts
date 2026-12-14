import { shallowReactive } from "vue";
import type { Timeline } from "./timeline";
import type { SessionRow, RunOptions } from "../shared/directory";

export type Operation = "fork" | "create" | "rename" | "archive" | "restore" | "delete";
export interface Editor {
  kind: Operation;
  directory: string;
  target: SessionRow | null;
  drivers: readonly { id: string; name: string; options?: RunOptions | undefined }[] | null;
  error: string;
}

export function managementState() {
  return shallowReactive({
    navigation: 0,
    archived: false,
    archives: [] as readonly SessionRow[],
    listing: false,
    selected: null as SessionRow | null,
    timeline: null as Timeline | null,
    get history() { return this.timeline?.history ?? null; },
    get reading() { return this.timeline?.reading ?? false; },
    get readError() { return this.timeline?.readError ?? false; },
    editor: null as Editor | null,
    submitting: false,
    feedback: "",
    warning: "",
  });
}
