/**
 * html-canvas 迭代与模块化切片补丁层。
 *
 * 包含已定稿的全部评审改版：
 * 1. 品牌图标：方案 B 官方三角曜石盾（auriga-icon-obsidian.svg 路径，无方形外框，适配三主题）。
 * 2. 双轨图标：方案 B 轻双色线面 Duotone（左 5 + 右 3，1.75px 描边 + 柔色内底，左右 48px 0px 对齐，去分割线，左下角快捷切换主题）。
 * 3. 全局交互与视觉精简：文件树着色与变更概览、状态点凸显去文案标签、去掉全部/空闲数字、去跟随原生、去顶栏续聊提示、
 *    双栏 Diff 右侧变更滚轮标尺、原始 JSON 统一标题、新建会话仅在线节点与目录去重、节点连接对齐现行 Vue 配对流、驱动管理精简。
 * 4. 单区域聚焦切片模式（data-solo="sidebar | chat | stage | modal"）：用于按列/模块独立对比，同时保持 100% 真实交互。
 */

export const V2_EXTRA_CSS = `
    /* =========================================================================
       [html-canvas] 评审定稿迭代样式层（方案 B 三角盾 + 方案 B Duotone 双轨）
       ========================================================================= */
    :root {
      --rail-w: 48px;
      --right-rail-w: 48px;
      --win-ctrl-w: 102px;
      --win-stage-pad-r: 62px;
      --win-rail-top: 54px;
      --win-rail-pad-top: 65px;
      --mac-rail-pad-top: 10px;
    }
    :root[data-platform="tauri-macos"] {
      --win-ctrl-w: 0px;
      --win-stage-pad-r: 0px;
      --win-rail-top: 0px;
      --win-rail-pad-top: 65px;
    }
    :root[data-platform="tauri-linux"] {
      --win-ctrl-w: 0px;
      --win-stage-pad-r: 0px;
      --win-rail-top: 0px;
      --win-rail-pad-top: 65px;
    }
    .st-badge[hidden] {
      display: none !important;
    }

    /* 品牌图标：方案 B 官方三角曜石盾（无方形外框） */
    .brand-anchor,
    [data-theme="daylight"] .brand-anchor,
    [data-theme="slate"] .brand-anchor,
    [data-theme="obsidian"] .brand-anchor {
      width: 34px;
      height: 34px;
      border-radius: 8px;
      background: transparent !important;
      border: none !important;
      box-shadow: none !important;
      color: #f6f6fb;
    }
    .brand-anchor:hover {
      background: var(--bg-surface-hover) !important;
      box-shadow: none !important;
      transform: none;
    }
    .brand-anchor svg {
      width: 32px !important;
      height: 32px !important;
      shape-rendering: geometricPrecision;
    }

    /* 左右双轨对称对齐（去分割线 + 方案 B 柔和双色胶囊激活态） */
    .zone-rail {
      padding: var(--mac-rail-pad-top) 0 12px;
      gap: 21px;
    }
    .zone-rail .rail-divider,
    .zone-rail .rail-sub-divider {
      display: none !important;
    }
    .zone-rail .rail-group {
      gap: 5px;
    }
    .zone-right-rail {
      width: var(--right-rail-w);
      padding: var(--win-rail-pad-top) 0 12px;
      gap: 5px;
    }
    .zone-right-rail > [role="tablist"] {
      gap: 5px !important;
    }
    .zone-rail .rail-btn,
    .zone-right-rail .rail-btn {
      width: 34px;
      height: 34px;
      border-radius: 9px;
    }
    .zone-rail .rail-btn.active::before,
    .zone-right-rail .rail-btn.active::before {
      display: none !important;
    }
    .zone-rail .rail-btn.active,
    .zone-right-rail .rail-btn.active {
      background: var(--accent-soft);
      color: var(--accent-text);
    }
    .zone-rail .rail-btn svg,
    .zone-right-rail .rail-btn svg {
      width: 18px;
      height: 18px;
    }

    /* 中屏/收起右侧栏时顶部窗口控制栏与右轨无缝协调 */
    .win-controls-dock {
      height: 44px;
      align-items: center;
      padding-right: 4px;
    }
    .win-controls-dock .win-controls {
      height: 32px;
      gap: 2px;
      align-items: center;
    }
    .win-controls-dock .win-btn {
      width: 32px;
      height: 30px;
      border-radius: 6px;
    }
    :root[data-platform="tauri-windows"] .shell.is-stage-closed .zone-right-rail::after {
      content: "";
      position: absolute;
      top: 0;
      left: 0;
      right: 0;
      height: var(--v2-chat-header-h, 54px);
      background: var(--bg-canvas);
      border-bottom: 1px solid var(--border-hairline);
      pointer-events: none;
      z-index: 0;
    }
    :root[data-platform="tauri-windows"] .shell.is-stage-closed .zone-right-rail::before {
      top: var(--v2-chat-header-h, 54px);
    }
    :root[data-platform="tauri-windows"] .zone-chat.stage-collapsed .chat-header {
      padding-right: calc(14px + var(--win-stage-pad-r));
    }

    /* 左侧会话栏：凸显状态点 + 隐藏文字状态胶囊 */
    .tree-status-tag {
      display: none !important;
    }
    .tree-leaf-dot-slot {
      width: 12px;
      min-width: 12px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex-shrink: 0;
    }
    .v2-dot {
      display: inline-block;
      border-radius: 999px;
      flex-shrink: 0;
    }
    .v2-dot.is-approval {
      width: 8px;
      height: 8px;
      background: var(--amber);
      box-shadow: 0 0 0 3px var(--amber-soft);
      animation: v2PulseAmber 2.2s ease-in-out infinite;
    }
    .v2-dot.is-question {
      width: 8px;
      height: 8px;
      background: var(--accent);
      box-shadow: 0 0 0 3px var(--accent-soft);
      animation: v2PulseAccent 2.2s ease-in-out infinite;
    }
    .v2-dot.is-running {
      width: 8px;
      height: 8px;
      background: var(--emerald);
      box-shadow: 0 0 0 3px var(--emerald-soft);
      animation: v2PulseGreen 1.6s ease-in-out infinite;
    }
    .v2-dot.is-idle {
      width: 6px;
      height: 6px;
      background: var(--text-muted);
      opacity: 0.38;
    }
    .tree-leaf-r1 .pin-indicator {
      flex-shrink: 0;
      margin-left: 4px;
    }

    /* 目录树 / 归档分支：吃满整行可用宽度，统一右边界仅在真正超行时截断 */
    #zone-sidebar .tree-leaf-r2 {
      width: 100%;
    }
    #zone-sidebar .tree-leaf-branch {
      flex: 1 1 auto;
      max-width: 100%;
      min-width: 0;
    }
    #zone-sidebar .archive-leaf .tree-leaf-r2 {
      gap: 6px;
    }
    #zone-sidebar .archive-leaf .archive-date {
      margin-left: auto;
      flex-shrink: 0;
    }
    .v2-dot.is-offline {
      width: 7px;
      height: 7px;
      background: var(--rose);
      opacity: 0.65;
    }
    @keyframes v2PulseAmber {
      0%, 100% { box-shadow: 0 0 0 2.5px var(--amber-soft); }
      50% { box-shadow: 0 0 0 5px var(--amber-soft); }
    }
    @keyframes v2PulseAccent {
      0%, 100% { box-shadow: 0 0 0 2.5px var(--accent-soft); }
      50% { box-shadow: 0 0 0 5px var(--accent-soft); }
    }
    @keyframes v2PulseGreen {
      0%, 100% { box-shadow: 0 0 0 2.5px var(--emerald-soft); }
      50% { box-shadow: 0 0 0 5px var(--emerald-soft); }
    }

    /* 移除顶栏无意义续聊提示 */
    .chat-resume-hint {
      display: none !important;
    }

    /* 右侧「文件」树：目录名、文件名统一为 13px（目录 560 与左侧目录严格一致，文件名保留 400 常规字重、语义色与灰调中划线样式） */
    .ft-dir-row {
      height: 29px !important;
      padding: 0 7px !important;
      gap: 5.5px !important;
    }
    .ft-dir-row .ft-chevron {
      display: none !important;
    }
    .ft-dir-row .ft-dir-icon {
      color: var(--text-secondary) !important;
      opacity: 0.85;
    }
    .ft-dir-row .ft-dir-name {
      font-family: var(--font-sans) !important;
      font-size: 13px !important;
      font-weight: 560 !important;
      line-height: 1.4;
      color: var(--text-secondary);
    }
    .ft-dir-row.has-changes .ft-dir-name {
      color: var(--text-primary);
    }
    .ft-children {
      margin-left: 13px !important;
      padding-left: 8px !important;
      border-left: 1px solid var(--border-hairline) !important;
      gap: 1px !important;
    }
    .ft-file-row {
      position: relative;
      height: 29px !important;
      padding: 0 7px !important;
      border-radius: 6px;
      margin: 0.5px 0;
      background: transparent !important;
    }
    .ft-file-row:hover {
      background: var(--bg-surface-hover) !important;
    }
    .ft-file-row .ft-file-main {
      gap: 6px;
    }
    .ft-file-row .ft-file-icon svg,
    .ft-dir-row .ft-dir-icon svg {
      width: 13.5px;
      height: 13.5px;
    }
    .ft-file-row .ft-file-name {
      font-family: var(--font-sans) !important;
      font-size: 13px !important;
      font-weight: 400 !important;
      font-style: normal !important;
      line-height: 1.4;
      text-decoration: none !important;
      opacity: 1 !important;
      color: var(--text-secondary);
    }
    .ft-file-row .ft-file-tail {
      font-size: 11.5px !important;
    }
    .ft-file-row.v2-change-added .ft-file-name {
      color: #15803d !important;
    }
    .ft-file-row.v2-change-modified .ft-file-name {
      color: #a16207 !important;
    }
    .ft-file-row.v2-change-deleted .ft-file-name {
      color: var(--text-muted) !important;
      opacity: 0.78 !important;
      text-decoration: line-through !important;
      text-decoration-color: var(--text-muted) !important;
      text-decoration-thickness: 1px;
    }
    .ft-file-row.v2-change-deleted .ft-file-icon {
      color: var(--text-muted) !important;
      opacity: 0.72;
    }
    [data-theme="slate"] .ft-file-row.v2-change-added .ft-file-name,
    [data-theme="obsidian"] .ft-file-row.v2-change-added .ft-file-name {
      color: #34d399 !important;
    }
    [data-theme="slate"] .ft-file-row.v2-change-modified .ft-file-name,
    [data-theme="obsidian"] .ft-file-row.v2-change-modified .ft-file-name {
      color: #fbbf24 !important;
    }
    .ft-file-icon.v2-ext-ts { color: #2563eb !important; }
    .ft-file-icon.v2-ext-css { color: #7c3aed !important; }
    .ft-file-icon.v2-ext-rs { color: #c2410c !important; }
    .ft-file-icon.v2-ext-py { color: #059669 !important; }
    .ft-file-icon.v2-ext-doc { color: #64748b !important; }
    .ft-file-icon.v2-ext-img { color: #db2777 !important; }

    /* 右侧「子代理」状态筛选栏与代理名称卡片层级 */
    .v2-sub-filter-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 0 2px;
    }
    .v2-sub-filter-bar .stage-filter-tabs {
      display: inline-flex;
      align-items: center;
      gap: 2px;
    }
    .v2-sub-count {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 15px;
      height: 15px;
      padding: 0 4px;
      margin-left: 4px;
      border-radius: 999px;
      background: var(--emerald-soft);
      color: var(--emerald);
      font-family: var(--font-mono);
      font-size: 10px;
      font-weight: 700;
    }
    .v2-sub-name-row {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }
    .v2-sub-agent-name {
      font-family: var(--font-sans);
      font-size: 13px;
      font-weight: 560;
      color: var(--text-primary);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .stage-sub-detail-title {
      font-family: var(--font-sans) !important;
      font-size: 13px !important;
      font-weight: 560 !important;
      color: var(--text-primary);
    }
    .v2-sub-state-pill {
      font-size: 10px;
      font-weight: 600;
      padding: 1px 6px;
      border-radius: 999px;
      flex-shrink: 0;
    }
    .v2-sub-state-pill.is-running {
      background: var(--emerald-soft);
      color: var(--emerald);
    }
    .v2-sub-state-pill.is-done {
      background: var(--bg-surface-subtle);
      color: var(--text-muted);
    }
    .v2-sub-state-pill.is-failed {
      background: var(--diff-del-bg);
      color: var(--rose);
    }
    .v2-sub-task-desc {
      font-size: 13px;
      line-height: 1.5;
      color: var(--text-secondary);
      margin-top: 2px;
    }
    .task-step-text,
    .task-explanation {
      font-size: 13px !important;
    }

    /* 右侧「原始 JSON」：字体与对话区正文统一，去除 key 加粗，采用低饱和现代 JSON 语法高亮 */
    .v2-raw-pre {
      margin: 0;
      font-family: var(--font-sans) !important;
      font-size: 12.5px;
      font-weight: 400;
      line-height: 1.65;
      font-variant-numeric: tabular-nums;
      color: var(--text-primary);
      white-space: pre-wrap;
      word-break: break-word;
    }
    .v2-jk { color: #4c46b8; font-weight: 400 !important; }
    .v2-js { color: #256d5b; font-weight: 400 !important; }
    .v2-jn { color: #9c5a14; font-weight: 400 !important; }
    .v2-jb { color: #7c3aed; font-weight: 400 !important; }
    .v2-jl { color: var(--text-muted); font-weight: 400 !important; }
    .v2-jp { color: var(--text-muted); opacity: 0.60; font-weight: 400 !important; }
    [data-theme="slate"] .v2-jk,
    [data-theme="obsidian"] .v2-jk { color: #a5b4fc; }
    [data-theme="slate"] .v2-js,
    [data-theme="obsidian"] .v2-js { color: #7dd3a8; }
    [data-theme="slate"] .v2-jn,
    [data-theme="obsidian"] .v2-jn { color: #f5c27a; }
    [data-theme="slate"] .v2-jb,
    [data-theme="obsidian"] .v2-jb { color: #c4b5fd; }

    /* 双栏 Diff 顶栏与底栏精简：聚焦代码本体，仅在主动选行时按需浮现底栏 */
    .file-stage-topbar .file-copy-path-btn,
    .file-stage-topbar .diff-stat-meter,
    .file-stage-topbar [data-action="toggle-diff-context"],
    .file-stage-topbar [data-action="toggle-file-wrap"],
    .file-stage-topbar [data-action="toggle-file-search"] {
      display: none !important;
    }
    .code-stage-footer:not(.has-selection) {
      display: none !important;
    }
    [data-theme="slate"] .ft-file-icon.v2-ext-ts,
    [data-theme="obsidian"] .ft-file-icon.v2-ext-ts { color: #60a5fa !important; }
    [data-theme="slate"] .ft-file-icon.v2-ext-css,
    [data-theme="obsidian"] .ft-file-icon.v2-ext-css { color: #c084fc !important; }
    [data-theme="slate"] .ft-file-icon.v2-ext-rs,
    [data-theme="obsidian"] .ft-file-icon.v2-ext-rs { color: #fb923c !important; }
    [data-theme="slate"] .ft-file-icon.v2-ext-py,
    [data-theme="obsidian"] .ft-file-icon.v2-ext-py { color: #34d399 !important; }
    [data-theme="slate"] .ft-file-icon.v2-ext-doc,
    [data-theme="obsidian"] .ft-file-icon.v2-ext-doc { color: #94a3b8 !important; }
    [data-theme="slate"] .ft-file-icon.v2-ext-img,
    [data-theme="obsidian"] .ft-file-icon.v2-ext-img { color: #f472b6 !important; }

    /* 双栏 Diff 右侧：底层单列 A/M/D 纯视觉状态轨（不可点击）+ 上层覆盖式滚轮交互层 */
    .v2-diff-body {
      flex: 1;
      min-height: 0;
      min-width: 0;
      display: flex;
      position: relative;
      overflow: hidden;
    }
    .v2-diff-body > .code-scroll {
      flex: 1;
      min-width: 0;
      min-height: 0;
      scrollbar-width: none;
    }
    .v2-diff-body > .code-scroll::-webkit-scrollbar {
      display: none;
    }
    .v2-diff-ruler {
      width: 16px;
      flex-shrink: 0;
      position: relative;
      background: var(--bg-surface-subtle);
      border-left: 1px solid var(--border-subtle);
      user-select: none;
      touch-action: none;
    }
    .v2-ruler-track {
      position: absolute;
      inset: 6px 4px;
      z-index: 1;
      pointer-events: none;
    }
    .v2-ruler-mark {
      position: absolute;
      left: 0;
      right: 0;
      min-height: 4px;
      border-radius: 2px;
      opacity: 0.8;
      pointer-events: none;
    }
    .v2-ruler-mark.is-add { background: var(--emerald); }
    .v2-ruler-mark.is-mod { background: var(--amber); }
    .v2-ruler-mark.is-del { background: var(--rose); }
    .v2-ruler-overlay {
      position: absolute;
      inset: 0;
      z-index: 2;
      cursor: ns-resize;
      background: transparent;
      transition: background 120ms ease;
    }
    .v2-ruler-overlay:hover {
      background: rgba(100, 116, 139, 0.05);
    }
    .v2-ruler-overlay.is-dragging {
      cursor: grabbing;
      background: rgba(100, 116, 139, 0.08);
    }
    .v2-ruler-thumb {
      position: absolute;
      left: 2px;
      right: 2px;
      min-height: 28px;
      border-radius: 5px;
      background: rgba(100, 116, 139, 0.20);
      border: 1px solid rgba(100, 116, 139, 0.34);
      box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.28);
      backdrop-filter: blur(0.6px);
      pointer-events: none;
      transition: top 50ms linear, height 50ms linear, background 120ms ease, border-color 120ms ease;
    }
    .v2-ruler-overlay:hover .v2-ruler-thumb,
    .v2-ruler-overlay.is-dragging .v2-ruler-thumb {
      background: rgba(100, 116, 139, 0.32);
      border-color: rgba(100, 116, 139, 0.50);
    }
    [data-theme="slate"] .v2-ruler-thumb,
    [data-theme="obsidian"] .v2-ruler-thumb {
      background: rgba(148, 163, 184, 0.22);
      border-color: rgba(148, 163, 184, 0.38);
      box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14);
    }
    [data-theme="slate"] .v2-ruler-overlay:hover .v2-ruler-thumb,
    [data-theme="slate"] .v2-ruler-overlay.is-dragging .v2-ruler-thumb,
    [data-theme="obsidian"] .v2-ruler-overlay:hover .v2-ruler-thumb,
    [data-theme="obsidian"] .v2-ruler-overlay.is-dragging .v2-ruler-thumb {
      background: rgba(148, 163, 184, 0.36);
      border-color: rgba(148, 163, 184, 0.54);
    }

    /* 新建会话下拉浮层：高危权限同步强警示样式 */
    #ns-float-menu .pop-item.is-danger {
      margin-top: 3px;
      background: rgba(225, 29, 72, 0.07) !important;
      border: 1px solid rgba(225, 29, 72, 0.24) !important;
      color: #be123c !important;
      font-weight: 600;
    }
    #ns-float-menu .pop-item.is-danger:hover,
    #ns-float-menu .pop-item.is-danger.active {
      background: rgba(225, 29, 72, 0.13) !important;
      border-color: rgba(225, 29, 72, 0.48) !important;
      color: #9f1239 !important;
    }
    :root[data-theme="slate"] #ns-float-menu .pop-item.is-danger,
    :root[data-theme="obsidian"] #ns-float-menu .pop-item.is-danger {
      background: rgba(244, 63, 94, 0.12) !important;
      border-color: rgba(244, 63, 94, 0.34) !important;
      color: #fda4af !important;
    }
    :root[data-theme="slate"] #ns-float-menu .pop-item.is-danger:hover,
    :root[data-theme="obsidian"] #ns-float-menu .pop-item.is-danger:hover,
    :root[data-theme="slate"] #ns-float-menu .pop-item.is-danger.active,
    :root[data-theme="obsidian"] #ns-float-menu .pop-item.is-danger.active {
      background: rgba(244, 63, 94, 0.20) !important;
      border-color: rgba(244, 63, 94, 0.56) !important;
      color: #fecdd3 !important;
    }

    /* 统一右侧「原始 JSON」顶栏标题 */
    .v2-raw-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      height: 36px;
    }
    .v2-raw-head-left {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    /* 节点连接内联配对与轻量改名样式 */
    .v2-inline-rename {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }
    .v2-inline-rename .st-input {
      height: 28px;
      width: 170px;
      padding: 0 8px;
      font-size: 12.5px;
    }
    .v2-edit-icon-btn {
      width: 24px;
      height: 24px;
      border-radius: 6px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      color: var(--text-muted);
      transition: background 120ms ease, color 120ms ease;
    }
    .v2-edit-icon-btn:hover {
      background: var(--bg-surface-hover);
      color: var(--text-primary);
    }
    .v2-pair-input-row {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .v2-pair-input-row .st-input {
      flex: 1;
      min-width: 0;
    }
    .v2-fp-inline {
      font-size: 11px;
      color: var(--text-muted);
      font-family: var(--font-mono);
    }
    .v2-pair-modal-box {
      padding: 10px 12px;
      border-radius: var(--radius-sm);
      background: var(--bg-surface-subtle);
      border: 1px solid var(--border-subtle);
      display: flex;
      flex-direction: column;
      gap: 5px;
      font-size: 12px;
      color: var(--text-secondary);
    }
    .v2-pair-expires {
      font-size: 11.5px;
      color: var(--text-muted);
      margin-top: 2px;
    }
    .v2-demo-link {
      background: transparent;
      border: none;
      padding: 2px 6px;
      border-radius: 5px;
      font-size: 11.5px;
      font-weight: 500;
      color: var(--text-muted);
      cursor: pointer;
      transition: background 120ms ease, color 120ms ease;
    }
    .v2-demo-link:hover {
      background: var(--bg-surface-hover);
      color: var(--accent-text);
    }
    .v2-host-summary {
      padding: 10px 14px;
      font-size: 12px;
      color: var(--text-secondary);
      line-height: 1.5;
    }
    .v2-nd-sub {
      font-size: 12px;
      color: var(--text-secondary);
      margin-top: 2px;
    }
    .v2-nd-sub.is-warn {
      color: var(--amber);
    }

    /* =========================================================================
       [html-canvas] 单区域聚焦切片模式（按列/模块拆分，100% 像素专注目标区）
       ========================================================================= */
    :root[data-solo] {
      --rail-w: 48px !important;
      --right-rail-w: 48px !important;
      --win-ctrl-w: 0px !important;
      --win-stage-pad-r: 0px !important;
    }
    :root[data-solo] #win-controls-dock,
    :root[data-solo] #shell-drawer-mask,
    :root[data-solo] #sash-sidebar,
    :root[data-solo] #sash-stage {
      display: none !important;
    }

    /* 切片 A：左侧会话栏（左轨 48px + 会话侧栏铺满） */
    :root[data-solo="sidebar"] #zone-chat,
    :root[data-solo="sidebar"] #zone-stage,
    :root[data-solo="sidebar"] #zone-right-rail {
      display: none !important;
    }
    :root[data-solo="sidebar"] #zone-sidebar {
      display: flex !important;
      position: relative !important;
      inset: auto !important;
      width: auto !important;
      min-width: 0 !important;
      max-width: none !important;
      flex: 1 1 auto !important;
      border-right: none !important;
      box-shadow: none !important;
      transform: none !important;
      z-index: 1 !important;
    }

    /* 切片 B：中央对话与门禁（纯对话流 + 输入区铺满） */
    :root[data-solo="chat"] #zone-rail,
    :root[data-solo="chat"] #zone-sidebar,
    :root[data-solo="chat"] #zone-stage,
    :root[data-solo="chat"] #zone-right-rail {
      display: none !important;
    }
    :root[data-solo="chat"] #zone-chat {
      display: flex !important;
      flex: 1 1 auto !important;
      width: 100% !important;
      min-width: 0 !important;
    }
    :root[data-solo="chat"] .chat-header {
      padding-right: 14px !important;
    }

    /* 切片 C：右侧协作面板（协作舞台铺满 + 右轨 48px） */
    :root[data-solo="stage"] #zone-rail,
    :root[data-solo="stage"] #zone-sidebar,
    :root[data-solo="stage"] #zone-chat,
    :root[data-solo="stage"] .stage-compact-tabs,
    :root[data-solo="stage"] [data-action="close-stage"] {
      display: none !important;
    }
    :root[data-solo="stage"] #zone-stage {
      display: flex !important;
      position: relative !important;
      inset: auto !important;
      width: auto !important;
      min-width: 0 !important;
      max-width: none !important;
      flex: 1 1 auto !important;
      border-left: none !important;
      box-shadow: none !important;
      transform: none !important;
      z-index: 1 !important;
    }
    :root[data-solo="stage"] .stage-files-head,
    :root[data-solo="stage"] .file-stage-topbar {
      padding-right: 12px !important;
    }
    :root[data-solo="stage"] #zone-right-rail {
      display: flex !important;
      width: 48px !important;
      min-width: 48px !important;
      padding-top: 14px !important;
    }
    :root[data-solo="stage"] #zone-right-rail::before {
      top: 0 !important;
    }
    :root[data-solo="stage"] #zone-right-rail::after {
      display: none !important;
    }

    /* 切片 D：独立弹窗与设置中心（去除背后无关工作台遮罩，纯聚焦弹窗本体） */
    :root[data-solo="modal"] #app {
      display: none !important;
    }
    :root[data-solo="modal"] #modal-root {
      position: fixed;
      inset: 0;
      display: flex;
      background: var(--bg-rail);
    }
    :root[data-solo="modal"] #modal-root .modal-mask,
    :root[data-solo="modal"] #modal-root .st-backdrop {
      position: static !important;
      inset: auto !important;
      width: 100% !important;
      height: 100% !important;
      background: var(--bg-rail) !important;
      padding: 12px !important;
      display: flex !important;
      align-items: stretch !important;
      justify-content: center !important;
    }
    :root[data-solo="modal"] #modal-root .modal-card,
    :root[data-solo="modal"] #modal-root .st-shell,
    :root[data-solo="modal"] #modal-root .ns-db-modal {
      width: 100% !important;
      height: 100% !important;
      max-width: none !important;
      max-height: none !important;
      margin: 0 !important;
      box-shadow: 0 2px 12px rgba(15, 23, 42, 0.08), 0 0 0 1px var(--border-default) !important;
    }
    :root[data-solo="modal"] #cmd-results {
      max-height: none !important;
      flex: 1 1 auto !important;
    }

    /* =========================================================================
       [html-canvas] 左侧目录与归档定稿（方案 A2：二级项目直出 + 单行语义色节点胶囊）
       ========================================================================= */
    #zone-sidebar .tree-node-section {
      margin-top: 0 !important;
      gap: 0 !important;
    }
    #zone-sidebar .tree-node-head,
    #zone-sidebar .tree-node-section.is-disconnected {
      display: none !important;
    }
    #zone-sidebar .tree-node-dirs {
      gap: 4px !important;
    }
    #zone-sidebar .tree-dir-head {
      padding: 0 2px 0 0 !important;
    }
    #zone-sidebar .tree-dir-head .tree-row-main {
      gap: 3px !important;
    }
    #zone-sidebar .tree-dir-label {
      font-size: 13px !important;
    }
    #zone-sidebar .tree-leaf-title {
      font-size: 13px !important;
    }
    #zone-sidebar .tree-dir-children {
      margin: 2px 0 8px 11px !important;
      padding-left: 8px !important;
    }
    #zone-sidebar .tree-leaf.active::before {
      left: -9px !important;
    }

    /* 单行高辨识语义节点胶囊（本机浅灰 / 远端青蓝，附设备图标） */
    .v2-node-badge {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      height: 17px;
      padding: 0 4.5px;
      border-radius: 4.5px;
      font-size: 9.5px;
      font-weight: 600;
      letter-spacing: 0.01em;
      flex-shrink: 0;
      white-space: nowrap;
    }
    .v2-node-badge svg {
      width: 10px;
      height: 10px;
    }
    .v2-node-badge.is-local {
      background: var(--bg-surface-subtle);
      border: 1px solid var(--border-subtle);
      color: var(--text-muted);
    }
    .v2-node-badge.is-remote {
      background: rgba(14, 165, 233, 0.10);
      border: 1px solid rgba(14, 165, 233, 0.25);
      color: #0369a1;
    }
    :root[data-theme="slate"] .v2-node-badge.is-remote,
    :root[data-theme="obsidian"] .v2-node-badge.is-remote {
      background: rgba(56, 189, 248, 0.13);
      border-color: rgba(56, 189, 248, 0.28);
      color: #38bdf8;
    }

    /* 状态流第二行：节点胶囊与目录名清晰区分 */
    .v2-stream-loc {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-width: 0;
      flex: 1;
      overflow: hidden;
    }
    .v2-node-badge.v2-node-badge-sm {
      height: 16px;
      padding: 0 4.5px;
      border-radius: 4px;
      font-size: 9.5px;
      gap: 3px;
    }
    .v2-node-badge.v2-node-badge-sm svg {
      width: 10px;
      height: 10px;
    }
    .v2-stream-dir {
      font-size: 11px;
      color: var(--text-secondary);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      min-width: 0;
    }

    /* 归档目录「已清理」醒目语义微徽章 */
    .archive-wt-cleaned {
      display: inline-flex !important;
      align-items: center;
      gap: 3px;
      height: 16px;
      padding: 0 5px;
      margin-left: 5px !important;
      border-radius: 4px;
      background: var(--amber-soft);
      border: 1px solid var(--amber-border);
      color: var(--amber) !important;
      font-family: var(--font-sans, inherit);
      font-size: 9.5px !important;
      font-weight: 650;
      line-height: 1;
      flex-shrink: 0;
    }

    /* 输入区权限选择器：高危选项与高危激活态强警示样式 */
    .v2-danger-opt-main {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      flex: 1;
    }
    .v2-danger-pill {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      height: 16px;
      padding: 0 5px;
      border-radius: 4px;
      background: #e11d48;
      color: #ffffff;
      font-size: 9.5px;
      font-weight: 700;
      letter-spacing: 0.02em;
      line-height: 1;
      flex-shrink: 0;
    }
    .composer-select-menu .pop-item.is-danger {
      margin-top: 3px;
      background: rgba(225, 29, 72, 0.07) !important;
      border: 1px solid rgba(225, 29, 72, 0.24) !important;
      color: #be123c !important;
      font-weight: 600;
    }
    .composer-select-menu .pop-item.is-danger:hover,
    .composer-select-menu .pop-item.is-danger.active {
      background: rgba(225, 29, 72, 0.13) !important;
      border-color: rgba(225, 29, 72, 0.48) !important;
      color: #9f1239 !important;
    }
    .composer-select-btn.is-danger {
      border-color: rgba(225, 29, 72, 0.48) !important;
      background: rgba(225, 29, 72, 0.08) !important;
      color: #be123c !important;
      font-weight: 650;
    }
    .composer-select-btn.is-danger:hover,
    .composer-select-btn.is-danger.open {
      border-color: rgba(225, 29, 72, 0.72) !important;
      background: rgba(225, 29, 72, 0.14) !important;
      color: #9f1239 !important;
    }
    :root[data-theme="slate"] .composer-select-menu .pop-item.is-danger,
    :root[data-theme="obsidian"] .composer-select-menu .pop-item.is-danger {
      background: rgba(244, 63, 94, 0.12) !important;
      border-color: rgba(244, 63, 94, 0.34) !important;
      color: #fda4af !important;
    }
    :root[data-theme="slate"] .composer-select-menu .pop-item.is-danger:hover,
    :root[data-theme="obsidian"] .composer-select-menu .pop-item.is-danger:hover,
    :root[data-theme="slate"] .composer-select-menu .pop-item.is-danger.active,
    :root[data-theme="obsidian"] .composer-select-menu .pop-item.is-danger.active {
      background: rgba(244, 63, 94, 0.20) !important;
      border-color: rgba(244, 63, 94, 0.56) !important;
      color: #fecdd3 !important;
    }
    :root[data-theme="slate"] .composer-select-btn.is-danger,
    :root[data-theme="obsidian"] .composer-select-btn.is-danger {
      border-color: rgba(244, 63, 94, 0.52) !important;
      background: rgba(244, 63, 94, 0.14) !important;
      color: #fda4af !important;
    }

    /* 底部离线远程节点紧凑提醒条（不占目录树一级） */
    .v2-offline-footer {
      margin-top: 8px;
      padding-top: 8px;
      border-top: 1px dashed var(--border-subtle);
      display: flex;
      flex-direction: column;
      gap: 4px;
    }
    .v2-offline-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 7px;
      border-radius: 7px;
      background: var(--bg-surface-subtle);
      border: 1px solid var(--border-subtle);
      font-size: 11px;
      color: var(--text-muted);
    }
    .v2-offline-left {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }
    .v2-offline-dot {
      width: 6px;
      height: 6px;
      border-radius: 50%;
      background: var(--text-muted);
      opacity: 0.55;
      flex-shrink: 0;
    }

    /* 侧栏「全部节点」筛选浮层：用直观三态图标替代状态文案 */
    .v2-npop-ic {
      width: 14px;
      height: 14px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex-shrink: 0;
    }
    .v2-npop-dot-ok {
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: var(--emerald);
      box-shadow: 0 0 0 2.5px var(--emerald-soft);
    }
    .v2-npop-spin {
      color: var(--amber);
      animation: v2Spin 1.1s linear infinite;
    }
    .v2-npop-off {
      color: var(--rose);
      opacity: 0.85;
    }
    .v2-npop-check {
      color: var(--accent);
      display: inline-flex;
      flex-shrink: 0;
    }
    @keyframes v2Spin {
      from { transform: rotate(0deg); }
      to { transform: rotate(360deg); }
    }

    /* =========================================================================
       [html-canvas] 导入外部会话弹窗（方案 A：一步导入直接进入常规对话）
       ========================================================================= */
    .v2-imp-modal {
      display: flex;
      flex-direction: column;
      width: 100%;
      max-width: 600px;
      max-height: 82vh;
      overflow: hidden;
    }
    .v2-imp-loc {
      display: flex;
      align-items: center;
      gap: 7px;
      padding: 8px 11px;
      border-radius: 8px;
      background: var(--bg-surface-subtle);
      border: 1px solid var(--border-hairline);
      font-size: 12px;
    }
    .v2-imp-drv-tabs {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }
    .v2-imp-drv-tab {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      height: 29px;
      padding: 0 10px;
      border-radius: 8px;
      border: 1px solid var(--border-default);
      background: var(--bg-surface);
      color: var(--text-secondary);
      font-size: 12px;
      font-weight: 550;
      transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
    }
    .v2-imp-drv-tab:hover {
      background: var(--bg-surface-hover);
      color: var(--text-primary);
    }
    .v2-imp-drv-tab.is-active {
      background: var(--accent-soft);
      border-color: var(--accent-border);
      color: var(--accent);
      font-weight: 650;
    }
    .v2-imp-list {
      display: flex;
      flex-direction: column;
      gap: 6px;
      overflow-y: auto;
      min-height: 0;
      flex: 1 1 auto;
    }
    .v2-imp-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      width: 100%;
      padding: 8.5px 12px;
      border-radius: 9px;
      border: 1px solid var(--border-subtle);
      background: var(--bg-surface);
      transition: background 120ms ease, border-color 120ms ease;
    }
    .v2-imp-row:hover {
      background: var(--bg-surface-hover);
      border-color: var(--border-strong);
    }
    .v2-imp-row-main {
      display: flex;
      flex-direction: column;
      gap: 3px;
      min-width: 0;
      flex: 1;
    }
    .v2-imp-row-title {
      font-size: 12.5px;
      font-weight: 600;
      color: var(--text-primary);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .v2-imp-row-meta {
      font-size: 11px;
      color: var(--text-muted);
      display: flex;
      align-items: center;
      gap: 6px;
    }
    .v2-imp-btn-import {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 28px;
      padding: 0 11px;
      border-radius: 7px;
      border: 1px solid var(--accent-border);
      background: var(--accent-soft);
      color: var(--accent);
      font-size: 12px;
      font-weight: 600;
      flex-shrink: 0;
      transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
    }
    .v2-imp-btn-import:hover {
      background: var(--accent);
      border-color: var(--accent);
      color: #ffffff;
    }
    .v2-imp-btn-ghost {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      height: 30px;
      padding: 0 11px;
      border-radius: 8px;
      border: 1px solid var(--border-default);
      background: var(--bg-surface-subtle);
      color: var(--text-secondary);
      font-size: 12px;
      font-weight: 550;
      transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
    }
    .v2-imp-btn-ghost:hover {
      background: var(--bg-surface-hover);
      color: var(--text-primary);
      border-color: var(--border-strong);
    }
    .v2-imp-alert {
      padding: 10px 12px;
      border-radius: 8px;
      background: var(--amber-soft);
      border: 1px solid var(--amber-border);
      color: var(--amber);
      font-size: 12px;
      line-height: 1.5;
    }
    .v2-imp-reg-box {
      padding-top: 8px;
      border-top: 1px dashed var(--border-subtle);
      display: flex;
      flex-direction: column;
      gap: 4px;
    }
    .v2-imp-reg-head {
      font-size: 11px;
      font-weight: 600;
      color: var(--text-muted);
    }
    .v2-imp-reg-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      border-radius: 7px;
      background: var(--bg-surface-subtle);
      font-size: 11.5px;
      color: var(--text-muted);
    }
    .v2-imp-reg-badge {
      font-size: 10px;
      font-weight: 600;
      padding: 1px 6px;
      border-radius: 999px;
      background: var(--emerald-soft);
      color: var(--emerald);
      flex-shrink: 0;
    }
`;

export const V2_RUNTIME_SCRIPT = `
    // =========================================================================
    // [html-canvas] 评审定稿全交互迭代补丁（方案 B 品牌盾 + 方案 B Duotone 图标）
    // =========================================================================
    (function applyCanvasV2Patch() {
      const harnessTab = SETTINGS_TABS.find(t => t.id === 'harnesses');
      if (harnessTab) harnessTab.label = '驱动管理';

      // 为演示会话补齐真实的模拟观测档位（纯 observed 观测态，overrides 仍保持零覆写，消除按钮「原生默认」黑话）
      const approvalTh = state.threads.find(x => x.id === 'th-remote-approval');
      if (approvalTh) {
        if (!approvalTh.effort) approvalTh.effort = 'medium';
        if (!approvalTh.permissionMode) approvalTh.permissionMode = 'default';
      }
      const ercTh = state.threads.find(x => x.id === 'th-erc-gate');
      if (ercTh) {
        if (!ercTh.effort) ercTh.effort = 'high';
        if (!ercTh.permissionMode) ercTh.permissionMode = 'auto-edit';
      }

      // 为双栏 Diff 演示文件补充完整上下文与纯删除(D)/修改(M)/纯新增(A)区块，真实展示单列 A/M/D 覆盖式滚轮拖动效果
      const diffDemoFile = WORKSPACE_FILES['clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx'];
      if (diffDemoFile && Array.isArray(diffDemoFile.orig) && diffDemoFile.orig.length < 25) {
        diffDemoFile.orig = [
          ...diffDemoFile.orig,
          '',
          'function LegacyModalOverlay({ open, onClose }: { open: boolean; onClose: () => void }) {',
          '  if (!open) return null;',
          '  return (',
          '    <div className="legacy-review-mask" onClick={onClose}>',
          '      <span className="sr-only">关闭旧版全屏代码审阅弹窗</span>',
          '    </div>',
          '  );',
          '}',
          '',
          'export function resolveWorkbenchBreakpoints(viewportWidth: number) {',
          '  if (viewportWidth < 720) {',
          '    return { sidebar: "drawer", stage: "closed" };',
          '  }',
          '  if (viewportWidth < 1180) {',
          '    return { sidebar: "docked", stage: "drawer" };',
          '  }',
          '  return { sidebar: "docked", stage: "docked" };',
          '}',
          '',
          'export function syncWindowThemeAttribute(theme: string) {',
          '  document.documentElement.setAttribute("data-theme", theme);',
          '}',
        ];
        diffDemoFile.next = [
          ...diffDemoFile.next,
          '',
          'export function resolveWorkbenchBreakpoints(viewportWidth: number) {',
          '  if (viewportWidth < 680) {',
          '    return { sidebar: "drawer", stage: "closed", rail: "compact" };',
          '  }',
          '  if (viewportWidth < 1120) {',
          '    return { sidebar: "docked", stage: "drawer", rail: "symmetric" };',
          '  }',
          '  return { sidebar: "docked", stage: "docked", rail: "symmetric" };',
          '}',
          '',
          'export function syncWindowThemeAttribute(theme: string) {',
          '  document.documentElement.setAttribute("data-theme", theme);',
          '}',
          '',
          'export function useStageKeyboardShortcuts(onToggle: (tab: string) => void) {',
          '  useEffect(() => {',
          '    const handleKeyDown = (ev: KeyboardEvent) => {',
          '      if (!(ev.ctrlKey || ev.metaKey) || !ev.shiftKey) return;',
          '      if (ev.key === "E") onToggle("files");',
          '      if (ev.key === "P") onToggle("plan");',
          '      if (ev.key === "A") onToggle("subagents");',
          '    };',
          '    window.addEventListener("keydown", handleKeyDown);',
          '    return () => window.removeEventListener("keydown", handleKeyDown);',
          '  }, [onToggle]);',
          '}',
        ];
      }

      state.settings.v2EditingNodeId = null;
      state.settings.v2RenameError = null;
      state.settings.v2PairNote = '';
      state.settings.v2PairNotice = '';
      state.settings.v2PairProgress = '';
      state.settings.v2PairPreview = null;
      state.settings.v2PairWaiting = null;
      let v2PairCode = '';

      function extColorClass(name) {
        const lower = String(name || '').toLowerCase();
        if (/\\.(tsx?|jsx?|mjs|cjs)$/.test(lower)) return 'v2-ext-ts';
        if (/\\.(css|scss|less)$/.test(lower)) return 'v2-ext-css';
        if (/\\.rs$/.test(lower)) return 'v2-ext-rs';
        if (/\\.py$/.test(lower)) return 'v2-ext-py';
        if (/\\.(png|jpe?g|svg|webp|gif)$/.test(lower)) return 'v2-ext-img';
        return 'v2-ext-doc';
      }

      function disambiguateRecentDirs(paths) {
        const seen = new Set();
        const unique = [];
        for (const raw of paths || []) {
          const norm = String(raw || '').trim().replace(/[\\\\/]+$/, '');
          if (!norm || seen.has(norm)) continue;
          seen.add(norm);
          unique.push(norm);
        }
        const leafCounts = new Map();
        for (const p of unique) {
          const leaf = p.split('/').filter(Boolean).pop() || p;
          leafCounts.set(leaf, (leafCounts.get(leaf) || 0) + 1);
        }
        return unique.map(p => {
          const segs = p.split('/').filter(Boolean);
          const leaf = segs[segs.length - 1] || p;
          const label = (leafCounts.get(leaf) || 0) > 1 && segs.length >= 2
            ? segs.slice(-2).join('/')
            : leaf;
          return { path: p, label };
        });
      }

      // 方案 B：官方三角曜石盾（auriga-icon-obsidian.svg 原版路径）
      const OFFICIAL_SHIELD_PATH = 'M513.2 112.4L650 348.1L735.4 501.4L750.9 524.7L846 695.4L869.3 732.3L900.3 790.5L948.8 872L951.7 880.7L749.9 880.7L743.1 872L729.6 842.9L708.2 806L692.7 784.7L652.9 744.9L647.1 742.9L645.2 744.9L583.1 744.9L569.5 727.4L563.7 725.5L546.2 727.4L544.3 725.5L524.9 725.5L522.9 723.5L458.9 723.5L457 725.5L422.1 727.4L361.9 739.1L347.4 755.6L274.6 880.7L71.9 879.7L236.8 594.5L322.1 441.3L353.2 390.8L405.6 295.8L459.9 204.6L489 150.2Z';
      const OFFICIAL_SHIELD_INNER_PATH = 'M513.2 112.3L529.3 138.6L603.9 270.5L636.1 324.9L679.4 402.5L746.8 518.9L952 879.7L949.8 881L749.9 880.7L747.1 877.8L721.6 829.3L707.7 806L685.9 777.7L660.2 753.6L659.8 751.7L680.1 727.7L687.9 733.8L713.9 759.4L729.2 778.8L744.8 802.1L767.4 842.2L887.7 842.8L888.2 840.9L513.2 185.7L508.7 191L442.7 305.5L172.8 776.9L173.7 778.6L220.3 754.7L274.6 731.6L332.8 713.2L334.8 711.8L417.8 571.2L420.1 567.6L422.1 567.2L429.1 584.8L437.8 600.3L422.7 627.5L379.3 699.3L429.8 690.9L457 688.9L507.4 688.6L540.4 691.4L542.3 693.5L558.2 726.5L554 727.2L511.3 723.7L462.8 724.2L412.4 729.7L358 740.1L340 769.1L277.4 877.8L274.6 881L72.8 880.6L72 879.7L74.1 875.8L222.9 617.8L320.6 445.1L347.1 400.5L487.5 154.1L509 117.3ZM503.5 324.2L512 365.6L513.2 390.2L522.9 377.9L546.2 354.8L579.2 328.1L580.2 328.7L581.8 334.6L585.4 361.7L585.7 379.2L583.5 396.6L576.4 419.9L624.2 470.4L622.9 507.2L624.7 516.9L657.5 596.5L683.3 662.4L679.1 697.4L676.6 709L647.1 743.5L645.2 744.6L581.1 743.9L556.8 693.5L561.7 690.6L588.9 682.7L591.7 685.7L603 710.9L610.3 711.9L637.4 711.6L641.7 707.1L645.6 699.3L649.7 666.3L643.9 648.8L592.1 524.7L592.4 485.9L553.2 443.2L541.4 429.6L540.8 427.7L564.7 365.6L564.7 363.7L563.7 363L537.2 394.7L515.2 418.6L513.2 418.5L509.4 412.6L507.4 412.1L503.5 418L470.6 433.5L465.8 447.1L463.9 462.6L463.6 553.8L464.1 557.7L467.5 565.4L478.3 579.8L490 589.7L507.4 601.3L524.9 610.4L536.5 615L542.3 618.9L595.6 674.1L594.7 675.2L581.1 680.7L563.7 686.5L562.2 685.7L521 645L515.2 641.1L482.2 624.3L468.6 614.9L458.9 606.6L449.2 596.1L441.1 584.8L435 571.2L431.4 557.7L430.5 546L430.5 464.5L431.4 452.9L436 431.6L443.4 412.6L449.2 407.3L455.1 404.4L451.5 402.5L450.5 400.5L450.8 394.7L452.7 386.9L460.2 369.5L468.6 356.7L478.3 345.4L495.8 329.6ZM457 403.3L484.8 390.8L489.3 355.9L488 355.1L477.7 369.5L456 402.5ZM138.8 841.9L257.2 842.2L306.6 757.5L305.7 755.6L261 772.2L216.4 793.3L177.6 814.7L158.2 826.7L138.8 840.5Z';

      function buildBrandShieldSvg(theme) {
        const bgStops = theme === 'daylight'
          ? ['#2b2e3d', '#181a24', '#0e1017']
          : theme === 'slate'
            ? ['#22334d', '#162338', '#0d1626']
            : ['#2c2842', '#191729', '#0f0e19'];
        const rim = theme === 'daylight' ? 'rgba(20,22,34,0.16)' : 'rgba(255,255,255,0.22)';
        const gid = 'auriga-shield-' + theme;
        return '<svg viewBox="30 70 964 854" width="32" height="32" fill="none" aria-hidden="true">' +
          '<defs><linearGradient id="' + gid + '" x1="200" y1="80" x2="824" y2="940" gradientUnits="userSpaceOnUse">' +
          '<stop offset="0%" stop-color="' + bgStops[0] + '"/>' +
          '<stop offset="55%" stop-color="' + bgStops[1] + '"/>' +
          '<stop offset="100%" stop-color="' + bgStops[2] + '"/>' +
          '</linearGradient></defs>' +
          '<path d="' + OFFICIAL_SHIELD_PATH + '" stroke="' + rim + '" stroke-width="52" stroke-linejoin="round"/>' +
          '<path d="' + OFFICIAL_SHIELD_PATH + '" fill="url(#' + gid + ')" stroke="url(#' + gid + ')" stroke-width="44" stroke-linejoin="round"/>' +
          '<path fill="#f6f6fb" fill-rule="evenodd" d="' + OFFICIAL_SHIELD_INNER_PATH + '"/>' +
          '</svg>';
      }

      // 方案 B：轻双色线面 Duotone 双轨图标（左 5 + 右 3）
      function duotoneSvg(inner) {
        return '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + inner + '</svg>';
      }

      const DUOTONE_RAIL_ICONS = {
        tree: duotoneSvg('<path d="M3.5 6.5A2 2 0 0 1 5.5 4.5h4l2 2h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" fill="currentColor" fill-opacity="0.16"/><path d="M8 11.5h8"/><path d="M8 15h5"/>'),
        chats: duotoneSvg('<path d="M20.5 13.5a2.5 2.5 0 0 1-2.5 2.5H8.5L4 19.5V6.5A2.5 2.5 0 0 1 6.5 4H18a2.5 2.5 0 0 1 2.5 2.5z" fill="currentColor" fill-opacity="0.16"/><circle cx="9" cy="10" r="1" fill="currentColor" stroke="none"/><circle cx="12.25" cy="10" r="1" fill="currentColor" stroke="none"/><circle cx="15.5" cy="10" r="1" fill="currentColor" stroke="none"/>'),
        archived: duotoneSvg('<rect x="3" y="4" width="18" height="4.5" rx="1.2" fill="currentColor" fill-opacity="0.24"/><path d="M5 8.5V18a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8.5" fill="currentColor" fill-opacity="0.10"/><path d="M10 13.5h4"/>'),
        themeDaylight: duotoneSvg('<circle cx="12" cy="12" r="4.2" fill="currentColor" fill-opacity="0.22"/><path d="M12 2.8v2"/><path d="M12 19.2v2"/><path d="m5.3 5.3 1.4 1.4"/><path d="m17.3 17.3 1.4 1.4"/><path d="M2.8 12h2"/><path d="M19.2 12h2"/><path d="m6.7 17.3-1.4 1.4"/><path d="m18.7 5.3-1.4 1.4"/>'),
        themeSlate: duotoneSvg('<circle cx="12" cy="12" r="8" fill="currentColor" fill-opacity="0.14"/><path d="M12 4a8 8 0 0 1 0 16z" fill="currentColor" fill-opacity="0.45" stroke="none"/>'),
        themeObsidian: duotoneSvg('<path d="M20 14.5A8 8 0 1 1 9.5 4a6.4 6.4 0 0 0 10.5 10.5z" fill="currentColor" fill-opacity="0.22"/>'),
        settings: duotoneSvg('<path d="M12 3.2 19.6 7.6v8.8L12 20.8 4.4 16.4V7.6z" fill="currentColor" fill-opacity="0.14"/><circle cx="12" cy="12" r="3.1" fill="currentColor" fill-opacity="0.20"/>'),
        files: duotoneSvg('<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" fill="currentColor" fill-opacity="0.14"/><path d="M14 3v5h5" fill="currentColor" fill-opacity="0.24"/><path d="M9 13h6"/><path d="M9 16.5h4"/>'),
        plan: duotoneSvg('<rect x="4" y="3.5" width="16" height="17" rx="2.5" fill="currentColor" fill-opacity="0.14"/><path d="m8 10 1.5 1.5 3-3"/><path d="M14.5 10H17"/><path d="M8 15h9"/>'),
        subagents: duotoneSvg('<circle cx="12" cy="5.5" r="2.7" fill="currentColor" fill-opacity="0.26"/><circle cx="5.8" cy="18" r="2.4" fill="currentColor" fill-opacity="0.16"/><circle cx="18.2" cy="18" r="2.4" fill="currentColor" fill-opacity="0.16"/><path d="M12 8.2V12"/><path d="M12 12 7.4 16"/><path d="M12 12l4.6 4"/>'),
      };

      function replaceButtonSvg(btn, svgHtml) {
        if (!btn) return;
        const old = btn.querySelector('svg');
        if (old) old.outerHTML = svgHtml;
      }

      // 覆写左轨：方案 B 三角盾 + 方案 B Duotone 5 图标 + 去分割线 + 主题快捷切换
      const origRenderRail = renderRail;
      renderRail = function v2RenderRail() {
        origRenderRail();
        const rail = document.getElementById('zone-rail');
        if (!rail) return;

        const curTheme = normalizeThemeId(state.theme);
        replaceButtonSvg(rail.querySelector('.brand-anchor'), buildBrandShieldSvg(curTheme));
        rail.querySelectorAll('.rail-divider, .rail-sub-divider').forEach(el => el.remove());

        replaceButtonSvg(rail.querySelector('[data-rail="tree"]'), DUOTONE_RAIL_ICONS.tree);
        replaceButtonSvg(rail.querySelector('[data-rail="chats"]'), DUOTONE_RAIL_ICONS.chats);
        replaceButtonSvg(rail.querySelector('[data-rail="archived"]'), DUOTONE_RAIL_ICONS.archived);

        const settingsBtn = rail.querySelector('[data-action="open-settings"]');
        replaceButtonSvg(settingsBtn, DUOTONE_RAIL_ICONS.settings);

        if (settingsBtn && settingsBtn.parentElement && !rail.querySelector('[data-v2-action="cycle-theme"]')) {
          const themeMeta = THEME_OPTIONS.find(x => x.id === curTheme) || THEME_OPTIONS[0];
          const themeSvg = curTheme === 'obsidian'
            ? DUOTONE_RAIL_ICONS.themeObsidian
            : curTheme === 'slate'
              ? DUOTONE_RAIL_ICONS.themeSlate
              : DUOTONE_RAIL_ICONS.themeDaylight;
          const themeBtn = document.createElement('button');
          themeBtn.type = 'button';
          themeBtn.className = 'rail-btn';
          themeBtn.setAttribute('data-v2-action', 'cycle-theme');
          themeBtn.setAttribute('data-rail-side', 'left');
          themeBtn.setAttribute('data-rail-tip', '切换背景主题（当前：' + themeMeta.name + '）');
          themeBtn.setAttribute('aria-label', '切换背景主题，当前：' + themeMeta.name);
          themeBtn.innerHTML = themeSvg;
          settingsBtn.parentElement.insertBefore(themeBtn, settingsBtn);
        }
      };

      // 覆写右轨：方案 B Duotone 3 图标
      const origRenderRightRail = renderRightRail;
      renderRightRail = function v2RenderRightRail() {
        origRenderRightRail();
        const rail = document.getElementById('zone-right-rail');
        if (!rail) return;
        replaceButtonSvg(rail.querySelector('[data-right-rail="files"]'), DUOTONE_RAIL_ICONS.files);
        replaceButtonSvg(rail.querySelector('[data-right-rail="plan"]'), DUOTONE_RAIL_ICONS.plan);
        replaceButtonSvg(rail.querySelector('[data-right-rail="subagents"]'), DUOTONE_RAIL_ICONS.subagents);
      };

      // 统一节点设备图标与节点短名判定（目录树 / 归档箱 / 状态流共用）
      const SVG_LAPTOP = '<svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2.5" y="3" width="11" height="7.5" rx="1.2"/><path d="M1.5 13h13"/></svg>';
      const SVG_SERVER = '<svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="2.5" width="12" height="4.5" rx="1.1"/><rect x="2" y="9" width="12" height="4.5" rx="1.1"/><circle cx="4.5" cy="4.75" r="0.6" fill="currentColor" stroke="none"/><circle cx="4.5" cy="11.25" r="0.6" fill="currentColor" stroke="none"/></svg>';
      const SVG_IMPORT_SESSION = '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2.2v6.6"/><path d="m5.4 6.3 2.6 2.6 2.6-2.6"/><path d="M2.5 10.2v2.1a1.5 1.5 0 0 0 1.5 1.5h8a1.5 1.5 0 0 0 1.5-1.5v-2.1"/></svg>';

      function buildNodeBadgeHtml(nodeId, small) {
        const n = state.nodes.find(x => x.id === nodeId);
        if (!n) return '';
        const isLocal = n.kind === 'local';
        let onlineSameName = 0;
        if (!isLocal) {
          state.nodes.forEach(x => {
            if (x.kind !== 'local' && x.status === 'connected' && x.name === n.name) onlineSameName++;
          });
        }
        const fullNodeName = typeof nodeShortName === 'function' ? nodeShortName(n.id) : n.name;
        const badgeText = isLocal ? '本机' : (onlineSameName > 1 ? fullNodeName : (n.name || fullNodeName));
        const tip = isLocal ? ('本机节点：' + n.name) : ('远程节点：' + fullNodeName);
        return '<span class="v2-node-badge ' + (small ? 'v2-node-badge-sm ' : '') + (isLocal ? 'is-local' : 'is-remote') + '" title="' + escapeHtml(tip) + '">' +
          (isLocal ? SVG_LAPTOP : SVG_SERVER) + '<span>' + escapeHtml(badgeText) + '</span></span>';
      }

      // 覆写状态流时间格式：当天展示时分（HH:mm），超过一天展示日期（MM-DD）
      streamTimeLabel = function v2StreamTimeLabel(d) {
        return dayDiffFromNow(d) === 0
          ? pad2(d.getHours()) + ':' + pad2(d.getMinutes())
          : pad2(d.getMonth() + 1) + '-' + pad2(d.getDate());
      };

      // 覆写状态流位置行：用语义色节点胶囊与目录名清晰区分
      streamLocation = function v2StreamLocation(thread) {
        const labels = typeof streamDirectoryLabels === 'function' ? streamDirectoryLabels(thread) : [thread.directory];
        const dirText = labels[0] || thread.directory || '';
        const nodeHtml = state.nodeScope === 'all' ? buildNodeBadgeHtml(thread.nodeId, true) : '';
        return '<span class="v2-stream-loc">' + nodeHtml + '<span class="v2-stream-dir" title="' + escapeHtml(thread.directory || dirText) + '">' + escapeHtml(dirText) + '</span></span>';
      };

      // 覆写目录更多菜单：精简为「取消置顶/置顶 · 新建会话 · 导入会话」，更换清晰导入图标，去除冗余提示
      const origRenderDirMenuHtml = renderDirMenuHtml;
      renderDirMenuHtml = function v2RenderDirMenuHtml() {
        if (!state.dirMenu) return '';
        if (state.dirMenu.archive) return origRenderDirMenuHtml();
        const dk = state.dirMenu.dirKey;
        const isPinned = Boolean(state.pinnedDirs[dk]);
        const menuWidth = 144;
        const left = Math.min(state.dirMenu.x, Math.max(8, Math.min(window.innerWidth, 48 + computeSidebarWidth()) - menuWidth - 4));
        const top = Math.min(state.dirMenu.y, window.innerHeight - 132);
        return '<div class="popover" data-workbench-popover="dirMenu" role="menu" aria-label="目录操作" style="position:fixed;left:' + left + 'px;top:' + top + 'px;width:' + menuWidth + 'px;min-width:' + menuWidth + 'px;z-index:70;">' +
          '<button class="pop-item" role="menuitem" tabindex="-1" data-pin-dir="' + escapeHtml(dk) + '">' +
            '<span class="pop-item-label">' + icon('pin', 13) + ' ' + (isPinned ? '取消置顶' : '置顶') + '</span>' +
          '</button>' +
          '<button class="pop-item" role="menuitem" tabindex="-1" data-new-at-dir="' + escapeHtml(dk) + '">' +
            '<span class="pop-item-label">' + icon('plus', 13) + ' 新建会话</span>' +
          '</button>' +
          '<button class="pop-item" role="menuitem" tabindex="-1" data-v2-action="import-dir-session" data-dir-key="' + escapeHtml(dk) + '">' +
            '<span class="pop-item-label">' + SVG_IMPORT_SESSION + ' 导入会话</span>' +
          '</button>' +
        '</div>';
      };

      // 覆写左侧会话栏：去掉全部/空闲数字、凸显前置状态点、应用 A2 节点胶囊与状态流去日期分层
      const origRenderSidebar = renderSidebar;
      renderSidebar = function v2RenderSidebar() {
        origRenderSidebar();
        const sidebar = document.getElementById('zone-sidebar');
        if (!sidebar) return;

        sidebar.querySelectorAll('.status-tab-btn').forEach(btn => {
          const key = btn.getAttribute('data-status-filter');
          const numEl = btn.querySelector('.status-tab-num');
          if (!numEl) return;
          if (key === 'all' || key === 'done' || numEl.textContent.trim() === '0') {
            numEl.remove();
          }
        });

        sidebar.querySelectorAll('.tree-leaf[data-session-context]').forEach(row => {
          const tid = row.getAttribute('data-session-context');
          const t = state.threads.find(x => x.id === tid);
          if (!t) return;
          const slot = row.querySelector('.tree-leaf-dot-slot');
          if (slot) {
            const nodeObj = state.nodes.find(n => n.id === t.nodeId);
            const offline = nodeObj && nodeObj.status !== 'connected';
            let cls = 'is-idle';
            let label = '空闲';
            if (t.status === 'approval') { cls = 'is-approval'; label = '待审批'; }
            else if (t.status === 'question') { cls = 'is-question'; label = '待回答'; }
            else if (t.status === 'running') { cls = 'is-running'; label = '运行中'; }
            else if (offline) { cls = 'is-offline'; label = '节点已断开'; }
            else if (t.archived) { cls = 'is-idle'; label = '已归档'; }
            slot.setAttribute('title', label);
            slot.innerHTML = '<span class="v2-dot ' + cls + '" aria-label="' + escapeHtml(label) + '"></span>';
          }

          // 移除隐藏的文字状态标签，并将置顶图标移至第一行右侧，清理空尾巴容器避免扣除第二行 gap 宽度
          const r1 = row.querySelector('.tree-leaf-r1');
          const r2 = row.querySelector('.tree-leaf-r2');
          if (r2) {
            r2.querySelectorAll('.tree-status-tag').forEach(tagEl => tagEl.remove());
            const pin = r2.querySelector('.pin-indicator');
            if (r1 && pin) r1.appendChild(pin);
            const tail = r2.querySelector('.session-meta-tail');
            if (tail && !tail.children.length) tail.remove();
          }
        });

        // 重构侧栏顶栏「全部节点」筛选浮层：精简为「全部节点 + 数量」、去节点后数字与状态文案、用图标表示三态
        const nodePop = sidebar.querySelector('[data-workbench-popover="openPopover"][aria-label="筛选运行环境节点"]');
        if (nodePop) {
          const SVG_SPIN = '<svg class="v2-npop-spin" viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M8 2.2a5.8 5.8 0 1 1-4.9 2.7"/></svg>';
          const SVG_OFF = '<svg class="v2-npop-off" viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="8" cy="8" r="5.5"/><path d="M4.3 4.3 11.7 11.7"/></svg>';
          const SVG_ALL = '<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="2" width="4.8" height="4.8" rx="1"/><rect x="9.2" y="2" width="4.8" height="4.8" rx="1"/><rect x="2" y="9.2" width="4.8" height="4.8" rx="1"/><rect x="9.2" y="9.2" width="4.8" height="4.8" rx="1"/></svg>';
          nodePop.setAttribute('aria-label', '筛选节点');
          const allActive = state.nodeScope === 'all';
          const itemsHtml = sortedNodes().map(n => {
            const isSel = state.nodeScope === n.id;
            const stText = typeof nodeStatusLabel === 'function' ? nodeStatusLabel(n.id) : n.status;
            const stIcon = n.status === 'connected'
              ? '<span class="v2-npop-dot-ok"></span>'
              : n.status === 'connecting'
                ? SVG_SPIN
                : SVG_OFF;
            return '<button type="button" role="option" aria-selected="' + isSel + '" class="pop-item ' + (isSel ? 'active' : '') + '" data-node-scope="' + escapeHtml(n.id) + '" title="' + escapeHtml(nodeShortName(n.id) + ' · ' + stText) + '">' +
              '<span style="display:flex;align-items:center;gap:7px;min-width:0;">' +
                '<span class="v2-npop-ic" title="' + escapeHtml(stText) + '">' + stIcon + '</span>' +
                '<span class="truncate" style="' + (n.status === 'disconnected' ? 'color:var(--text-muted);' : '') + '">' + escapeHtml(nodeShortName(n.id)) + '</span>' +
                (n.kind === 'local' ? '<span class="tree-local-tag">本地</span>' : '') +
              '</span>' +
              (isSel ? '<span class="v2-npop-check">' + icon('check', 13) + '</span>' : '') +
            '</button>';
          }).join('');
          nodePop.innerHTML =
            '<button type="button" role="option" aria-selected="' + allActive + '" class="pop-item ' + (allActive ? 'active' : '') + '" data-node-scope="all">' +
              '<span style="display:flex;align-items:center;gap:7px;">' +
                '<span class="v2-npop-ic" style="color:var(--text-secondary);">' + SVG_ALL + '</span>' +
                '<span>全部节点</span>' +
              '</span>' +
              '<span style="display:inline-flex;align-items:center;gap:6px;">' +
                '<span class="mono" style="font-size:11px;color:var(--text-muted);">' + state.nodes.length + '</span>' +
                (allActive ? '<span class="v2-npop-check">' + icon('check', 13) + '</span>' : '') +
              '</span>' +
            '</button>' +
            '<div style="height:1px;background:var(--border-hairline);margin:4px 0;"></div>' +
            itemsHtml;
        }

        // 状态流视图：去掉「空闲」下的日期子分层，直接按时间倒序平铺
        if (state.railMode === 'chats') {
          sidebar.querySelectorAll('.stream-section-body').forEach(secBody => {
            const dateGroups = Array.from(secBody.querySelectorAll(':scope > .stream-date-group'));
            if (!dateGroups.length) return;
            const frag = document.createDocumentFragment();
            dateGroups.forEach(group => {
              group.querySelectorAll('.tree-leaf').forEach(leaf => frag.appendChild(leaf));
            });
            secBody.replaceChildren(frag);
          });
        }

        // 定稿方案 A2：目录与归档视图统一采用「二级项目直出 + 单行语义色节点胶囊」
        if (state.railMode === 'tree' || state.railMode === 'archived') {
          const listEl = sidebar.querySelector('.sidebar-list');

          // 隐藏无项目的空节点区块
          sidebar.querySelectorAll('.tree-node-section').forEach(sec => {
            if (!sec.querySelector('.tree-dir-group')) {
              sec.style.display = 'none';
            }
          });

          sidebar.querySelectorAll('.tree-dir-group').forEach(group => {
            const head = group.querySelector('.tree-dir-head');
            const mainBtn = head?.querySelector('.tree-row-main');
            if (!head || !mainBtn || mainBtn.querySelector('.v2-node-badge')) return;
            const dirKey =
              head.getAttribute('data-dir-context') ||
              head.getAttribute('data-archive-dir-context') ||
              mainBtn.getAttribute('data-toggle-dir') ||
              mainBtn.getAttribute('data-toggle-archive-dir') ||
              '';
            const nid = dirKey.split('::')[0];
            const badgeHtml = buildNodeBadgeHtml(nid, false);
            if (!badgeHtml) return;
            const holder = document.createElement('span');
            holder.innerHTML = badgeHtml;
            const badge = holder.firstElementChild;
            const attnEl = mainBtn.querySelector('.tree-attn-badge');
            if (attnEl) mainBtn.insertBefore(badge, attnEl);
            else mainBtn.appendChild(badge);
          });

          // 归档视图：将「已清理」拆出分支胶囊外独立展示，避免胶囊套娃
          if (state.railMode === 'archived') {
            sidebar.querySelectorAll('.archive-wt-cleaned').forEach(el => {
              el.textContent = '已清理';
              el.title = '工作树已在归档时清理，取消归档不会重建该目录';
              const branch = el.closest('.tree-leaf-branch');
              if (branch && branch.parentElement) {
                el.style.marginLeft = '0';
                branch.insertAdjacentElement('afterend', el);
              }
            });
          }

          // 目录模式下将已断开的远程节点收敛到底部紧凑重连条
          if (state.railMode === 'tree' && listEl && state.nodeScope === 'all') {
            const offlineRemotes = sortedNodes().filter(n => n.status === 'disconnected' && n.kind !== 'local');
            if (offlineRemotes.length && !listEl.querySelector('.v2-offline-footer')) {
              const footer = document.createElement('div');
              footer.className = 'v2-offline-footer';
              footer.innerHTML = offlineRemotes.map(n =>
                '<div class="v2-offline-row">' +
                  '<span class="v2-offline-left"><span class="v2-offline-dot"></span><span class="truncate">' + escapeHtml(n.name) + ' · 已断开</span></span>' +
                  '<button type="button" class="node-probe-btn" data-probe-node="' + escapeHtml(n.id) + '">重连</button>' +
                '</div>'
              ).join('');
              listEl.appendChild(footer);
            }
          }
        }
      };

      // 覆写输入区参数选择器：去掉「跟随原生 / 原生默认」黑话，强化高危权限警示样式
      const SVG_ALERT_TRI = '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7.15 2.45a1 1 0 0 1 1.7 0l5.65 9.6A1 1 0 0 1 13.65 13.5H2.35a1 1 0 0 1-.85-1.45z"/><path d="M8 6.2v3.1"/><circle cx="8" cy="11.4" r="0.65" fill="currentColor" stroke="none"/></svg>';
      renderConfigSelector = function v2RenderConfigSelector(key, field, overrides) {
        const { label, iconName, observed, fallback, options, hint } = field;
        const native = observed ?? fallback;
        const changed = overrides && overrides[key] != null;
        const value = changed ? overrides[key] : native;
        if (!options.length && !hint && !value) return '';
        const describe = id => options.find(o => o.id === id)?.label || (key === 'effort' && EFFORT_LABELS[id]) || id || '默认';
        const menu = 'composer-' + (key === 'permissionMode' ? 'perm' : key);
        const open = state.openPopover === menu;
        const dangerous = Boolean(options.find(o => o.id === value)?.dangerous);
        const btnLabel = hint && !value ? hint : describe(value);
        const detail = label + '：' + btnLabel + (dangerous ? '（高危）' : '') + (changed ? ' · 已调整' : '');
        const btnIcon = dangerous ? SVG_ALERT_TRI : (iconName ? icon(iconName, 12) : '');
        const statusSmall = (changed || (hint && value)) ? '<small>' + escapeHtml(hint && value ? hint : '已覆写') + '</small>' : '';
        return '<div class="composer-select-wrap">' +
          '<button type="button" class="composer-select-btn ' + (dangerous ? 'is-danger' : changed ? 'is-overridden' : '') + ' ' + (open ? 'open' : '') + '"' +
            ' data-toggle-popover="' + menu + '" aria-haspopup="listbox" aria-expanded="' + open + '" ' + (options.length ? '' : 'disabled') +
            ' title="' + escapeHtml(detail) + '" aria-label="' + escapeHtml(detail) + '">' +
            btnIcon +
            '<span class="truncate">' + escapeHtml(btnLabel) + '</span>' +
            (dangerous ? '<span class="v2-danger-pill">高危</span>' : statusSmall) +
            (options.length ? icon('chevron-down', 11) : '') +
          '</button>' +
          (changed ? '<button type="button" class="composer-select-btn" data-set-composer-param="' + key + ':" title="恢复默认' + escapeHtml(label) + '" aria-label="恢复默认' + escapeHtml(label) + '">' + icon('rotate-ccw', 12) + '</button>' : '') +
          (open ? '<div class="popover composer-select-menu" data-workbench-popover="openPopover" role="listbox" aria-label="' + escapeHtml(label) + '">' +
            '<div class="composer-select-head"><span>' + escapeHtml(label) + '</span></div>' +
            options.map(o => {
              const isSel = value === o.id;
              if (o.dangerous) {
                return '<button type="button" role="option" aria-selected="' + isSel + '" class="pop-item is-danger ' + (isSel ? 'active' : '') + '" data-set-composer-param="' + key + ':' + escapeHtml(o.id) + '">' +
                  '<span class="v2-danger-opt-main">' + SVG_ALERT_TRI + '<span class="truncate">' + escapeHtml(o.label) + '</span></span>' +
                  '<span class="v2-danger-pill">高危</span>' +
                  (isSel ? icon('check', 13) : '') +
                '</button>';
              }
              return '<button type="button" role="option" aria-selected="' + isSel + '" class="pop-item ' + (isSel ? 'active' : '') + '" data-set-composer-param="' + key + ':' + escapeHtml(o.id) + '">' +
                '<span class="truncate">' + escapeHtml(o.label) + '</span>' +
                (isSel ? icon('check', 13) : '') +
              '</button>';
            }).join('') +
          '</div>' : '') +
        '</div>';
      };

      // 外部会话一步导入状态（方案 A：弹窗直接点「导入」即纳入工作台并进入常规对话）
      const V2_EXTERNAL_CATALOG = {
        codex: {
          supported: true,
          rows: [
            {
              id: 'ext-codex-tauri-csp',
              title: 'Tauri 窗口 CSP 与 capabilities 最小白名单审计',
              updatedAt: '今天 10:15',
              turns: 4,
              branch: 'chore/csp-audit',
              items: [
                { role: 'user', text: '检查 tauri.conf.json 中的 CSP 与窗口 capabilities 权限，确认没有放宽多余命令。' },
                { role: 'assistant', text: '已核对 default.json 与 CSP 策略：仅开放本机桥接所需的最小命令集合，无内联脚本与任意外链放行。' },
              ],
            },
            {
              id: 'ext-codex-ws-backoff',
              title: '远端网关重连退避抖动参数回归',
              updatedAt: '昨天 19:42',
              turns: 3,
              branch: 'fix/ws-backoff',
              items: [
                { role: 'user', text: '压测远程断线重连时的指数退避抖动区间，避免多节点同时重连打满连接池。' },
                { role: 'assistant', text: '已在 ws_supervisor.rs 中补充 500ms–15s 截断指数退避与 ±20% 随机抖动，单测全部通过。' },
              ],
            },
            {
              id: 'ext-codex-sqlite-wal',
              title: '双轨数据库物理隔离与 WAL 同步检查',
              updatedAt: '12-09',
              turns: 2,
              branch: 'main',
              items: [
                { role: 'user', text: '确认 state.db 与 transcript.db 均仅驻留宿主本地，远程端零落库。' },
                { role: 'assistant', text: '已核对 workspace_dependency_rules.rs 与 remote-gateway 依赖图，远程端零 SQLite 依赖与落库路径。' },
              ],
            },
          ],
          extraRow: {
            id: 'ext-codex-harness-guard',
            title: 'Harness 零覆写 CI 静态门禁规则校验',
            updatedAt: '12-07',
            turns: 2,
            branch: 'chore/harness-ci',
            items: [
              { role: 'user', text: '核查 harness_governance_rules.rs 的所有防跑偏断言覆盖情况。' },
              { role: 'assistant', text: '已核对 6 项核心守卫，覆盖常规会话零覆写与按需单飞探测约束。' },
            ],
          },
          imported: [
            { id: 'ext-codex-reg-1', title: '工作台五栏舞台布局与协议对齐' },
          ],
        },
        agy: {
          supported: true,
          rows: [
            {
              id: 'ext-agy-icon-audit',
              title: '三套主题对比度与 Duotone 双轨图标对齐',
              updatedAt: '昨天 16:08',
              turns: 2,
              branch: 'feat/duotone-icons',
              items: [
                { role: 'user', text: '对比 Daylight、Slate 与 Obsidian 三套主题下的双轨图标对比度。' },
                { role: 'assistant', text: '已完成 WCAG AA 对比度核验，3 套主题激活态与常规态均满足可读性要求。' },
              ],
            },
          ],
          extraRow: null,
          imported: [],
        },
        pi: {
          supported: false,
          rows: [],
          extraRow: null,
          imported: [],
        },
      };

      const v2Ext = {
        nodeId: 'local-mac',
        directory: '~/projects/Auriga',
        driverId: 'codex',
        loadedMoreByDriver: {},
        importedIds: new Set(),
      };

      function openImportExternalModal(dirKey) {
        if (dirKey && dirKey.includes('::')) {
          const parts = dirKey.split('::');
          v2Ext.nodeId = parts[0] || 'local-mac';
          v2Ext.directory = parts.slice(1).join('::') || '~/projects/Auriga';
        }
        state.dirMenu = null;
        state.activeModal = 'import-external';
        renderSidebar();
        renderModal();
      }

      // 覆写对话区渲染：净化顶栏与工作区详情浮层、同步顶栏精确高度
      const origRenderChat = renderChat;
      renderChat = function v2RenderChat() {
        origRenderChat();
        const zoneChat = document.getElementById('zone-chat');
        if (zoneChat) {
          zoneChat.querySelectorAll('.chat-resume-hint').forEach(el => el.remove());

          // 净化工作区详情浮层：去「· 已连接」、目录排在分支前、移除缓存命中率与 token 复用项
          const dl = zoneChat.querySelector('.chat-popover-card[aria-label="工作区详情"] .chat-pop-dl');
          if (dl) {
            const pairs = [];
            const children = Array.from(dl.children);
            for (let i = 0; i < children.length; i += 2) {
              const dt = children[i];
              const dd = children[i + 1];
              if (!dt || !dd || dt.tagName !== 'DT' || dd.tagName !== 'DD') continue;
              const key = dt.textContent.trim();
              if (key === '缓存命中率' || key === '会话累计复用') continue;
              if (key === '所属节点') {
                dd.textContent = dd.textContent.replace(/\\s*·\\s*已连接\\s*$/, '').trim();
              }
              pairs.push({ key, dt, dd });
            }
            const order = { '所属节点': 1, '目录路径': 2, '当前分支': 3, '工作区变更': 4 };
            pairs.sort((a, b) => (order[a.key] || 99) - (order[b.key] || 99));
            dl.replaceChildren();
            pairs.forEach(p => {
              dl.appendChild(p.dt);
              dl.appendChild(p.dd);
            });
          }
        }
        requestAnimationFrame(() => {
          const h = document.querySelector('#zone-chat .chat-header')?.getBoundingClientRect().height;
          if (h && h > 30) {
            document.documentElement.style.setProperty('--v2-chat-header-h', Math.round(h) + 'px');
          }
        });
      };

      // 双栏 Diff 右侧：底层单列 A/M/D 状态轨（纯指示不可点击）+ 上层覆盖式滚轮交互层
      function attachDiffRuler(stageEl) {
        const wrap = stageEl.querySelector('.code-stage-wrap');
        const scroller = wrap?.querySelector('.code-scroll');
        const grid = scroller?.querySelector('.split-grid');
        if (!wrap || !scroller || !grid) return;

        const body = document.createElement('div');
        body.className = 'v2-diff-body';
        scroller.parentNode.insertBefore(body, scroller);
        body.appendChild(scroller);

        const ruler = document.createElement('div');
        ruler.className = 'v2-diff-ruler';

        // 底层：单列 A/M/D 纯视觉状态轨（pointer-events: none，禁止点击单块状态）
        const track = document.createElement('div');
        track.className = 'v2-ruler-track';
        track.setAttribute('aria-hidden', 'true');
        ruler.appendChild(track);

        // 顶层：覆盖在状态轨正上方的可点击/可拖拽滚轮交互层与半透明视口滑块
        const overlay = document.createElement('div');
        overlay.className = 'v2-ruler-overlay';
        overlay.setAttribute('role', 'scrollbar');
        overlay.setAttribute('aria-orientation', 'vertical');
        overlay.setAttribute('aria-label', '代码差异滚轮导航');
        overlay.setAttribute('title', '点击或拖动滚轮快速浏览差异');

        const thumb = document.createElement('div');
        thumb.className = 'v2-ruler-thumb';
        overlay.appendChild(thumb);
        ruler.appendChild(overlay);
        body.appendChild(ruler);

        const leftCells = [...grid.querySelectorAll('.split-cell.left')];
        const total = Math.max(1, leftCells.length);

        const markers = [];
        leftCells.forEach((leftCell, idx) => {
          const rightCell = leftCell.nextElementSibling;
          const isDel = leftCell.classList.contains('deleted');
          const isAdd = rightCell?.classList.contains('added');
          if (!isDel && !isAdd) return;
          const kind = isDel && isAdd ? 'is-mod' : isAdd ? 'is-add' : 'is-del';
          const last = markers[markers.length - 1];
          if (last && last.kind === kind && last.endIdx === idx - 1) {
            last.endIdx = idx;
          } else {
            markers.push({ kind, startIdx: idx, endIdx: idx });
          }
        });

        markers.forEach((m) => {
          const mark = document.createElement('div');
          mark.className = 'v2-ruler-mark ' + m.kind;
          const topPct = (m.startIdx / total) * 100;
          const hPct = Math.max(3.5, ((m.endIdx - m.startIdx + 1) / total) * 100);
          mark.style.top = topPct.toFixed(2) + '%';
          mark.style.height = hPct.toFixed(2) + '%';
          track.appendChild(mark);
        });

        let thumbTopPx = 6;
        let thumbHeightPx = 48;

        function syncThumb() {
          const rect = overlay.getBoundingClientRect();
          const h = Math.max(1, rect.height - 12);
          const sh = Math.max(1, scroller.scrollHeight);
          const ch = scroller.clientHeight;
          if (sh <= ch + 2) {
            thumbHeightPx = Math.max(32, Math.round(h * 0.42));
            thumbTopPx = Math.min(6 + h - thumbHeightPx, Math.max(6, thumbTopPx));
            thumb.style.top = thumbTopPx + 'px';
            thumb.style.height = thumbHeightPx + 'px';
            return;
          }
          thumbHeightPx = Math.max(30, (ch / sh) * h);
          const ratio = scroller.scrollTop / Math.max(1, sh - ch);
          thumbTopPx = 6 + ratio * (h - thumbHeightPx);
          thumb.style.height = thumbHeightPx + 'px';
          thumb.style.top = thumbTopPx + 'px';
        }

        function scrollByOverlayY(clientY, grabOffsetRatio) {
          const rect = overlay.getBoundingClientRect();
          const innerH = Math.max(1, rect.height - 12);
          const travel = Math.max(1, innerH - thumbHeightPx);
          const relY = clientY - rect.top - 6 - grabOffsetRatio * thumbHeightPx;
          const ratio = Math.max(0, Math.min(1, relY / travel));
          const maxScroll = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
          if (maxScroll > 2) {
            scroller.scrollTop = ratio * maxScroll;
          } else {
            thumbTopPx = 6 + ratio * travel;
            thumb.style.top = thumbTopPx + 'px';
            const targetIdx = Math.min(leftCells.length - 1, Math.floor(ratio * leftCells.length));
            leftCells[targetIdx]?.scrollIntoView({ block: 'center', behavior: 'smooth' });
          }
          syncThumb();
        }

        overlay.addEventListener('pointerdown', (ev) => {
          ev.preventDefault();
          overlay.setPointerCapture?.(ev.pointerId);
          overlay.classList.add('is-dragging');
          const rect = overlay.getBoundingClientRect();
          const localY = ev.clientY - rect.top;
          const hitThumb = localY >= thumbTopPx && localY <= thumbTopPx + thumbHeightPx;
          const grabOffsetRatio = hitThumb ? (localY - thumbTopPx) / Math.max(1, thumbHeightPx) : 0.5;
          if (!hitThumb) scrollByOverlayY(ev.clientY, 0.5);
          const onMove = (mEv) => scrollByOverlayY(mEv.clientY, grabOffsetRatio);
          const onUp = () => {
            overlay.classList.remove('is-dragging');
            window.removeEventListener('pointermove', onMove);
            window.removeEventListener('pointerup', onUp);
          };
          window.addEventListener('pointermove', onMove);
          window.addEventListener('pointerup', onUp);
        });

        overlay.addEventListener('wheel', (ev) => {
          ev.preventDefault();
          scroller.scrollTop += ev.deltaY;
          syncThumb();
        }, { passive: false });

        scroller.addEventListener('scroll', syncThumb, { passive: true });
        requestAnimationFrame(syncThumb);
      }

      // 覆写右侧 Stage 渲染：与左侧协调的文件树、子代理状态筛选与真实代理名、原始 JSON 协调语义配色
      const SVG_FOLDER_OPEN = '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M1.8 4.2A1.2 1.2 0 0 1 3 3h2.8l1.4 1.4h5.6a1.2 1.2 0 0 1 1.2 1.2v1H3.6a1.1 1.1 0 0 0-1.06.8L1.8 11.8z" fill="currentColor" fill-opacity="0.12"/><path d="M2.54 7.4h11.06a.9.9 0 0 1 .87 1.13l-1.02 3.6a1.2 1.2 0 0 1-1.15.87H3a1.2 1.2 0 0 1-1.2-1.2V4.2"/></svg>';
      const SVG_FOLDER_CLOSED = '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h2.8l1.4 1.4h5.4A1.2 1.2 0 0 1 14 5.6v6.2a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8z" fill="currentColor" fill-opacity="0.12"/></svg>';
      const SVG_FILE_DELETED = '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.2 2H4.2A1.2 1.2 0 0 0 3 3.2v9.6A1.2 1.2 0 0 0 4.2 14h7.6a1.2 1.2 0 0 0 1.2-1.2V5.8z" fill="currentColor" fill-opacity="0.10"/><path d="M9.2 2v3.8H13"/><path d="m6.2 8.2 3.6 3.6"/><path d="m9.8 8.2-3.6 3.6"/></svg>';

      const V2_SUBAGENT_NAMES = {
        'sa-shell': 'coder',
        'sa-tokens': 'bob',
        'sa-stage': 'reviewer',
        'sa-gateway': 'auditor',
      };
      let v2SubagentFilter = 'all';

      function highlightRawJson(rawText) {
        const escaped = escapeHtml(rawText);
        return escaped.replace(
          /(&quot;(?:\\\\.|[^&]|&(?!quot;))*?&quot;)(\\s*:)?|\\b(true|false)\\b|\\b(null)\\b|(-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?)|([{}\\[\\],:])/g,
          (match, str, colon, bool, nul, num, punct) => {
            if (str) {
              if (colon) return '<span class="v2-jk">' + str + '</span><span class="v2-jp">' + colon + '</span>';
              return '<span class="v2-js">' + str + '</span>';
            }
            if (bool) return '<span class="v2-jb">' + bool + '</span>';
            if (nul) return '<span class="v2-jl">' + nul + '</span>';
            if (num) return '<span class="v2-jn">' + num + '</span>';
            if (punct) return '<span class="v2-jp">' + punct + '</span>';
            return match;
          }
        );
      }

      const origRenderStage = renderStage;
      renderStage = function v2RenderStage(precomputedDiff = null) {
        origRenderStage(precomputedDiff);
        const stageEl = document.getElementById('zone-stage');
        if (!stageEl || stageEl.classList.contains('hidden')) return;

        if (!isStageFileViewerOpen() && state.stageSection === 'files') {
          // 1. 搜索框去掉多余省略号
          const fileSearch = stageEl.querySelector('#stage-file-filter-input');
          if (fileSearch) fileSearch.setAttribute('placeholder', '搜索文件');

          // 2. 筛选栏去掉「代码审查」，仅保留「全部 / 变更」
          stageEl.querySelectorAll('.stage-filter-tabs > button').forEach(btn => {
            const filterKey = btn.getAttribute('data-stage-file-filter');
            if (filterKey !== 'all' && filterKey !== 'changed') {
              btn.remove();
            }
          });

          const treeWrap = stageEl.querySelector('.stage-tree-wrap');
          if (treeWrap) {
            // 目录行：用与左侧目录栏协调的两态线性文件夹，去除多余折叠箭头与黄圆点
            treeWrap.querySelectorAll('.ft-dir-row').forEach(dirRow => {
              const expanded = dirRow.getAttribute('aria-expanded') === 'true';
              const dirIcon = dirRow.querySelector('.ft-dir-icon');
              if (dirIcon) dirIcon.innerHTML = expanded ? SVG_FOLDER_OPEN : SVG_FOLDER_CLOSED;
            });
            // 文件行：统一字号与字重，仅以颜色区分变更状态；删除文件用灰调中划线展示
            treeWrap.querySelectorAll('.ft-file-row').forEach(row => {
              const btn = row.querySelector('[data-open-file]');
              const path = btn?.getAttribute('data-open-file') || '';
              const f = WORKSPACE_FILES[path];
              const ico = row.querySelector('.ft-file-icon');
              if (f) {
                const kind = fileChangeKind(f);
                if (kind === 'deleted') {
                  row.classList.add('v2-change-deleted');
                  if (ico) ico.innerHTML = SVG_FILE_DELETED;
                } else {
                  if (ico) ico.classList.add(extColorClass(f.name));
                  if (kind === 'added') row.classList.add('v2-change-added');
                  else if (kind === 'modified') row.classList.add('v2-change-modified');
                }
              }
            });
          }
        }

        // 子代理详情页：移除不可靠的「第 X 轮」，顶栏与详情卡片同步展示真实子代理名
        if (!isStageFileViewerOpen() && state.stageSection === 'subagents' && state.activeStageSubagentId) {
          const t = typeof activeThread === 'function' ? activeThread() : null;
          const subs = t && Array.isArray(t.subagents) ? t.subagents : [];
          const activeSa = subs.find(s => s.id === state.activeStageSubagentId);
          if (activeSa) {
            const agentName = activeSa.name || V2_SUBAGENT_NAMES[activeSa.id] || activeSa.id || 'agent';
            const detailTitleEl = stageEl.querySelector('.stage-sub-detail-title');
            if (detailTitleEl) {
              detailTitleEl.textContent = agentName;
              detailTitleEl.setAttribute('title', agentName + (activeSa.title ? ' · ' + activeSa.title : ''));
            }
            stageEl.querySelectorAll('.stage-sub-turn').forEach(el => el.remove());
            const statusRow = stageEl.querySelector('.sub-detail-status');
            if (statusRow && !statusRow.querySelector('.v2-sub-agent-name')) {
              const nameSpan = document.createElement('span');
              nameSpan.className = 'v2-sub-agent-name';
              nameSpan.textContent = agentName;
              const dot = statusRow.querySelector('.sub-status-dot');
              if (dot) dot.insertAdjacentElement('afterend', nameSpan);
              else statusRow.prepend(nameSpan);
            }
          }
        }

        // 子代理列表：增加代理状态筛选栏，卡片展示真实代理名（coder / reviewer / bob 等）并去掉「第 X 轮」
        if (!isStageFileViewerOpen() && state.stageSection === 'subagents' && !state.activeStageSubagentId) {
          const t = typeof activeThread === 'function' ? activeThread() : null;
          const subs = t && Array.isArray(t.subagents) ? t.subagents : [];
          const headEl = stageEl.querySelector('.stage-files-head');
          const bodyEl = stageEl.querySelector('.stage-body');
          if (headEl && bodyEl) {
            const runCount = subs.filter(s => s.status === 'running').length;
            const failCount = subs.filter(s => s.status === 'failed' || s.status === 'error').length;
            const filterTabs = [
              { id: 'all', label: '全部' },
              { id: 'running', label: '运行中', count: runCount },
              { id: 'completed', label: '已完成', count: 0 },
              ...(failCount > 0 ? [{ id: 'failed', label: '失败', count: failCount }] : []),
            ];
            if (!headEl.querySelector('.v2-sub-filter-bar')) {
              const bar = document.createElement('div');
              bar.className = 'v2-sub-filter-bar';
              bar.innerHTML =
                '<div class="stage-filter-tabs" role="tablist" aria-label="按子代理状态筛选">' +
                  filterTabs.map(tab =>
                    '<button type="button" role="tab" aria-selected="' + (v2SubagentFilter === tab.id) + '" class="stage-filter-btn ' + (v2SubagentFilter === tab.id ? 'active' : '') + '" data-v2-action="filter-subagents" data-sub-filter="' + tab.id + '">' +
                      '<span>' + tab.label + '</span>' +
                      (tab.count > 0 ? '<span class="v2-sub-count">' + tab.count + '</span>' : '') +
                    '</button>'
                  ).join('') +
                '</div>';
              headEl.appendChild(bar);
            }

            const filteredSubs = subs.filter(sa => {
              if (v2SubagentFilter === 'all') return true;
              if (v2SubagentFilter === 'running') return sa.status === 'running';
              if (v2SubagentFilter === 'completed') return sa.status === 'completed' || sa.status === 'done';
              if (v2SubagentFilter === 'failed') return sa.status === 'failed' || sa.status === 'error';
              return true;
            });

            if (filteredSubs.length) {
              bodyEl.innerHTML = '<div class="stage-sub-wrap">' + filteredSubs.map(sa => {
                const st = typeof subagentStatusMeta === 'function' ? subagentStatusMeta(sa.status) : { cls: 'is-done', label: '已完成' };
                const agentName = sa.name || V2_SUBAGENT_NAMES[sa.id] || sa.id || 'agent';
                const taskDesc = sa.title || sa.summary || '未命名委派任务';
                const clickable = sa.hasHistory !== false;
                const inner =
                  '<div class="stage-sub-top">' +
                    '<span class="v2-sub-name-row">' +
                      '<span class="sub-status-dot ' + st.cls + '"></span>' +
                      harnessIcon(sa.provider || (t && t.provider) || 'codex') +
                      '<span class="v2-sub-agent-name">' + escapeHtml(agentName) + '</span>' +
                    '</span>' +
                    '<span class="v2-sub-state-pill ' + st.cls + '">' + escapeHtml(st.label) + '</span>' +
                  '</div>' +
                  '<div class="v2-sub-task-desc">' + escapeHtml(taskDesc) + '</div>' +
                  (!clickable ? '<div class="stage-sub-note">仅有委派记录，暂无对话</div>' : '');
                return clickable
                  ? '<button type="button" class="stage-sub-card" data-open-subagent="' + escapeHtml(sa.id) + '">' + inner + '</button>'
                  : '<div class="stage-sub-card is-no-history">' + inner + '</div>';
              }).join('') + '</div>';
            } else {
              bodyEl.innerHTML = '<div style="padding:36px 16px;text-align:center;color:var(--text-muted);font-size:12px;">当前状态下暂无子代理</div>';
            }
          }
        }

        // 原始协议 JSON：统一顶栏标题、改为与对话区一致的无衬线清秀字体并应用现代高对比配色
        if (!isStageFileViewerOpen() && state.stageSection === 'raw') {
          const topEl = stageEl.querySelector('.stage-files-top');
          let rawPayloadText = '';
          if (topEl) {
            const copyBtn = topEl.querySelector('[data-copy-text]');
            rawPayloadText = copyBtn?.getAttribute('data-copy-text') || '';
            const copyHtml = copyBtn ? copyBtn.outerHTML : '';
            topEl.className = 'stage-files-top v2-raw-head';
            topEl.innerHTML =
              '<div class="v2-raw-head-left">' +
                '<button type="button" class="stage-refresh-btn" data-stage-back="raw" title="返回上一面板" aria-label="返回上一面板">' + icon('chevron-left', 14) + '</button>' +
                '<span class="sidebar-title">原始 JSON</span>' +
              '</div>' +
              '<div class="stage-files-actions">' + copyHtml + '</div>';
          }
          const preEl = stageEl.querySelector('.stage-body pre');
          if (preEl) {
            const src = rawPayloadText || preEl.textContent || '';
            preEl.className = 'v2-raw-pre';
            preEl.innerHTML = highlightRawJson(src);
          }
        }

        if (isStageFileViewerOpen()) {
          // 顶栏移除非快照时的「实时文件」冗余文案与「只读」装饰文字
          stageEl.querySelectorAll('.file-stage-topbar .file-ro-hint').forEach(el => {
            const txt = el.textContent.trim();
            if (txt === '实时文件' || txt === '只读') el.remove();
          });
          attachDiffRuler(stageEl);
        }
      };

      // 覆写目录浏览器：文案改为「返回」、标题精简为「选择目录」、最近工作区去重消歧
      const origRenderDirBrowserHtml = renderDirBrowserHtml;
      renderDirBrowserHtml = function v2RenderDirBrowserHtml(db) {
        let html = origRenderDirBrowserHtml(db);
        html = html
          .replaceAll('aria-label="选择工作区目录"', 'aria-label="选择目录"')
          .replace('<span>返回新建会话</span>', '<span>返回</span>')
          .replace('<span>选择工作区目录</span>', '<span>选择目录</span>');

        const recent = disambiguateRecentDirs(nsHistoryDirs(db.nodeId));
        if (recent.length) {
          const effectiveTarget = db.selectedPath || db.path;
          const itemsHtml = recent.map(item => {
            const isSel = effectiveTarget === item.path;
            return '<button type="button" class="ns-db-side-item ' + (isSel ? 'active' : '') + '" data-ns-db-jump="' + escapeHtml(item.path) + '" title="' + escapeHtml(item.path) + '">' +
              icon('folder', 12) +
              '<span class="truncate">' + escapeHtml(item.label) + '</span>' +
              '</button>';
          }).join('');
          html = html.replace(
            /(<div class="ns-db-side-title">最近工作区<\\/div>)[\\s\\S]*?(<\\/div>\\s*<\\/aside>)/,
            '$1' + itemsHtml + '$2'
          );
        }
        return html;
      };

      // 重写设置中心「节点连接」页（定稿极简版：添加远程节点 + 合并节点列表且本机置顶第一条，仅保留改名/重连/移除/新增四能力）
      renderSettingsNodes = function v2RenderSettingsNodes() {
        const st = state.settings;
        const all = sortedNodes();
        const localNode = all.find(n => n.kind === 'local') || null;
        const remoteNodes = all.filter(n => n.kind === 'remote');
        const orderedNodes = [...(localNode ? [localNode] : []), ...remoteNodes];

        const renderNameBlock = (n) => {
          const isEditing = st.v2EditingNodeId === n.id;
          if (isEditing) {
            return \`
              <span class="v2-inline-rename">
                <input id="v2-node-rename-input" class="st-input" maxlength="32" value="\${escapeHtml(n.name)}" aria-label="修改节点名称" />
                <button type="button" class="btn-primary" style="height:28px;padding:0 10px;" data-v2-action="save-node-rename" data-node-id="\${escapeHtml(n.id)}">保存</button>
                <button type="button" class="btn-secondary" style="height:28px;padding:0 8px;" data-v2-action="cancel-node-rename">取消</button>
              </span>\`;
          }
          return \`
            <span>\${escapeHtml(nodeShortName(n.id))}</span>
            \${n.kind === 'local' ? '<span class="tree-local-tag">本地</span>' : ''}
            <button type="button" class="v2-edit-icon-btn" data-v2-action="start-node-rename" data-node-id="\${escapeHtml(n.id)}" title="修改节点名称" aria-label="修改节点名称">\${icon('edit', 12)}</button>\`;
        };

        return \`
          <div class="st-pane-inner">
            <div class="st-page-head">
              <div>
                <h3 class="st-title">节点连接</h3>
                <p class="st-desc">管理本机与远程节点。</p>
              </div>
            </div>

            <div class="st-card">
              <div class="st-card-head">
                <span>添加远程节点</span>
                <button type="button" class="v2-demo-link" data-v2-action="demo-pairing" title="使用示例数据预览核对配对弹窗">演示核对弹窗</button>
              </div>
              <div class="st-row-col">
                <input id="v2-inline-pairing-input" type="password" class="st-input mono" autocomplete="off" spellcheck="false" placeholder="在此粘贴短期配对码" aria-label="粘贴配对码" />
                <div class="st-row-sub">粘贴目标节点生成的短期配对码，核对信息后提交等待远端批准。</div>
                \${st.v2PairNotice ? \`<div class="ns-hint error" role="alert">\${icon('alert-triangle', 12)}<span>\${escapeHtml(st.v2PairNotice)}</span></div>\` : ''}
                \${st.v2PairProgress ? \`<div class="ns-hint" role="status" style="color:var(--accent-text);">\${icon('shield', 12)}<span>\${escapeHtml(st.v2PairProgress)}</span></div>\` : ''}
              </div>
            </div>

            <div class="st-card">
              <div class="st-card-head">
                <span>节点列表</span>
                <span class="st-badge muted">共 \${orderedNodes.length} 个</span>
              </div>
              \${orderedNodes.map(n => {
                const isLocal = n.kind === 'local';
                const focused = state.settingsFocusNodeId === n.id;
                const actionsHtml = isLocal
                  ? (n.status === 'disconnected'
                    ? \`<button type="button" class="btn-secondary" data-st-action="reconnect-local">重新连接</button>\`
                    : '')
                  : \`\${n.status === 'disconnected'
                      ? \`<button type="button" class="btn-secondary" data-st-action="probe-remote" data-st-node="\${escapeHtml(n.id)}">重新连接</button>\`
                      : n.status === 'connecting'
                        ? \`<button type="button" class="btn-secondary" disabled>连接中</button>\`
                        : ''}<button type="button" class="btn-danger" data-st-action="confirm-remove-remote" data-st-node="\${escapeHtml(n.id)}">移除</button>\`;
                return \`
                  <div id="st-node-\${escapeHtml(n.id)}" class="st-row \${focused ? 'st-row-highlight' : ''}">
                    <div class="st-row-main">
                      <div class="st-row-title">
                        <span class="status-dot \${nodeDotClass(n.id)}"></span>
                        \${renderNameBlock(n)}
                      </div>
                      \${st.v2EditingNodeId === n.id && st.v2RenameError ? \`<div class="ns-hint error">\${icon('alert-triangle', 12)}<span>\${escapeHtml(st.v2RenameError)}</span></div>\` : ''}
                    </div>
                    \${actionsHtml ? \`<div style="display:flex;align-items:center;gap:6px;flex-shrink:0;">\${actionsHtml}</div>\` : ''}
                  </div>\`;
              }).join('')}
            </div>

            \${st.v2PairPreview ? \`
              <div class="st-confirm-mask" data-v2-action="cancel-pair-modal">
                <div class="st-confirm-card" role="dialog" aria-modal="true" aria-label="核对配对目标" style="max-width:456px;">
                  <div class="modal-head">
                    <span>核对配对目标</span>
                    <button type="button" class="icon-btn" data-v2-action="cancel-pair-modal" aria-label="取消">\${icon('x', 14)}</button>
                  </div>
                  <div class="modal-body" style="gap:10px;">
                    <div class="v2-pair-modal-box">
                      <div>目标节点 <strong class="mono">\${escapeHtml(st.v2PairPreview.nodeId)}</strong></div>
                      <div class="mono">\${escapeHtml(st.v2PairPreview.url)}</div>
                      <div>请与远端核对公钥指纹</div>
                      <div class="st-code-box" style="word-break:break-word;line-height:1.5;">\${escapeHtml(st.v2PairPreview.spkiGrouped)}</div>
                      <div class="v2-pair-expires">有效至 \${escapeHtml(st.v2PairPreview.expiresLabel || '2026/12/20 07:20:00')}</div>
                    </div>
                    <div>
                      <div class="ns-label"><span>节点名称</span></div>
                      <input id="v2-pair-note-input" class="st-input" maxlength="32" value="\${escapeHtml(st.v2PairNote)}" placeholder="选填，留空使用默认名称" autocomplete="off" />
                    </div>
                  </div>
                  <div class="modal-foot">
                    <button type="button" class="btn-secondary" data-v2-action="cancel-pair-modal">取消</button>
                    <button type="button" class="btn-primary" data-v2-action="confirm-pair-modal">确认配对</button>
                  </div>
                </div>
              </div>
            \` : ''}
          </div>\`;
      };

      // 重写设置中心「驱动管理」页与精简详情页
      const origRenderSettingsHarnesses = renderSettingsHarnesses;
      renderSettingsHarnesses = function v2RenderSettingsHarnesses() {
        const st = state.settings;
        const targetNode = state.nodes.find(n => n.kind === 'local') || state.nodes[0];

        if (st.harnessView && st.harnessView.mode === 'edit') {
          const hv = st.harnessView;
          const item = st.harnesses.find(h => h.id === hv.id);
          if (!item) { st.harnessView = null; return renderSettingsHarnesses(); }
          const capsObj = effectiveCaps(targetNode.id, item.id);
          const permModes = capsObj.permissionModes || [];
          const nativeDefaultPermId = permModes.some(p => p.id === capsObj.defaultPermissionMode) ? capsObj.defaultPermissionMode : null;
          const effectivePermId = hv.defaultPermissionMode || nativeDefaultPermId;
          const currentPermObj = permModes.find(p => p.id === effectivePermId) || null;
          const permLabel = currentPermObj ? currentPermObj.label : '未指定';
          const permBtnBadge = currentPermObj && currentPermObj.id !== nativeDefaultPermId && currentPermObj.dangerous ? '高危' : '';
          const permBtnBadgeCls = permBtnBadge ? 'danger' : '';
          const dirty = isHarnessEditDirty(hv, item);
          const isCustom = item.source === 'custom';

          return \`
            <div class="st-pane-inner" data-testid="settings-harness-subview">
              <div class="st-subhead">
                <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
                  <button type="button" class="btn-secondary" data-st-action="back-harness-list">\${icon('arrow-left', 13)}<span>返回</span></button>
                  <span style="display:inline-flex;align-items:center;gap:6px;font-size:14px;font-weight:700;">
                    \${harnessIcon(item.id)}
                    <span>\${escapeHtml(item.displayName)}</span>
                  </span>
                  \${isCustom ? '<span class="st-badge muted">自定义</span>' : ''}
                </div>
              </div>

              <div class="st-card">
                \${isCustom ? \`
                  <div class="st-row-col">
                    <div class="st-row-title">显示名称</div>
                    <input id="st-harness-display-name" class="st-input" value="\${escapeHtml(hv.displayName)}" placeholder="留空使用 \${escapeHtml(item.id)}" />
                  </div>
                \` : ''}
                <div class="st-row-col">
                  <div class="st-row-title">可执行文件路径</div>
                  <input id="st-harness-program" class="st-input mono" value="\${escapeHtml(hv.program)}" placeholder="留空自动从系统 PATH 查找" />
                </div>
                \${isCustom ? \`
                  <div class="st-row-col">
                    <div class="st-row-title">启动参数</div>
                    <input id="st-harness-args" class="st-input mono" value="\${escapeHtml(hv.argsText)}" placeholder="选填，留空不追加参数" />
                  </div>
                \` : ''}
                <div class="st-row">
                  <div class="st-row-main">
                    <div class="st-row-title">默认权限</div>
                    <div class="st-row-sub">新会话默认采用的权限档位。</div>
                  </div>
                  \${permModes.length ? renderSettingsDropdown('harness-perm', permLabel, permModes.map(pm => ({
                    action: 'set-harness-perm',
                    value: pm.id,
                    label: pm.label,
                    badge: pm.dangerous ? '高危' : '',
                    badgeCls: pm.dangerous ? 'danger' : '',
                    active: effectivePermId === pm.id
                  })), { buttonBadge: permBtnBadge, buttonBadgeCls: permBtnBadgeCls }) : '<span class="st-badge muted">无可选档位</span>'}
                </div>
                \${hv.error ? \`
                  <div class="st-row-col">
                    <div class="ns-hint error">\${icon('alert-triangle', 12)}<span>\${escapeHtml(hv.error)}</span></div>
                  </div>
                \` : ''}
                <div class="st-row" style="justify-content:space-between;gap:8px;flex-wrap:wrap;">
                  <div>
                    <span id="st-harness-dirty-badge" class="st-badge warn" \${dirty ? '' : 'hidden'}>有未保存更改</span>
                  </div>
                  <div style="display:flex;align-items:center;gap:8px;margin-left:auto;">
                    <button type="button" id="st-harness-save-btn" class="btn-primary" data-st-action="save-harness-edit" \${dirty ? '' : 'disabled'}>保存</button>
                  </div>
                </div>
              </div>

              \${isCustom ? \`
                <div class="st-card">
                  <div class="st-row">
                    <div class="st-row-main">
                      <div class="st-row-title">移除「\${escapeHtml(item.displayName)}」</div>
                      <div class="st-row-sub">仅从列表移除，不影响本机程序与历史会话。</div>
                    </div>
                    <button type="button" class="btn-danger" data-st-action="confirm-remove-harness" data-st-id="\${escapeHtml(item.id)}">移除</button>
                  </div>
                </div>
              \` : ''}
            </div>\`;
        }

        if (st.harnessView && st.harnessView.mode === 'add') {
          return origRenderSettingsHarnesses();
        }

        const missingHints = st.harnesses.filter(h => !h.readyByNode[targetNode.id]);
        return \`
          <div class="st-pane-inner">
            <div class="st-page-head">
              <div>
                <h3 class="st-title">驱动管理</h3>
                <p class="st-desc">管理驱动启停、程序路径与默认权限。</p>
              </div>
              <div class="st-head-actions">
                <button type="button" class="btn-secondary" data-st-action="reload-harness-env">\${icon('refresh', 12)}<span>刷新环境</span></button>
                <button type="button" class="btn-primary" data-st-action="open-harness-add">
                  \${icon('plus', 12)}
                  <span>添加驱动</span>
                  \${st.newCatalogDetected > 0 ? \`<span class="st-btn-badge" data-testid="harness-new-badge">+\${st.newCatalogDetected}</span>\` : ''}
                </button>
              </div>
            </div>

            <div class="st-card">
              <div class="st-card-head">
                <span>已集成驱动</span>
                <span class="st-badge muted">\${st.harnessReloadedAt ? \`\${escapeHtml(st.harnessReloadedAt)}已刷新\` : \`已启用 \${targetNode.harnesses.length} / \${st.harnesses.length}\`}</span>
              </div>
              \${st.harnesses.map(h => {
                const ready = Boolean(h.readyByNode[targetNode.id]);
                const enabled = targetNode.harnesses.includes(h.id);
                const savedPermission = h.permissionsByNode?.[targetNode.id];
                const permission = effectiveCaps(targetNode.id, h.id).permissionModes.find(pm => pm.id === savedPermission);
                const hasOverride = Boolean(h.customProgram || h.customArgs || savedPermission);
                return \`
                  <div class="st-row">
                    <div class="st-row-main">
                      <div class="st-row-title">
                        \${harnessIcon(h.id)}
                        <span>\${escapeHtml(h.displayName)}</span>
                        <span class="st-badge \${ready ? 'ok' : 'warn'}">\${ready ? \`v\${escapeHtml(h.version)}\` : '未检测到'}</span>
                        \${h.source === 'custom' ? '<span class="st-badge muted">自定义</span>' : ''}
                        \${hasOverride ? '<span class="st-badge accent">已自定义</span>' : ''}
                      </div>
                      \${permission ? \`<div class="st-row-sub">默认权限：\${escapeHtml(permission.label)}</div>\` : ''}
                    </div>
                    <div style="display:flex;align-items:center;gap:10px;flex-shrink:0;">
                      \${renderSettingsSwitch('toggle-harness', enabled, { extraAttr: \`data-st-id="\${escapeHtml(h.id)}"\`, label: \`启停 \${h.displayName}\` })}
                      <button type="button" class="btn-secondary" data-st-action="open-harness-edit" data-st-id="\${escapeHtml(h.id)}">
                        <span>配置</span>
                        \${icon('chevron-right', 12)}
                      </button>
                    </div>
                  </div>\`;
              }).join('')}
            </div>

            \${missingHints.length ? \`
              <div class="st-card">
                <div class="st-card-head"><span>安装指引</span></div>
                \${missingHints.map(h => \`
                  <div class="st-row-col">
                    <div class="st-row-title">\${escapeHtml(h.displayName)}</div>
                    <div class="st-code-box">
                      <span class="truncate">\${escapeHtml(h.installCommand)}</span>
                      <button type="button" class="btn-secondary st-copy-btn" data-copy-text="\${escapeHtml(h.installCommand)}">复制</button>
                    </div>
                  </div>
                \`).join('')}
              </div>
            \` : ''}
          </div>\`;
      };

      // 覆写弹窗渲染：方案 A 一步「导入外部会话」弹窗；新建会话过滤仅在线节点并去冗余提示
      function renderImportExternalModalHtml() {
        const drvId = v2Ext.driverId || 'codex';
        const cat = V2_EXTERNAL_CATALOG[drvId] || V2_EXTERNAL_CATALOG.codex;
        const allRows = cat.supported
          ? [...cat.rows, ...(v2Ext.loadedMoreByDriver[drvId] && cat.extraRow ? [cat.extraRow] : [])]
          : [];
        const availableRows = allRows.filter(r => !v2Ext.importedIds.has(r.id));
        const newlyImported = allRows.filter(r => v2Ext.importedIds.has(r.id));
        const allImported = [...(cat.imported || []), ...newlyImported];
        const hasMore = Boolean(cat.supported && cat.extraRow && !v2Ext.loadedMoreByDriver[drvId]);
        const drvTabs = [
          { id: 'codex', name: 'Codex' },
          { id: 'agy', name: 'Antigravity (agy)' },
          { id: 'pi', name: 'Pi' },
        ];
        const bodyList = !cat.supported
          ? '<div class="v2-imp-alert">当前驱动暂不支持浏览外部会话，可切换其他驱动或直接新建会话。</div>'
          : availableRows.length
            ? availableRows.map(r =>
                '<div class="v2-imp-row">' +
                  '<div class="v2-imp-row-main">' +
                    '<span class="v2-imp-row-title">' + escapeHtml(r.title) + '</span>' +
                    '<span class="v2-imp-row-meta"><span>最近活跃：' + escapeHtml(r.updatedAt) + '</span><span>· ' + r.turns + ' 轮对话</span></span>' +
                  '</div>' +
                  '<button type="button" class="v2-imp-btn-import" data-v2-action="ext-import-direct" data-ext-id="' + escapeHtml(r.id) + '">' + SVG_IMPORT_SESSION + '<span>导入</span></button>' +
                '</div>'
              ).join('')
            : '<div style="padding:24px 12px;text-align:center;color:var(--text-muted);font-size:12px;">当前目录下暂无可导入的外部会话</div>';

        const regHtml = allImported.length
          ? '<div class="v2-imp-reg-box">' +
              '<div class="v2-imp-reg-head">已导入到当前目录</div>' +
              allImported.map(item =>
                '<div class="v2-imp-reg-row"><span class="truncate">' + escapeHtml(item.title) + '</span><span class="v2-imp-reg-badge">已导入</span></div>'
              ).join('') +
            '</div>'
          : '';

        return '<div class="modal-mask" data-v2-action="ext-close-modal">' +
          '<div class="modal-card v2-imp-modal" role="dialog" aria-modal="true" aria-label="导入外部会话">' +
            '<div class="modal-head">' +
              '<span class="modal-title">导入外部会话</span>' +
              '<button type="button" class="icon-btn" data-v2-action="ext-close-modal" aria-label="关闭">' + icon('x', 15) + '</button>' +
            '</div>' +
            '<div class="modal-body" style="display:flex;flex-direction:column;gap:12px;padding:14px 16px;min-height:0;flex:1;">' +
              '<div class="v2-imp-loc">' +
                buildNodeBadgeHtml(v2Ext.nodeId, false) +
                '<span class="mono truncate" style="color:var(--text-secondary);">' + escapeHtml(v2Ext.directory) + '</span>' +
              '</div>' +
              '<div class="v2-imp-drv-tabs" role="tablist" aria-label="按驱动筛选">' +
                drvTabs.map(d =>
                  '<button type="button" role="tab" aria-selected="' + (d.id === drvId) + '" class="v2-imp-drv-tab ' + (d.id === drvId ? 'is-active' : '') + '" data-v2-action="ext-switch-drv" data-drv-id="' + d.id + '">' +
                    harnessIcon(d.id) + '<span>' + escapeHtml(d.name) + '</span>' +
                  '</button>'
                ).join('') +
              '</div>' +
              '<div class="v2-imp-list">' + bodyList + '</div>' +
              (hasMore ? '<div style="display:flex;justify-content:center;"><button type="button" class="v2-imp-btn-ghost" data-v2-action="ext-load-more">加载更多</button></div>' : '') +
              regHtml +
            '</div>' +
            '<div class="modal-foot" style="display:flex;align-items:center;justify-content:space-between;padding:10px 16px;border-top:1px solid var(--border-subtle);">' +
              '<span style="font-size:11.5px;color:var(--text-muted);">导入后将直接加入左侧目录并可继续对话</span>' +
              '<button type="button" class="v2-imp-btn-ghost" data-v2-action="ext-close-modal">关闭</button>' +
            '</div>' +
          '</div>' +
        '</div>';
      }

      // 覆写新建会话下拉定位：工作区历史目录对齐输入框并完整让出下方分支提示行，避免拦腰遮盖上部文字
      const origPositionNsFloatMenu = positionNsFloatMenu;
      positionNsFloatMenu = function v2PositionNsFloatMenu() {
        const f = state.nsForm;
        const menu = document.getElementById('ns-float-menu');
        if (!f || !f.openMenu || !menu) return;
        if (f.openMenu === 'dirHistory') {
          const inp = document.getElementById('new-session-dir');
          const anchorWrap = document.querySelector('#modal-root [data-ns-anchor="dirHistory"]');
          const ref = inp || anchorWrap;
          if (!ref) return;
          const r = ref.getBoundingClientRect();
          const hint = anchorWrap?.nextElementSibling?.classList.contains('ns-hint')
            ? anchorWrap.nextElementSibling
            : null;
          const baseBottom = hint ? hint.getBoundingClientRect().bottom : r.bottom;
          menu.style.left = r.left + 'px';
          menu.style.width = r.width + 'px';
          const h = menu.offsetHeight;
          const below = window.innerHeight - baseBottom - 8;
          menu.style.top = (h > below && r.top > below)
            ? Math.max(8, r.top - h - 4) + 'px'
            : (baseBottom + 4) + 'px';
          return;
        }
        origPositionNsFloatMenu();
      };

      const origRenderModalContent = renderModalContent;
      renderModalContent = function v2RenderModalContent() {
        const root = document.getElementById('modal-root');
        if (state.activeModal === 'import-external' && root) {
          root.classList.remove('hidden');
          root.innerHTML = renderImportExternalModalHtml();
          return;
        }
        origRenderModalContent();
        if (state.activeModal !== 'new-session' || state.dirBrowser) return;
        if (!root) return;

        if (state.nsForm?.openMenu === 'node') {
          root.querySelectorAll('[data-ns-pick="node"][disabled]').forEach(btn => btn.remove());
          root.querySelectorAll('[data-ns-pick="node"] .ns-item-meta').forEach(meta => meta.remove());
        }
        if (state.nsForm?.openMenu === 'model' || state.nsForm?.openMenu === 'perm') {
          root.querySelectorAll('#ns-float-menu [data-ns-value=""]').forEach(btn => btn.remove());
        }
        if (state.nsForm?.openMenu === 'perm') {
          root.querySelectorAll('#ns-float-menu [data-ns-pick="perm"]').forEach(btn => {
            const dangerTag = btn.querySelector('.ns-tag.danger');
            if (!dangerTag) return;
            btn.classList.add('is-danger');
            const main = btn.querySelector('.ns-item-main');
            if (main && !main.querySelector('svg')) {
              main.insertAdjacentHTML('afterbegin', SVG_ALERT_TRI);
              main.classList.add('v2-danger-opt-main');
            }
            dangerTag.outerHTML = '<span class="v2-danger-pill">高危</span>';
          });
        }
        root.querySelectorAll('#ns-model-value .ns-tag, #ns-perm-value .ns-tag').forEach(tagEl => {
          if (tagEl.textContent.trim() === '跟随原生') tagEl.remove();
          else if (tagEl.classList.contains('danger')) tagEl.outerHTML = '<span class="v2-danger-pill">高危</span>';
        });
        const permValDangerBtn = root.querySelector('#ns-perm.is-danger #ns-perm-value');
        if (permValDangerBtn && !permValDangerBtn.querySelector('svg')) {
          permValDangerBtn.insertAdjacentHTML('afterbegin', SVG_ALERT_TRI);
        }
        root.querySelectorAll('.modal-body .ns-hint').forEach(hint => {
          const txt = hint.textContent.trim();
          if (txt === '支持原生续聊') {
            hint.remove();
          } else if (txt.includes('跟随原生')) {
            hint.textContent = txt.replace(/\\s*·\\s*跟随原生/g, '').trim();
          }
        });
        if (state.nsForm?.openMenu && typeof positionNsFloatMenu === 'function') {
          positionNsFloatMenu();
        }
      };

      // 单区域聚焦切片模式下，禁止窄视口抽屉遮罩把目标区置为 inert
      const origSyncResponsiveDrawerMask = syncResponsiveDrawerMask;
      syncResponsiveDrawerMask = function v2SyncResponsiveDrawerMask() {
        if (document.documentElement.hasAttribute('data-solo')) {
          document.getElementById('shell-drawer-mask')?.classList.add('hidden');
          const chat = document.getElementById('zone-chat');
          const sb = document.getElementById('zone-sidebar');
          if (chat) chat.inert = false;
          if (sb) sb.inert = false;
          return;
        }
        origSyncResponsiveDrawerMask();
      };

      // 绑定 V2 新增交互事件
      document.addEventListener('click', (e) => {
        const actEl = e.target.closest('[data-v2-action]');
        if (!actEl) return;
        const act = actEl.getAttribute('data-v2-action');
        const st = state.settings;
        if (act === 'cycle-theme') {
          cycleTheme();
        } else if (act === 'filter-subagents') {
          v2SubagentFilter = actEl.getAttribute('data-sub-filter') || 'all';
          renderStage();
        } else if (act === 'import-dir-session') {
          openImportExternalModal(actEl.getAttribute('data-dir-key') || '');
        } else if (act === 'ext-close-modal') {
          if (actEl.classList.contains('modal-mask') && e.target !== actEl) return;
          state.activeModal = null;
          renderModal();
        } else if (act === 'ext-switch-drv') {
          v2Ext.driverId = actEl.getAttribute('data-drv-id') || 'codex';
          renderModal();
        } else if (act === 'ext-load-more') {
          v2Ext.loadedMoreByDriver[v2Ext.driverId] = true;
          renderModal();
        } else if (act === 'ext-import-direct') {
          const extId = actEl.getAttribute('data-ext-id');
          const cat = V2_EXTERNAL_CATALOG[v2Ext.driverId] || V2_EXTERNAL_CATALOG.codex;
          const allRows = [...cat.rows, ...(cat.extraRow ? [cat.extraRow] : [])];
          const picked = allRows.find(r => r.id === extId);
          if (picked) {
            v2Ext.importedIds.add(picked.id);
            const newId = 'th-imp-' + picked.id;
            if (!state.threads.some(t => t.id === newId)) {
              const drvId = v2Ext.driverId || 'codex';
              state.threads.unshift({
                id: newId,
                nodeId: v2Ext.nodeId || 'local-mac',
                project: (v2Ext.directory || 'Auriga').split('/').pop() || 'Auriga',
                directory: v2Ext.directory || '~/projects/Auriga',
                branch: picked.branch || 'main',
                topology: '原目录',
                provider: drvId,
                model: drvId === 'agy' ? 'gemini-3.1-pro' : 'gpt-5.4',
                effort: 'medium',
                permissionMode: drvId === 'agy' ? 'auto-edit' : 'auto',
                title: picked.title,
                preview: picked.items?.[picked.items.length - 1]?.text || '已导入',
                time: '刚刚',
                activityAt: '2026-12-11T11:29',
                status: 'done',
                pinned: false,
                archived: false,
                subagents: [],
                events: (picked.items || []).map((m, idx) => ({
                  id: 'ev-' + picked.id + '-' + idx,
                  type: m.role === 'user' ? 'user' : 'assistant',
                  dateLabel: '今天',
                  timestamp: '10:15',
                  text: m.text,
                })),
              });
            }
            state.activeThreadId = newId;
            state.activeModal = null;
            renderAll();
            showToast('已导入「' + picked.title + '」，可直接继续对话');
          }
        } else if (act === 'start-node-rename') {
          st.v2EditingNodeId = actEl.getAttribute('data-node-id') || null;
          st.v2RenameError = null;
          renderModal();
          requestAnimationFrame(() => {
            const inp = document.getElementById('v2-node-rename-input');
            if (inp) { inp.focus(); inp.select(); }
          });
        } else if (act === 'cancel-node-rename') {
          st.v2EditingNodeId = null;
          st.v2RenameError = null;
          renderModal();
        } else if (act === 'save-node-rename') {
          const nid = actEl.getAttribute('data-node-id') || st.v2EditingNodeId;
          const inp = document.getElementById('v2-node-rename-input');
          const val = (inp?.value || '').trim();
          if (!val) {
            st.v2RenameError = '节点名称不能为空';
            renderModal();
            return;
          }
          const target = state.nodes.find(n => n.id === nid);
          if (target) target.name = val;
          st.v2EditingNodeId = null;
          st.v2RenameError = null;
          renderAll();
          showToast('已更新节点名称');
        } else if (act === 'demo-pairing') {
          st.v2PairNotice = '';
          st.v2PairProgress = '';
          st.v2PairNote = '';
          const expDate = new Date(Date.now() + 5 * 60 * 1000);
          st.v2PairPreview = {
            nodeId: 'gpu-lab-03',
            url: 'https://gpu-lab-03.internal:9443',
            spkiGrouped: '4C91 8A2F D017 6E53 2B8A 9F40 1D73 5C8E A402 9B61 7E35 C814 3F29 D650 8A17 2E4B',
            expiresLabel: expDate.toLocaleString('zh-CN', { hour12: false }),
          };
          renderModal();
        } else if (act === 'cancel-pair-modal') {
          if (actEl.classList.contains('st-confirm-mask') && e.target !== actEl) return;
          v2PairCode = '';
          st.v2PairPreview = null;
          st.v2PairNote = '';
          renderModal();
        } else if (act === 'confirm-pair-modal') {
          const noteInp = document.getElementById('v2-pair-note-input');
          const note = (noteInp?.value || '').trim();
          const target = st.v2PairPreview;
          st.v2PairPreview = null;
          st.v2PairNotice = '';
          st.v2PairProgress = '等待远端批准（' + (note || target?.nodeId || '远端节点') + '）…';
          v2PairCode = '';
          renderModal();
          showToast('已提交配对请求，等待远端批准');
        }
      });

      document.addEventListener('beforeinput', (e) => {
        if (e.target?.id === 'v2-inline-pairing-input') e.preventDefault();
      });
      document.addEventListener('drop', (e) => {
        if (e.target?.id === 'v2-inline-pairing-input') e.preventDefault();
      });

      document.addEventListener('paste', (e) => {
        if (e.target?.id !== 'v2-inline-pairing-input') return;
        e.preventDefault();
        const raw = (e.clipboardData?.getData('text/plain') || '').trim();
        e.target.value = '';
        const st = state.settings;
        st.v2PairNotice = '';
        st.v2PairProgress = '';
        if (!raw) return;
        const parsed = typeof parseFailClosedPairingCode === 'function' ? parseFailClosedPairingCode(raw) : { ok: false, message: '配对码无效或已过期，请核对完整内容' };
        if (parsed.ok) {
          v2PairCode = raw;
          const prev = parsed.preview || {};
          const expMs = Number(prev.expiresAtMs) || (Date.now() + 5 * 60 * 1000);
          st.v2PairPreview = {
            ...prev,
            expiresLabel: new Date(expMs).toLocaleString('zh-CN', { hour12: false }),
          };
          st.v2PairNote = '';
        } else {
          st.v2PairNotice = parsed.message || '配对码无效或已过期，请核对完整内容';
        }
        renderModal();
      });

      document.addEventListener('input', (e) => {
        if (e.target?.id === 'v2-inline-pairing-input') {
          e.target.value = '';
        } else if (e.target?.id === 'v2-pair-note-input') {
          state.settings.v2PairNote = e.target.value;
        }
      });

      document.addEventListener('keydown', (e) => {
        if (e.target?.id !== 'v2-node-rename-input') return;
        if (e.key === 'Enter') {
          e.preventDefault();
          document.querySelector('[data-v2-action="save-node-rename"]')?.click();
        } else if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          document.querySelector('[data-v2-action="cancel-node-rename"]')?.click();
        }
      });
    })();
`;
