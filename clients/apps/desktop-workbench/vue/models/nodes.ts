import { shallowReactive } from "vue";
import type { DirectoryNode } from "../shared/directory";

export function nodeState() {
  return shallowReactive({
    preview: null as { node: string; url: string; fingerprint: string; expires: number } | null,
    removing: null as DirectoryNode | null, busy: false, notice: "", progress: "",
  });
}
