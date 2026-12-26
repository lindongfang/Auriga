#!/usr/bin/env node
/**
 * 将单文件原型 docs/prototypes/auriga_agent.html 转换为按列/模块拆分的 html-canvas 全交互画布。
 *
 * 画布结构（6 大分组，共 27 帧）：
 * - 01-双轨与图标（2 帧）：方案 B 官方三角曜石盾 + 方案 B Duotone 左5右3规范卡
 * - 02-左侧会话栏（3 帧）：312×740 单列聚焦（目录树 / 状态流 / 归档目录）
 * - 03-中央对话与门禁（4 帧）
 * - 04-右侧协作面板（5 帧）：单列聚焦（文件树 / 任务 / 子代理 / 原始 JSON / 宽幅双栏 Diff + 变更滚轮）
 * - 05-弹窗与设置中心（7 帧）
 * - 06-整页总装与断点（6 帧）：Daylight / Slate / Obsidian 三主题完整五栏总装 + 中屏/窄屏/超窄抽屉断点
 */

import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { V2_EXTRA_CSS, V2_RUNTIME_SCRIPT } from './canvas-v2-patch.mjs';
import { RAIL_SHOWCASE_CARDS } from './canvas-rail-showcase.mjs';

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
const DEFAULT_SOURCE = join(SCRIPT_DIR, 'auriga_agent.html');
const DEFAULT_OUT_DIR = join(SCRIPT_DIR, 'canvas');

const STYLE_END_ANCHOR = '  </style>';
const BOOT_ANCHOR = '    renderAll();\n  </script>';

/**
 * 基于原件派生的 25 帧模块化切片与整页总装清单（加上 01 组 2 张规范卡共 27 帧）。
 */
const FRAMES = [
  // =========================================================================
  // 02 · 左侧会话栏（单列聚焦：48px 左轨 + 264px 侧栏 = 312×740，1:1 零缩放并排）
  // =========================================================================
  {
    id: '02-左侧会话栏/A-目录树视图.html',
    title: 'A · 目录树视图（二级直出 + 节点胶囊）',
    width: 312,
    height: 740,
    soloRegion: 'sidebar',
    theme: 'daylight',
    description: '单列聚焦目录树（方案 A2 定稿）：二级项目直出、单行语义色节点胶囊（本机 / 远端主机名）、底部离线重连条、凸显前置状态点。',
    preset: {
      railMode: 'tree',
      sidebarOpen: true,
      stageOpen: false,
    },
  },
  {
    id: '02-左侧会话栏/B-状态流视图.html',
    title: 'B · 状态流视图',
    width: 312,
    height: 740,
    soloRegion: 'sidebar',
    theme: 'daylight',
    description: '单列聚焦状态流：按待处理 / 运行中 / 空闲平铺（去日期分层）、语义色胶囊区分节点与目录、当天示时分且跨天示日期。',
    preset: {
      railMode: 'chats',
      activeThreadId: 'th-erc-gate',
      sidebarOpen: true,
      stageOpen: false,
    },
  },
  {
    id: '02-左侧会话栏/C-归档目录视图.html',
    title: 'C · 归档目录视图（二级直出 + 节点胶囊）',
    width: 312,
    height: 740,
    soloRegion: 'sidebar',
    theme: 'daylight',
    description: '单列聚焦归档箱：与目录树统一采用方案 A2 二级直出与语义色节点胶囊，按项目归档只读历史会话。',
    preset: {
      railMode: 'archived',
      activeThreadId: 'th-arch-1',
      sidebarOpen: true,
      stageOpen: false,
    },
  },

  // =========================================================================
  // 03 · 中央对话与门禁（单列聚焦：780×740，100% 像素专注消息流、门禁卡与输入区）
  // =========================================================================
  {
    id: '03-中央对话与门禁/A-多题提问门禁.html',
    title: 'A · 多题提问门禁（Elicitation）',
    width: 780,
    height: 740,
    soloRegion: 'chat',
    theme: 'daylight',
    description: '单列聚焦主对话与多题提问卡：顶栏已去续聊噪音、底部输入区去「跟随原生」并保留草稿锁态。',
    preset: {
      activeThreadId: 'th-auriga-stage',
      sidebarOpen: false,
      stageOpen: false,
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '03-中央对话与门禁/B-远端审批门禁.html',
    title: 'B · 远端审批门禁（Approval）',
    width: 780,
    height: 740,
    soloRegion: 'chat',
    theme: 'daylight',
    description: '单列聚焦高危命令审批门禁卡、命令预览与四项审批裁决操作及底部审批锁定提示。',
    preset: {
      activeThreadId: 'th-remote-approval',
      sidebarOpen: false,
      stageOpen: false,
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '03-中央对话与门禁/C-流式运行与排队.html',
    title: 'C · 流式运行与宿主排队',
    width: 780,
    height: 740,
    soloRegion: 'chat',
    theme: 'daylight',
    description: '单列聚焦活跃运行回合：长静默软提示、已取消排队消息、运行中命令条、宿主排队栈与停止入口。',
    preset: {
      activeThreadId: 'th-erc-gate',
      sidebarOpen: false,
      stageOpen: false,
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '03-中央对话与门禁/D-归档只读对话.html',
    title: 'D · 归档只读对话',
    width: 780,
    height: 740,
    soloRegion: 'chat',
    theme: 'daylight',
    description: '单列聚焦已归档只读快照与底部只读保护栏（「取消归档」入口）。',
    preset: {
      railMode: 'archived',
      activeThreadId: 'th-arch-1',
      sidebarOpen: false,
      stageOpen: false,
      scrollTimelineToBottom: true,
    },
  },

  // =========================================================================
  // 04 · 右侧协作面板（单列聚焦：340px Stage + 48px 右轨 = 388×740；宽幅 Diff = 860×740）
  // =========================================================================
  {
    id: '04-右侧协作面板/A-工作区文件树.html',
    title: 'A · 工作区文件树',
    width: 388,
    height: 740,
    soloRegion: 'stage',
    theme: 'daylight',
    description: '单列聚焦右侧文件树与右轨：与左侧目录栏视觉协调、统一文件名大小与字重（仅以颜色区分）、已删文件采用灰调中划线样式。',
    preset: {
      sidebarOpen: false,
      stageOpen: true,
      stageSection: 'files',
    },
  },
  {
    id: '04-右侧协作面板/B-任务计划清单.html',
    title: 'B · 任务计划清单（Plan）',
    width: 388,
    height: 740,
    soloRegion: 'stage',
    theme: 'daylight',
    description: '单列聚焦只读任务清单：核对会话进度条、已完成/进行中/待办步骤视觉层次。',
    preset: {
      sidebarOpen: false,
      stageOpen: true,
      stageSection: 'plan',
    },
  },
  {
    id: '04-右侧协作面板/C-子智能体协作树.html',
    title: 'C · 子智能体协作树（Subagents）',
    width: 388,
    height: 740,
    soloRegion: 'stage',
    theme: 'daylight',
    description: '单列聚焦主会话下 4 个子代理（coder / bob / reviewer / auditor）：顶部含状态筛选，去掉不可靠轮次显示。',
    preset: {
      sidebarOpen: false,
      stageOpen: true,
      stageSection: 'subagents',
    },
  },
  {
    id: '04-右侧协作面板/D-原始协议JSON.html',
    title: 'D · 原始协议事件（Raw JSON）',
    width: 388,
    height: 740,
    soloRegion: 'stage',
    theme: 'daylight',
    description: '单列聚焦原始协议 JSON 面板：顶栏标题统一、字体对齐对话区、去除 key 加粗、低饱和现代 JSON 语法高亮。',
    preset: {
      sidebarOpen: false,
      stageOpen: true,
      stageSection: 'raw',
      rawEventId: 'ev-a1',
    },
  },
  {
    id: '04-右侧协作面板/E-双栏Diff代码审阅.html',
    title: 'E · 双栏 Diff 代码审阅（变更滚轮标尺）',
    width: 860,
    height: 740,
    soloRegion: 'stage',
    theme: 'daylight',
    description: '聚焦宽幅双栏 Diff 审阅视图：精简顶栏与零冗余底栏、底层单列 A/M/D 状态轨（不可点击）+ 上层半透明覆盖式滚轮交互定位。',
    preset: {
      sidebarOpen: false,
      stageOpen: true,
      openStageFile: {
        path: 'clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx',
        mode: 'split',
      },
    },
  },

  // =========================================================================
  // 05 · 弹窗与设置中心（纯净独立弹窗本体，移除背后无关工作台遮罩干扰）
  // =========================================================================
  {
    id: '05-弹窗与设置中心/A-新建会话弹窗.html',
    title: 'A · 新建会话弹窗',
    width: 560,
    height: 640,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净弹窗聚焦：完整展示新建会话表单；目标节点仅展示在线节点且去驱动数，历史目录浮层不遮挡提示，模型与权限彻底去除「跟随原生」。',
    preset: {
      modal: 'new-session',
      openNodeMenu: false,
    },
  },
  {
    id: '05-弹窗与设置中心/B-目录浏览弹窗.html',
    title: 'B · 目录浏览弹窗',
    width: 660,
    height: 520,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净弹窗聚焦：精简「返回」与「选择目录」标题，「最近工作区」路径去重并按父级消歧。',
    preset: {
      modal: 'new-session',
      openDirBrowser: true,
    },
  },
  {
    id: '05-弹窗与设置中心/B2-导入外部会话弹窗.html',
    title: 'B2 · 导入外部会话弹窗',
    width: 620,
    height: 556,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净弹窗聚焦（方案 A）：目录菜单「导入会话」入口打开的列表弹窗，每行提供「导入」按钮，一键导入后直接进入常规对话。',
    preset: {
      modal: 'import-external',
    },
  },
  {
    id: '05-弹窗与设置中心/C-全局命令中心.html',
    title: 'C · 全局命令中心（Ctrl+K）',
    width: 600,
    height: 520,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净弹窗聚焦：全局搜索框、快捷动作分组与跨节点会话跳转列表。',
    preset: {
      modal: 'cmd',
    },
  },
  {
    id: '05-弹窗与设置中心/D-设置中心-节点连接.html',
    title: 'D · 设置中心 · 节点连接',
    width: 920,
    height: 660,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净设置中心聚焦（极简合并版）：上方添加远程节点，下方合并节点列表且本机置顶第 1 项；仅保留新增、改名、重连、移除四项核心能力。',
    preset: {
      modal: 'settings',
      settingsTab: 'nodes',
    },
  },
  {
    id: '05-弹窗与设置中心/E-设置中心-驱动管理.html',
    title: 'E · 设置中心 · 驱动管理',
    width: 920,
    height: 660,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净设置中心聚焦：已更名为「驱动管理」，去除多余节点名、冗余内置徽章与冗长副标题。',
    preset: {
      modal: 'settings',
      settingsTab: 'harnesses',
    },
  },
  {
    id: '05-弹窗与设置中心/F-驱动管理-详情配置.html',
    title: 'F · 驱动管理 · 配置详情',
    width: 920,
    height: 660,
    soloRegion: 'modal',
    theme: 'daylight',
    description: '纯净详情页聚焦：移除多余「驱动配置」灰头与「驱动能力」区块；内置驱动仅保留路径与默认权限。',
    preset: {
      modal: 'settings',
      settingsTab: 'harnesses',
      harnessEditId: 'codex',
    },
  },

  // =========================================================================
  // 06 · 整页总装与断点（各模块组合后的完整五栏总览、三主题对照与响应式断点）
  // =========================================================================
  {
    id: '06-整页总装与断点/A-整页Daylight-1440.html',
    title: 'A · 整页总装 · Daylight（1440×900）',
    width: 1440,
    height: 900,
    theme: 'daylight',
    description: '完整五栏桌面总装（浅色）：验证左轨、目录树、主对话、文件树、右轨与品牌盾整体协同。',
    preset: {
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '06-整页总装与断点/B-整页Slate-1440.html',
    title: 'B · 整页总装 · Slate（1440×900）',
    width: 1440,
    height: 900,
    theme: 'slate',
    description: '完整五栏桌面总装（深海蓝灰）：校验三层语义变量、双色图标与文件树暗色分层对比度。',
    preset: {
      theme: 'slate',
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '06-整页总装与断点/C-整页Obsidian-1440.html',
    title: 'C · 整页总装 · Obsidian（1440×900）',
    width: 1440,
    height: 900,
    theme: 'obsidian',
    description: '完整五栏桌面总装（深空黑）：校验低眩光暗色层级、双色图标与状态点呼吸光晕。',
    preset: {
      theme: 'obsidian',
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '06-整页总装与断点/D-中屏折叠右栏-1024.html',
    title: 'D · 中屏 1024×768（折叠右栏）',
    width: 1024,
    height: 768,
    theme: 'daylight',
    description: '809–1139px 中屏断点：右栏自动折叠，顶栏底线与 Windows 窗口控制按钮无缝衔接。',
    preset: {
      stageOpen: false,
      sidebarOpen: true,
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '06-整页总装与断点/E-窄屏纯对话-640.html',
    title: 'E · 窄屏 640×800（双侧栏收起）',
    width: 640,
    height: 800,
    theme: 'daylight',
    description: '小于 809px 窄屏断点：左右侧栏自动收起，最大化中央对话与输入区空间。',
    preset: {
      sidebarOpen: false,
      stageOpen: false,
      scrollTimelineToBottom: true,
    },
  },
  {
    id: '06-整页总装与断点/F-超窄屏侧栏抽屉-390.html',
    title: 'F · 超窄屏 390×844（左侧抽屉展开）',
    width: 390,
    height: 844,
    theme: 'daylight',
    description: '超窄窗口断点：展开左侧会话抽屉与遮罩，核对四边安全区与窄屏触控排版。',
    preset: {
      sidebarOpen: true,
      stageOpen: false,
      scrollTimelineToBottom: true,
    },
  },
];

/** 转义 HTML 属性/文本，避免破坏 <title> 与 <meta> 标签。 */
function escapeAttr(text) {
  return String(text)
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');
}

/** 序列化内联脚本 JSON，避免意外闭合 </script>。 */
function safeInlineJson(value) {
  return JSON.stringify(value)
    .replaceAll('<', '\\u003c')
    .replaceAll('\u2028', '\\u2028')
    .replaceAll('\u2029', '\\u2029');
}

/** 生成注入在原件 boot 之后的预设初始化脚本。 */
function buildPresetBootScript(preset) {
  const payload = safeInlineJson(preset || {});
  return `
    // [html-canvas] 场景预设初始化（保持完整交互能力，仅在首帧应用一次）
    (function applyCanvasPreset(preset) {
      if (!preset || typeof preset !== 'object') return;
      const origFocus = HTMLElement.prototype.focus;
      // 防止多张画布 iframe 同步挂载时弹窗或抽屉抢夺主画布键盘焦点
      HTMLElement.prototype.focus = function () {};
      try {
        if (preset.theme) {
          const normalized = normalizeThemeId(preset.theme);
          state.theme = normalized;
          document.documentElement.setAttribute('data-theme', normalized);
        }
        if (preset.railMode) {
          state.railMode = preset.railMode;
          if (preset.railMode === 'tree' || preset.railMode === 'chats') {
            state.lastWorkRailMode = preset.railMode;
          }
        }
        if (preset.activeThreadId) {
          state.activeThreadId = preset.activeThreadId;
        }
        if (preset.externalPreview) {
          const t = activeThread();
          if (t) t.externalPreview = true;
        }
        if (typeof preset.sidebarOpen === 'boolean') {
          state.sidebarOpen = preset.sidebarOpen;
        }
        if (typeof preset.stageOpen === 'boolean') {
          state.stageOpen = preset.stageOpen;
        }
        if (preset.stageSection) {
          state.stageSection = preset.stageSection;
        }
        if (preset.rawEventId) {
          state.rawEventId = preset.rawEventId;
        }

        if (preset.openStageFile && preset.openStageFile.path) {
          renderAll();
          openFileInStage(
            preset.openStageFile.path,
            preset.openStageFile.range || null,
            preset.openStageFile.mode || 'split'
          );
        } else {
          renderAll();
        }

        if (preset.modal === 'new-session') {
          const presetNodeId = state.nodeScope !== 'all' ? state.nodeScope : 'local-mac';
          const first = state.threads.find(x => x.nodeId === presetNodeId);
          state.newSessionPreset = {
            nodeId: presetNodeId,
            directory: first ? first.directory : '~/projects/Auriga',
          };
          initNewSessionForm();
          state.activeModal = 'new-session';
          if (preset.openNodeMenu && state.nsForm) {
            state.nsForm.openMenu = 'node';
          }
          renderModal();
          if (preset.openDirBrowser) {
            document.querySelector('[data-ns-browse]')?.click();
          }
        } else if (preset.modal === 'cmd') {
          openCommandPalette();
        } else if (preset.modal === 'import-external') {
          state.activeModal = 'import-external';
          renderModal();
        } else if (preset.modal === 'settings') {
          openSettingsModal(preset.settingsTab || 'general');
          if (preset.harnessEditId) {
            const localNode = state.nodes.find(n => n.kind === 'local');
            const item = state.settings.harnesses.find(h => h.id === preset.harnessEditId);
            if (localNode && item) {
              state.settings.harnessView = {
                mode: 'edit',
                id: item.id,
                nodeId: localNode.id,
                displayName: item.displayName,
                program: item.customProgram || '',
                argsText: item.customArgs || '',
                defaultPermissionMode: item.permissionsByNode?.[localNode.id] || null,
                error: null,
              };
              renderModal();
            }
          }
        }

        if (preset.scrollTimelineToBottom) {
          const scrollToBottom = () => {
            const scroller = document.getElementById('timeline-scroll');
            if (scroller) scroller.scrollTop = scroller.scrollHeight;
          };
          scrollToBottom();
          requestAnimationFrame(scrollToBottom);
        }
      } finally {
        HTMLElement.prototype.focus = origFocus;
      }
    })(${payload});`;
}

/** 基于源 HTML 构建单张画布帧 HTML（含单区域聚焦切片属性 data-solo）。 */
function renderFrameHtml(sourceHtml, frame) {
  let html = sourceHtml;
  const eol = html.includes('\r\n') ? '\r\n' : '\n';

  // 1. 同步 <html data-theme="..." [data-solo="..."]>，零闪烁
  if (frame.theme) {
    const themeRe = /(<html\b[^>]*\bdata-theme=")[^"]*(")/i;
    if (!themeRe.test(html)) {
      throw new Error('源原型缺少 <html data-theme="..."> 属性，无法安全注入主题。');
    }
    html = html.replace(themeRe, `$1${escapeAttr(frame.theme)}$2`);
  }
  if (frame.soloRegion) {
    html = html.replace(/<html\b/i, `<html data-solo="${escapeAttr(frame.soloRegion)}"`);
  }

  // 2. 替换 <title> 并在 <style> 之前插入 html-canvas 元数据
  const titleRe = /<title>[\s\S]*?<\/title>/i;
  if (!titleRe.test(html)) {
    throw new Error('源原型缺少 <title> 标签，无法注入画布元数据。');
  }
  const metaLines = [
    `<title>${escapeAttr(frame.title)}</title>`,
    `  <meta name="canvas-width" content="${frame.width}" />`,
    `  <meta name="canvas-height" content="${frame.height}" />`,
  ];
  if (frame.parent) {
    metaLines.push(`  <meta name="canvas-parent" content="${escapeAttr(frame.parent)}" />`);
  }
  if (frame.description) {
    metaLines.push(`  <meta name="canvas-description" content="${escapeAttr(frame.description)}" />`);
  }
  html = html.replace(titleRe, metaLines.join(eol));

  // 3. 在 </style> 前注入迭代与切片样式层
  if (!html.includes(STYLE_END_ANCHOR)) {
    throw new Error('未在源原型中找到 </style> 锚点，无法注入样式层。');
  }
  html = html.replace(STYLE_END_ANCHOR, () => `${V2_EXTRA_CSS.replaceAll('\n', eol)}${eol}${STYLE_END_ANCHOR}`);

  // 4. 在 boot renderAll() 位置注入迭代脚本与预设钩子
  const normalizedAnchor = html.includes('\r\n')
    ? BOOT_ANCHOR.replaceAll('\n', '\r\n')
    : BOOT_ANCHOR;
  if (!html.includes(normalizedAnchor)) {
    throw new Error('未在源原型末尾找到预期的 renderAll() 启动锚点，请检查 auriga_agent.html。');
  }
  const patchPart = `${V2_RUNTIME_SCRIPT.replaceAll('\n', eol)}${eol}`;
  const presetPart = buildPresetBootScript(frame.preset).replaceAll('\n', eol);
  const injected = `${patchPart}    renderAll();${presetPart}${eol}  </script>`;
  html = html.replace(normalizedAnchor, () => injected);

  return html;
}

/** 清理输出目录下不再位于清单中的旧 .html 文件。 */
async function removeStaleFrames(outDir, expectedIds) {
  const removed = [];
  async function walk(dir) {
    let entries;
    try {
      entries = await readdir(dir, { withFileTypes: true });
    } catch (err) {
      if (err.code === 'ENOENT') return;
      throw err;
    }
    for (const entry of entries) {
      if (entry.name.startsWith('.')) continue;
      const fullPath = join(dir, entry.name);
      if (entry.isDirectory()) {
        await walk(fullPath);
        const remain = await readdir(fullPath);
        if (remain.length === 0) await rm(fullPath, { recursive: true, force: true });
      } else if (entry.isFile() && /\.html?$/i.test(entry.name)) {
        const rel = relative(outDir, fullPath).replaceAll('\\', '/');
        if (!expectedIds.has(rel)) {
          await rm(fullPath, { force: true });
          removed.push(rel);
        }
      }
    }
  }
  await walk(outDir);
  return removed;
}

function parseArgs(argv) {
  const opts = {
    source: DEFAULT_SOURCE,
    outDir: DEFAULT_OUT_DIR,
    clean: true,
    resetFeedback: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--source') opts.source = resolve(argv[++i]);
    else if (arg === '--out') opts.outDir = resolve(argv[++i]);
    else if (arg === '--no-clean') opts.clean = false;
    else if (arg === '--reset-feedback') opts.resetFeedback = true;
    else if (arg === '--help' || arg === '-h') {
      console.log('用法: node docs/prototypes/generate-canvas.mjs [--source <html路径>] [--out <画布目录>] [--no-clean] [--reset-feedback]');
      process.exit(0);
    } else {
      throw new Error(`未知参数: ${arg}`);
    }
  }
  return opts;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const sourceHtml = await readFile(opts.source, 'utf8');
  await mkdir(opts.outDir, { recursive: true });

  if (opts.resetFeedback) {
    await rm(join(opts.outDir, '.html-canvas'), { recursive: true, force: true });
    console.log('已清理旧的画布批注与采纳状态 (.html-canvas/)');
  }

  const expectedIds = new Set([
    ...RAIL_SHOWCASE_CARDS.map(c => c.id),
    ...FRAMES.map(f => f.id),
  ]);
  const removed = opts.clean && opts.outDir === DEFAULT_OUT_DIR ? await removeStaleFrames(opts.outDir, expectedIds) : [];

  let totalBytes = 0;
  for (const card of RAIL_SHOWCASE_CARDS) {
    const outPath = join(opts.outDir, ...card.id.split('/'));
    await mkdir(dirname(outPath), { recursive: true });
    const content = card.html();
    await writeFile(outPath, content, 'utf8');
    totalBytes += Buffer.byteLength(content, 'utf8');
  }
  for (const frame of FRAMES) {
    const outPath = join(opts.outDir, ...frame.id.split('/'));
    await mkdir(dirname(outPath), { recursive: true });
    const content = renderFrameHtml(sourceHtml, frame);
    await writeFile(outPath, content, 'utf8');
    totalBytes += Buffer.byteLength(content, 'utf8');
  }

  const totalMiB = (totalBytes / (1024 * 1024)).toFixed(2);
  console.log(`已生成 ${RAIL_SHOWCASE_CARDS.length + FRAMES.length} 张模块化画布帧（6 大分组）到 ${opts.outDir}（总计 ${totalMiB} MiB）`);
  if (removed.length > 0) {
    console.log(`已清理 ${removed.length} 个旧帧`);
  }
}

main().catch(err => {
  console.error('生成 html-canvas 画布失败:', err.message);
  process.exitCode = 1;
});
