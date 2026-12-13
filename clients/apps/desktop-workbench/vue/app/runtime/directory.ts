import { connectDirectory } from "../../backend/directory";
import type { DirectoryBridge } from "../../backend/desktop";
import { createDirectory } from "../../models/directory";

export function startDirectory(bridge: DirectoryBridge) {
  const { nodes, error, receive } = createDirectory();
  const dispose = connectDirectory(bridge, receive);
  return { nodes, error, dispose };
}
