import type {
  LifecycleMaintenanceRunResult,
  LifecycleMaintenanceScope,
  SessionDeleteAuditListResult,
  SessionDeleteExecuteResult,
  SessionDeletePreviewResult,
  SessionDeleteStatusResult,
} from "./session-protocol/lifecycle";

export interface SessionDeleteViewState {
  readonly connected: boolean;
  readonly targetId: string | null;
  readonly selfClientId: string | null;
  readonly busy: boolean;
  readonly scopeConfirmed: boolean;
  readonly maintenanceScope: LifecycleMaintenanceScope;
  readonly preview: SessionDeletePreviewResult | null;
  readonly lastExecute: SessionDeleteExecuteResult | null;
  readonly lastStatus: SessionDeleteStatusResult | null;
  readonly lastAudits: SessionDeleteAuditListResult | null;
  readonly lastMaintenance: LifecycleMaintenanceRunResult | null;
  readonly lastNotice: string | null;
  readonly lastError: string | null;
}

export interface SessionDeleteViewCallbacks {
  readonly onPreview: (submit: HTMLButtonElement) => void;
  readonly onToggleConfirm: (checked: boolean) => void;
  readonly onExecute: (submit: HTMLButtonElement) => void;
  readonly onRefreshStatus: (submit: HTMLButtonElement) => void;
  readonly onLoadAudits: (cursor: string | null, submit: HTMLButtonElement) => void;
  readonly onMaintenanceScopeChange: (scope: LifecycleMaintenanceScope) => void;
  readonly onRunMaintenance: (submit: HTMLButtonElement) => void;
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

function capabilityLabel(preview: SessionDeletePreviewResult): string {
  switch (preview.capability) {
    case "verified_fixed_scope":
      return "verified_fixed_scope（已验证固定范围原生删除）";
    case "unverified_scope":
      return "unverified_scope（未提供固定范围守卫，已禁止删除）";
    case "unsupported":
      return "unsupported（原生来源不支持会话删除）";
  }
}

export function sessionDeletePanelSection(
  owner: Document,
  state: SessionDeleteViewState,
  callbacks: SessionDeleteViewCallbacks,
): HTMLElement {
  const section = el(owner, "section", "dashboard-section");
  section.dataset.panel = "session-delete";
  section.append(
    el(owner, "p", "eyebrow", "SESSION LIFECYCLE / DELETE & MAINTENANCE"),
    el(owner, "h2", undefined, "原生会话删除与自有缓存清理"),
    el(
      owner,
      "p",
      "field-help",
      "仅在原生来源显式声明固定级联范围守卫且持控权限一致时允许不可逆原生删除；平台不提供会话隐藏或伪删除。",
    ),
  );

  if (state.lastNotice !== null) {
    section.append(el(owner, "p", "status notice", state.lastNotice));
  }
  if (state.lastError !== null) {
    section.append(el(owner, "p", "status error", state.lastError));
  }

  const actions = el(owner, "div", "actions");
  const previewBtn = el(owner, "button", undefined, "预览固定删除范围");
  previewBtn.type = "button";
  previewBtn.dataset.action = "delete-preview";
  previewBtn.disabled = !state.connected || state.busy || state.targetId === null;
  previewBtn.addEventListener("click", () => callbacks.onPreview(previewBtn));

  const statusBtn = el(owner, "button", "secondary", "查询删除状态");
  statusBtn.type = "button";
  statusBtn.dataset.action = "delete-status";
  statusBtn.disabled = !state.connected || state.busy || (state.targetId === null && state.lastExecute === null);
  statusBtn.addEventListener("click", () => callbacks.onRefreshStatus(statusBtn));

  const auditBtn = el(owner, "button", "secondary", "查看删除审计");
  auditBtn.type = "button";
  auditBtn.dataset.action = "delete-audit-list";
  auditBtn.disabled = !state.connected || state.busy;
  auditBtn.addEventListener("click", () => callbacks.onLoadAudits(null, auditBtn));

  actions.append(previewBtn, statusBtn, auditBtn);
  section.append(actions);

  const preview = state.preview;
  if (preview !== null) {
    const controlledByOther =
      preview.control.controllerClientId !== null &&
      state.selfClientId !== null &&
      preview.control.controllerClientId !== state.selfClientId;
    const canDelete = preview.supported && !controlledByOther && state.connected && !state.busy;

    const previewBox = el(owner, "div", "detail-list");
    previewBox.dataset.deletePreview = preview.targetId;
    previewBox.append(
      detail(owner, "原生能力级别", capabilityLabel(preview)),
      detail(owner, "根原生会话 ID", preview.rootNativeId),
      detail(
        owner,
        "当前控制者",
        preview.control.controllerClientId === null
          ? "无主（空闲未加载可进入排他删除冻结）"
          : `${preview.control.controllerDisplayName ?? preview.control.controllerClientId} (epoch ${preview.control.controlEpoch})`,
      ),
      detail(owner, "固定删除范围", preview.scopeTargets.join(", ")),
      detail(owner, "范围摘要", preview.scopeDigest),
    );
    if (preview.reason !== null) {
      previewBox.append(detail(owner, "限制说明", preview.reason));
    }
    if (preview.scopeTargets.length > 1) {
      previewBox.append(
        el(
          owner,
          "p",
          "status working",
          `级联删除警示：该操作将同时删除父会话及 ${preview.scopeTargets.length - 1} 个确认级联子会话，若外部新增子会话需重新预览确认。`,
        ),
      );
    }
    if (controlledByOther) {
      previewBox.append(
        el(owner, "p", "status error", "当前会话由其他设备持控（只读保护），已禁止发起删除；请先接管或待其释放。"),
      );
    }
    section.append(previewBox);

    const confirmRow = el(owner, "label", "checkbox-row");
    const confirmBox = el(owner, "input");
    confirmBox.type = "checkbox";
    confirmBox.dataset.action = "delete-confirm-checkbox";
    confirmBox.checked = state.scopeConfirmed;
    confirmBox.disabled = !canDelete;
    confirmBox.addEventListener("change", () => callbacks.onToggleConfirm(confirmBox.checked));
    confirmRow.append(
      confirmBox,
      el(owner, "span", undefined, `我已核对固定删除范围（共 ${preview.scopeTargets.length} 项）并确认不可逆删除`),
    );
    section.append(confirmRow);

    const execBtn = el(owner, "button", "danger", "确认执行原生删除");
    execBtn.type = "button";
    execBtn.dataset.action = "delete-execute";
    execBtn.disabled = !canDelete || !state.scopeConfirmed;
    execBtn.addEventListener("click", () => callbacks.onExecute(execBtn));
    section.append(execBtn);
  }

  const op = state.lastExecute?.operation ?? state.lastStatus?.operation ?? null;
  if (op !== null) {
    const opBox = el(owner, "div", "detail-list");
    opBox.dataset.deleteOperation = op.operationId;
    opBox.append(
      detail(owner, "最近操作阶段", op.phase),
      detail(owner, "快照擦除状态", op.snapshotPurgeState),
      detail(owner, "重复请求幂等复用", state.lastExecute?.deduplicated ? "是" : "否"),
    );
    if (op.auditWarningCode !== null) {
      opBox.append(detail(owner, "审计限流告警", op.auditWarningCode));
    }
    section.append(opBox);
  }

  if (state.lastAudits !== null) {
    const auditBox = el(owner, "div", "detail-list");
    auditBox.dataset.panel = "session-delete-audits";
    auditBox.append(
      el(owner, "p", "field-help", `最小删除审计（仅摘要与不透明目标散列，本页 ${state.lastAudits.items.length} 条）`),
    );
    for (const item of state.lastAudits.items) {
      auditBox.append(
        detail(
          owner,
          `${item.recordedAtMs} · ${item.stageOutcome}`,
          `op=${item.operationId} · targets=${item.opaqueTargets.length} · hold=${item.retentionHold ? "30d_hold" : "30d"}`,
        ),
      );
    }
    if (state.lastAudits.nextCursor !== null) {
      const nextCursor = state.lastAudits.nextCursor;
      const moreBtn = el(owner, "button", "secondary", "下一页审计");
      moreBtn.type = "button";
      moreBtn.dataset.action = "delete-audit-next";
      moreBtn.disabled = !state.connected || state.busy;
      moreBtn.addEventListener("click", () => callbacks.onLoadAudits(nextCursor, moreBtn));
      auditBox.append(moreBtn);
    }
    section.append(auditBox);
  }

  const maintRow = el(owner, "div", "actions");
  const scopeSelect = el(owner, "select");
  scopeSelect.dataset.action = "maintenance-scope";
  for (const [val, text] of [
    ["all", "全部安全清理 (all)"],
    ["metadata", "元数据与墓碑清理 (metadata)"],
    ["uploads", "空闲上传清理 (uploads)"],
    ["transcript_cache", "展示快照保留淘汰 (transcript_cache)"],
  ] as const) {
    const opt = el(owner, "option", undefined, text);
    opt.value = val;
    scopeSelect.append(opt);
  }
  scopeSelect.value = state.maintenanceScope;
  scopeSelect.disabled = state.busy;
  scopeSelect.addEventListener("change", () => {
    callbacks.onMaintenanceScopeChange(scopeSelect.value as LifecycleMaintenanceScope);
  });

  const maintBtn = el(owner, "button", "secondary", "运行生命周期维护");
  maintBtn.type = "button";
  maintBtn.dataset.action = "lifecycle-maintenance-run";
  maintBtn.disabled = !state.connected || state.busy;
  maintBtn.addEventListener("click", () => callbacks.onRunMaintenance(maintBtn));
  maintRow.append(scopeSelect, maintBtn);
  section.append(maintRow);

  if (state.lastMaintenance !== null) {
    const m = state.lastMaintenance;
    const maintBox = el(owner, "div", "detail-list");
    maintBox.dataset.panel = "lifecycle-maintenance-summary";
    maintBox.append(
      detail(owner, "缓存淘汰会话", m.transcriptCachePrunedSessions),
      detail(owner, "回收空闲上传", m.uploadsReclaimed),
      detail(owner, "元数据墓碑化", m.metadataPrune.retiredDeleteCount),
    );
    section.append(maintBox);
  }

  return section;
}
