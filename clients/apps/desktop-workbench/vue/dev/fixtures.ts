import { keyOf, type Entry, type Update, type Subscribe } from "../shared/entry";

export const entries: [Entry, ...Entry[]] = [
  { node: "Jack-MacBook", id: "1", project: "projects/Auriga", title: "工作台五栏舞台布局与协议对齐", branch: "feat/five-zone-stage",
    question: "请用五栏自适应布局重构 Auriga 工作台，保留 Daylight 为默认主题。左上角固定 Auriga 品牌图标，会话列表展示项目和驱动图标，右侧具备标签轮流切面板的示例任务、双栏代码审阅和子代理，方便与原型对照。",
    answer: "已更新 DesktopWorkbenchApp.tsx、tokens.css 等 3 个文件，可在右侧「任务」查看进度。未修改的配置沿用驱动默认值。继续前，请确认远程节点断连后的恢复策略。" },
  { node: "Jack-MacBook", id: "2", project: "projects/Auriga", title: "M4-3 多节点断线重连保护", branch: "fix/m4-reconnect-guard",
    question: "切换节点时如何保留输入内容？", answer: "每个节点的会话单独保存草稿。可以试着输入一段话，再切换到另一台设备。" },
  { node: "gpu-node #7f3a", id: "1", project: "PCB-AGENT", title: "层叠图 ERC 门禁与 DNP", branch: "feat/erc-v3",
    question: "检查这轮设计审阅进度。", answer: "正在整理变更清单。打开协作区可查看任务与子代理。" },
  { node: "Jack-MacBook", id: "3", project: "projects/Auriga", title: "三套主题的颜色对比度审计", branch: "chore/token-audit",
    question: "请检查三套主题下的焦点状态。", answer: "使用左下角的主题按钮轮换配色，按 Tab 检查焦点轮廓。" },
  { node: "Jack-MacBook", id: "4", project: "sandbox/Auriga", title: "多轮对话导出基准与性能实验", branch: "exp/stream-bench",
    question: "如何比较两次预览结果？", answer: "保持视口、主题和示例内容一致，再逐区比对。" },
  { node: "gpu-node #7f3a", id: "2", project: "PCB-AGENT", title: "脚本流水线检查", branch: "main",
    question: "检查当前工作目录。", answer: "此处仅为示例，不会访问本机文件。" },
];

export function createExampleSource() {
  const listeners = new Set<(event: Update) => void>();
  const subscribe: Subscribe = (receive) => {
    listeners.add(receive);
    return () => listeners.delete(receive);
  };
  function publish(update: Update) {
    if (!entries.some((entry) => keyOf(entry) === keyOf(update))) return;
    for (const receive of listeners) receive(update);
  }
  return { subscribe, publish };
}
