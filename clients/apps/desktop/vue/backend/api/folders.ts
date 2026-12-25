import { ContractCommandError } from "@auriga/contract-client";
import type { MultiNodeSessionManager } from "@auriga/contract-client";
import { folderError, createdChild } from "../../shared/folders";

export function folderMessage(error: unknown, writing: boolean) {
  if (error instanceof ContractCommandError) {
    if (error.category === "unauthorized") return "当前连接没有目录操作权限";
    if (error.category === "capability_unsupported") return "节点不支持此目录操作";
    if (error.category === "invalid_request") {
      if (!writing) return "目录不存在或无法读取，请返回主目录";
      if (error.publicMessage === "当前目录下已存在同名文件或文件夹") return "当前目录下已存在同名文件或文件夹";
      if (error.publicMessage === "宿主机父目录无写入权限，无法创建文件夹") return "当前目录无写入权限";
      return "请检查父目录与文件夹名称";
    }
  }
  return writing ? "创建结果未确认，请刷新目录核对" : "目录读取失败，请重试";
}

export function folders(manager: MultiNodeSessionManager, node: string, id: () => string, valid: () => boolean) {
  return {
    async list(path: string | null) {
      try {
        const data = await manager.sendCommand(node, id(), "host_list_directories", { path });
        if (!valid() || !data.currentPath || !Array.isArray(data.entries) || !Array.isArray(data.roots)) throw Error();
        return { data } as const;
      } catch (error) {
        return { error: folderMessage(error, false) } as const;
      }
    },
    async create(parentPath: string, name: string) {
      const invalid = folderError(name);
      if (invalid) return { error: invalid } as const;
      try {
        const data = await manager.sendCommand(node, id(), "host_create_directory", { parentPath, name });
        if (!valid() || data.parentPath !== parentPath || data.name !== name ||
            !createdChild(parentPath, name, data.path)) throw Error();
        return { data } as const;
      } catch (error) {
        return { error: folderMessage(error, true) } as const;
      }
    },
  };
}
