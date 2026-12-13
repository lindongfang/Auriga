import { shallowRef } from "vue";
import type { DirectoryNode, DirectoryEvent } from "../shared/directory";

export function createDirectory() {
  const nodes = shallowRef<readonly DirectoryNode[]>([]);
  const error = shallowRef<"host" | "remotes" | null>(null);
  function receive(event: DirectoryEvent) {
    if (event.type === "error") {
      error.value = event.source;
      return;
    }
    if (event.type === "removed") {
      nodes.value = nodes.value.filter(n => n.nodeId !== event.nodeId);
      return;
    }
    if (event.type === "host") {
      nodes.value = nodes.value.map(n => n.local && n.nodeId === event.nodeId && n.epoch === event.epoch
        ? { ...n, host: event.host } : n);
      return;
    }
    const next = event.node;
    const index = nodes.value.findIndex(node => node.nodeId === next.nodeId);
    const updated = nodes.value.slice();
    updated[index === -1 ? updated.length : index] = next;
    nodes.value = updated;
  }
  return { nodes, error, receive };
}
