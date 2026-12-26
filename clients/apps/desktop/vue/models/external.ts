import type { OptionValues } from "../shared/native-options";
import { shallowReactive } from "vue";
import type { Driver, NativeRow } from "../shared/external";
import type { Attachment } from "./draft";

export function externalState() {
  return shallowReactive({
    directory: "", drivers: [] as Driver[], driver: undefined as Driver | undefined,
    rows: [] as NativeRow[], cursor: null as string | null, loading: false, notice: "",
    selected: undefined as NativeRow | undefined, preview: null as null | {
      items: readonly { kind: string; text: string }[]; truncated: boolean;
    },
    text: "", effort: "", turnOptions: {} as OptionValues, invalidated: new Set<string>(),
    invalidatedNames: [] as { key: string; label: string }[],
    attachments: [] as Attachment[], uploading: 0, pending: false, uncertain: false, needsCheck: false,
    get needsReselection(): boolean { return this.attachments.some(a => a.lease !== "temporary"); },
    get locked(): boolean { return this.pending || this.uncertain || !this.preview; },
  });
}
