import type { OptionValues } from "../shared/native-options";
import { shallowReactive } from "vue";
import type { SessionRow } from "../shared/directory";

export interface Attachment {
  blobId: string;
  name: string;
  image: boolean;
  lease: "temporary" | "unconfirmed";
}
export const attachmentWarning = "附件状态未确认，请核对原节点，移除旧附件后重新选择。";
interface DraftAttachment extends Attachment { file: File }
export interface SavedDraft { revisionText?: string; text: string; references: string[]; uncertain: boolean; notice: string }

export function draft(row: SessionRow, saved?: SavedDraft) {
  return shallowReactive({
    refreshingRevision: false, refillCount: 0, revisionText: saved?.revisionText ?? "", reverting: false,
    sessionOptions: {} as OptionValues, turnOptions: {} as OptionValues,
    row, effort: "", configuring: false, text: saved?.text ?? "", references: saved?.references ?? [],
    attachments: [] as DraftAttachment[], uploading: 0, pending: false, disposed: false,
    paths: null as string[] | null, truncated: false, loading: false,
    uncertain: saved?.uncertain ?? false, notice: saved?.notice ?? "",
    get needsReselection(): boolean { return this.attachments.some(a => a.lease !== "temporary"); },
    get attachmentSummary(): string {
      return this.attachments.length && !this.needsReselection ? "已附加 " + this.attachments.length + " 个附件" : "";
    },
    get filled(): boolean { return !!(this.text.trim() || this.attachments.length || this.references.length); },
    get full(): boolean { return (this.row.queuedInputs ?? 0) >= 3; },
    get draftLocked(): boolean { return this.pending || this.disposed || this.uncertain; },
    get textLocked(): boolean { return this.disposed || (this.draftLocked && !this.refreshingRevision); },
    get locked(): boolean { return this.configuring || this.draftLocked; },
  });
}
