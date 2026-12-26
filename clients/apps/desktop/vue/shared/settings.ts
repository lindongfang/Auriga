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

/**
 * 优先依据宿主上报的平台标识判定是否为 macOS，未显式指定时回退至浏览器 UA。
 */
export function isMacPlatform(platform?: string, userAgent = ""): boolean {
  if (platform) return platform === "tauri-macos";
  return /Macintosh|Mac OS X/.test(userAgent);
}

export function shortcutList(writable: boolean, mac: boolean) {
  const mod = mac ? "⌘ + " : "Ctrl + ";
  const groups = [{ name: "工作台", items: [[mod + ",", "打开设置"], ["Esc", "逐层返回"]] }];
  if (writable) {
    groups[0]!.items.push([mod + "K", "打开会话命令中心"], [mod + "B", "切换停靠会话栏（宽窗口）"],
      [mod + "J", "切换协作区"]);
    groups.push({ name: "输入消息", items: [
      ["@", "引用工作区文件"], ["Enter", "发送消息，运行中排队"], ["Shift + Enter", "换行"],
      ["Ctrl + C", "输入框内没有草稿、引用、附件或选中文字时停止当前回合"],
    ] }, { name: "协作区", items: [[mod + "F", "搜索正在审阅的代码"], ["[ / ]", "切换相邻文件或子代理"]] });
  }
  return groups;
}

export function versionInfo(ui: unknown, host: string) {
  const version = (value: unknown) => typeof value === "string" && value.length <= 64 &&
    /^v?\d+(?:\.\d+){0,3}(?:[-+][a-z0-9.-]+)?$/i.test(value) ? value : "未提供";
  return [["Auriga 前端版本", version(ui)], ["宿主版本", version(host)], ["许可", "Apache-2.0"]] as const;
}
