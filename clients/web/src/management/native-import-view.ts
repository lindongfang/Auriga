import type { SessionImportResult } from "./session-protocol";

export interface NativeImportViewState {
  readonly connected: boolean;
  readonly manualNativeSessionId: string;
  readonly takeControl: boolean;
  readonly importing: boolean;
  readonly selfClientId: string | null;
  readonly lastResult: SessionImportResult | null;
  readonly lastError: string | null;
}

export interface NativeImportViewCallbacks {
  readonly onTakeControlChange: (checked: boolean) => void;
  readonly onImportManual: (submit: HTMLButtonElement) => void;
  readonly onOpenImportedTarget: (targetId: string, submit: HTMLButtonElement) => void;
}

function el<K extends keyof HTMLElementTagNameMap>(
  owner: Document,
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = owner.createElement(tag);
  if (className !== undefined) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function detail(owner: Document, label: string, value: string): HTMLElement {
  const row = el(owner, "div", "detail-row");
  row.append(
    el(owner, "span", "detail-label", label),
    el(owner, "span", "detail-value", value),
  );
  return row;
}

function status(
  owner: Document,
  text: string,
  tone: "notice" | "error" | "working",
): HTMLElement {
  return el(owner, "p", `status ${tone}`, text);
}

function formatLoadState(state: SessionImportResult["loadState"]): string {
  return state === "loaded_replayable"
    ? "loaded_replayable（支持历史重放）"
    : "loaded_resume_only（仅恢复上下文，无历史重放）";
}

function formatSyncOutcome(outcome: SessionImportResult["syncOutcome"]): string {
  switch (outcome) {
    case "snapshot_resynced":
      return "snapshot_resynced（已从原生来源重放刷新本地快照）";
    case "snapshot_preserved_with_gap":
      return "snapshot_preserved_with_gap（保留既有本地快照并标记缺口）";
    case "cache_uninitialized":
      return "cache_uninitialized（尚未建立本地重放快照）";
  }
}

export function nativeImportPanelSection(
  owner: Document,
  state: NativeImportViewState,
  callbacks: NativeImportViewCallbacks,
): HTMLElement {
  const box = el(owner, "div", "pair-form");
  box.dataset.panel = "native-import";
  box.append(
    el(
      owner,
      "p",
      "field-help",
      "显式纳管将原生会话注册为平台持久化 Target；无 list 能力（!capabilities.list）的来源亦可直接填写 Source Selection 与原生会话 ID 纳管。仅浏览只读视图不会隐式纳管。",
    ),
  );

  const takeControlRow = el(owner, "label", "checkbox-row");
  takeControlRow.htmlFor = "source-import-take-control";
  const checkbox = el(owner, "input");
  checkbox.id = "source-import-take-control";
  checkbox.name = "source-import-take-control";
  checkbox.type = "checkbox";
  checkbox.checked = state.takeControl;
  checkbox.disabled = state.importing;
  checkbox.addEventListener("change", () => {
    callbacks.onTakeControlChange(checkbox.checked);
  });
  const takeControlLabel = el(
    owner,
    "span",
    undefined,
    "纳管时尝试获取初始控制权（他人已持控时不夺权）",
  );
  takeControlRow.append(checkbox, takeControlLabel);

  const importManual = el(owner, "button", "submit", "按原生 ID 显式纳管");
  importManual.type = "button";
  importManual.id = "source-import-manual-btn";
  importManual.disabled = !state.connected || state.importing;
  importManual.addEventListener("click", () => {
    importManual.disabled = true;
    callbacks.onImportManual(importManual);
  });

  box.append(takeControlRow, importManual);

  if (state.lastError !== null) {
    const errLine = status(owner, state.lastError, "error");
    errLine.dataset.importError = "true";
    box.append(errLine);
  }

  if (state.lastResult !== null) {
    const res = state.lastResult;
    const card = el(owner, "article", "device-card");
    card.dataset.panel = "native-import-result";
    card.dataset.loadState = res.loadState;
    card.dataset.syncOutcome = res.syncOutcome;
    card.dataset.historyGap = String(res.historyGap);
    card.dataset.concurrencyAdvisory = res.concurrencyAdvisory;
    card.dataset.isChild = String(res.isChild);
    card.dataset.singleflightJoined = String(res.singleflightJoined);

    const ownerKind =
      res.control.controllerClientId === null
        ? "uncontrolled"
        : state.selfClientId !== null &&
            res.control.controllerClientId === state.selfClientId
          ? "self"
          : "other";
    card.dataset.controlOwner = ownerKind;

    card.append(
      el(owner, "h4", undefined, "最近一次显式纳管结果"),
      detail(owner, "Target ID", res.targetId),
      detail(owner, "Root Target ID", res.rootTargetId),
      detail(owner, "原生会话 ID", res.nativeSessionId),
      detail(owner, "加载状态", formatLoadState(res.loadState)),
      detail(owner, "同步结果", formatSyncOutcome(res.syncOutcome)),
      detail(
        owner,
        "并发合并",
        res.singleflightJoined
          ? "已复用同源并发加载（singleflightJoined=true）"
          : "独立完成（singleflightJoined=false）",
      ),
    );

    if (res.isChild) {
      card.append(
        detail(
          owner,
          "子会话继承",
          `已验证归属主执行树（0 额外容量名额），parentTargetId=${res.parentTargetId ?? "root"}`,
        ),
      );
    }

    if (res.historyGap) {
      const gap = status(
        owner,
        "历史缺口提示：该来源仅支持 resume_only（无标准历史重放），外部历史未能重放补齐；既有本地缓存已保留，后续输出将持续记录。",
        "notice",
      );
      gap.dataset.importHistoryGapWarning = "true";
      card.append(gap);
    }

    const advisoryText =
      res.concurrencyAdvisory === "no_occupancy_detection"
        ? "并发检测提醒：该来源未提供外部占用检测（no_occupancy_detection），同时使用外部 CLI 写入该会话可能导致状态冲突。"
        : "并发检测：来源已启用外部占用检测（occupancy_detection_available）。";
    const advisory = status(
      owner,
      advisoryText,
      res.concurrencyAdvisory === "no_occupancy_detection" ? "notice" : "working",
    );
    advisory.dataset.importConcurrencyAdvisory = res.concurrencyAdvisory;
    card.append(advisory);

    const holderName =
      res.control.controllerDisplayName ?? res.control.controllerClientId;
    const ctrlText =
      ownerKind === "other"
        ? `控制权只读提醒：当前由 ${holderName ?? "其他设备"} 持控（代际 ${res.control.controlEpoch}），本次纳管不会夺取他人控制权。`
        : ownerKind === "self"
          ? `控制权状态：本设备已持有写入控制权（代际 ${res.control.controlEpoch}）。`
          : `控制权状态：当前处于未持控只读观察态（代际 ${res.control.controlEpoch}），可按需接管控制权。`;
    const ctrlLine = status(
      owner,
      ctrlText,
      ownerKind === "other" ? "working" : "notice",
    );
    ctrlLine.dataset.importControlOwner = ownerKind;
    card.append(ctrlLine);

    const openTarget = el(
      owner,
      "button",
      "secondary-button",
      "打开已纳管会话视图",
    );
    openTarget.type = "button";
    openTarget.dataset.importAction = "open-target";
    openTarget.disabled = !state.connected;
    openTarget.addEventListener("click", () => {
      openTarget.disabled = true;
      callbacks.onOpenImportedTarget(res.targetId, openTarget);
    });
    card.append(openTarget);

    box.append(card);
  }

  return box;
}
