import type { DirectoryNode } from "./directory";

export function settingsSections(scope: DirectoryNode["settings"]) {
  if (!scope) return [];
  const local = scope === "local";
  const basic = scope === "basic";
  return [
    { name: "工作台", tabs: [...(basic ? [] : ["通用"]), "外观", "通知", "快捷键"] },
    { name: "运行环境", tabs: local ? ["节点连接", "智能体驱动"] : basic ? [] : ["节点连接"] },
    { name: "远程接入", tabs: local ? ["网关服务", "信任设备"] : [] },
    { name: "系统", tabs: local ? ["存储空间", "数据备份", "运行诊断", "关于"] :
      basic ? ["关于"] : ["存储空间", "关于"] },
  ];
}
