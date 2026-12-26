import { shallowRef } from "vue";
import { sameRegistration, type DirectoryNode, type DirectoryEvent } from "../shared/directory";

export function createDirectory() {
  const nodes = shallowRef<readonly DirectoryNode[]>([]);
  const error = shallowRef<"host" | "remotes" | null>(null);
  const selected = shallowRef<DirectoryNode | null>(null);
  const enumerated = shallowRef(false);
  let initial = true;
  let removed = false;

  function select(node: DirectoryNode) {
    const current = nodes.value.find(n => sameRegistration(n, node) && n.epoch === node.epoch);
    if (!current || current.status !== "ready") return;
    initial = removed = false;
    selected.value = current;
    return current;
  }

  function update(rows: readonly DirectoryNode[]) {
    const previous = selected.value;
    if (previous && !removed) {
      const current = rows.find(row => sameRegistration(row, previous));
      removed = !current;
      // 目标被移除或重新登记，仅保留离线标识，等待用户明确选择。
      selected.value = current ?? { nodeId: previous.nodeId, label: previous.label, local: previous.local,
        status: "disconnected", epoch: "", sessions: [] };
    } else if (initial) {
      const local = rows.find(row => row.local);
      if (local?.status === "ready") {
        selected.value = local;
        initial = false;
      } else if (enumerated.value && local?.status !== "loading" && local?.status !== "connecting") {
        // 同轮先排到的节点仍在连接或读取授权摘要时，后到的结果不能抢先。
        const first = rows.find(n => !n.local && ["connecting", "loading", "ready"].includes(n.status));
        if (!first || first.status === "ready") {
          selected.value = first ?? null;
          initial = false;
        }
      }
    }
    nodes.value = rows;
  }

  function receive(event: DirectoryEvent) {
    if (event.type === "error") {
      error.value = event.source;
      return;
    }
    if (event.type === "enumerated") {
      const order = new Map(event.nodeIds.map((id, index) => [id, index]));
      const rank = (n: DirectoryNode) => n.local ? -1 : order.get(n.nodeId) ?? event.nodeIds.length;
      enumerated.value = true;
      update([...nodes.value].sort((a, b) => rank(a) - rank(b)));
      return;
    }
    if (event.type === "removed") {
      update(nodes.value.filter(n => n.nodeId !== event.nodeId));
      return;
    }
    if (event.type === "host") {
      update(nodes.value.map(n => n.local && n.nodeId === event.nodeId && n.epoch === event.epoch
        ? { ...n, host: event.host } : n));
      return;
    }
    if (event.type === "drivers") {
      if (!nodes.value.some(n => n.nodeId === event.nodeId && n.epoch === event.epoch)) return;
      update(nodes.value.map(n => n.nodeId === event.nodeId && n.epoch === event.epoch
        ? { ...n, driverNames: event.driverNames } : n));
      return;
    }
    const next = event.node;
    const index = nodes.value.findIndex(node => node.nodeId === next.nodeId);
    const updated = nodes.value.slice();
    updated[index === -1 ? updated.length : index] = next;
    update(updated);
  }
  return { nodes, error, receive, selected, select, enumerated };
}
