import { connectDirectory } from "../../backend/directory";
import type { DirectoryBridge } from "../../backend/desktop";
import { createDirectory } from "../../models/directory";

export function startDirectory(bridge: DirectoryBridge) {
  const { receive, ...directory } = createDirectory();
  return { ...directory, ...connectDirectory(bridge, receive) };
}
