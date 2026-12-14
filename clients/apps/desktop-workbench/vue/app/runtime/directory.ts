import { connectDirectory } from "../../backend/directory";
import type { DirectoryBridge } from "../../backend/desktop";
import { createDirectory } from "../../models/directory";

export function startDirectory(bridge: DirectoryBridge) {
  const { nodes, error, receive } = createDirectory();
  return { nodes, error, ...connectDirectory(bridge, receive) };
}
