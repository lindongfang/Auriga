import { ManagementRequestError, type ManagementConnection } from "../management/client";
import { sessionDeletePanelSection } from "../management/session-delete-view";
import type {
  LifecycleMaintenanceRunResult,
  LifecycleMaintenanceScope,
  SessionDeleteAuditListResult,
  SessionDeleteExecuteResult,
  SessionDeletePreviewResult,
  SessionDeleteStatusResult,
} from "../management/session-protocol/lifecycle";
import type { IdentityRecord } from "../pairing/identity";
import { randomId128 } from "../protocol/pairing";
import { managementErrorMessage } from "./error-formatting";

export interface SessionDeleteHostPort {
  readonly getManagement: () => ManagementConnection | null;
  readonly getManagementGeneration: () => number;
  readonly getTargetId: () => string | null;
  readonly getSelfClientId: () => string | null;
  readonly getDocument?: () => Document;
  readonly renderDashboard: (record: IdentityRecord, notice?: string, failure?: string) => void;
  readonly formatError?: (error: unknown) => string;
  readonly onSessionDeleted?: (
    targetId: string,
    record: IdentityRecord,
    generation: number,
  ) => void;
}

export class SessionDeleteController {
  readonly #port: SessionDeleteHostPort;

  #busy = false;
  #scopeConfirmed = false;
  #maintenanceScope: LifecycleMaintenanceScope = "all";
  #preview: SessionDeletePreviewResult | null = null;
  #lastExecute: SessionDeleteExecuteResult | null = null;
  #lastStatus: SessionDeleteStatusResult | null = null;
  #lastAudits: SessionDeleteAuditListResult | null = null;
  #lastMaintenance: LifecycleMaintenanceRunResult | null = null;
  #lastRequestId: string | null = null;
  #lastNotice: string | null = null;
  #lastError: string | null = null;

  constructor(port: SessionDeleteHostPort) {
    this.#port = port;
  }

  get preview(): SessionDeletePreviewResult | null {
    return this.#preview;
  }

  get lastExecute(): SessionDeleteExecuteResult | null {
    return this.#lastExecute;
  }

  setScopeConfirmed(checked: boolean): void {
    this.#scopeConfirmed = checked;
  }

  setMaintenanceScope(scope: LifecycleMaintenanceScope): void {
    this.#maintenanceScope = scope;
  }

  reset(): void {
    this.#busy = false;
    this.#scopeConfirmed = false;
    this.#preview = null;
    this.#lastExecute = null;
    this.#lastStatus = null;
    this.#lastAudits = null;
    this.#lastMaintenance = null;
    this.#lastRequestId = null;
    this.#lastNotice = null;
    this.#lastError = null;
  }

  clearTargetDraft(): void {
    this.#scopeConfirmed = false;
    this.#preview = null;
    this.#lastExecute = null;
    this.#lastStatus = null;
    this.#lastNotice = null;
    this.#lastError = null;
  }

  #format(error: unknown): string {
    return (this.#port.formatError ?? managementErrorMessage)(error);
  }

  #finishAction(
    record: IdentityRecord,
    submit: HTMLButtonElement | undefined,
    notice?: string,
    failure?: string,
  ): void {
    // 必须先解除忙状态再重新渲染面板，否则确认复选框与动作按钮会被留在禁用状态。
    this.#busy = false;
    if (submit !== undefined) submit.disabled = false;
    this.#port.renderDashboard(record, notice, failure);
  }

  async previewDelete(
    record: IdentityRecord,
    submit?: HTMLButtonElement,
  ): Promise<SessionDeletePreviewResult | null> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    const targetId = this.#port.getTargetId();
    if (connection === null || targetId === null) {
      if (submit !== undefined) submit.disabled = false;
      this.#lastError = connection === null ? "管理连接尚未认证。" : "请先选择一个已绑定会话目标。";
      this.#port.renderDashboard(record, undefined, this.#lastError);
      return null;
    }
    this.#busy = true;
    this.#scopeConfirmed = false;
    this.#lastExecute = null;
    this.#lastStatus = null;
    this.#lastError = null;
    this.#lastNotice = null;
    try {
      const preview = await connection.previewSessionDelete(targetId);
      if (generation !== this.#port.getManagementGeneration() || this.#port.getManagement() !== connection) {
        return null;
      }
      this.#preview = preview;
      this.#lastNotice = preview.supported
        ? `已获取固定删除范围（共 ${preview.scopeTargets.length} 项），请核对并勾选确认后执行。`
        : preview.reason ?? "当前原生来源不支持固定范围会话删除。";
      this.#finishAction(record, submit, this.#lastNotice);
      return preview;
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastError = `删除预览失败：${this.#format(error)}`;
      this.#finishAction(record, submit, undefined, this.#lastError);
      return null;
    } finally {
      this.#busy = false;
      if (submit !== undefined) submit.disabled = false;
    }
  }

  async executeDelete(
    record: IdentityRecord,
    submit?: HTMLButtonElement,
    requestId = randomId128(),
  ): Promise<SessionDeleteExecuteResult | null> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    const preview = this.#preview;
    if (connection === null || preview === null || !preview.supported || !this.#scopeConfirmed) {
      if (submit !== undefined) submit.disabled = false;
      this.#lastError = preview === null
        ? "请先预览固定删除范围。"
        : !preview.supported
          ? "原生来源不支持安全固定范围删除。"
          : "请先勾选确认本次删除范围。";
      this.#port.renderDashboard(record, undefined, this.#lastError);
      return null;
    }
    this.#busy = true;
    this.#lastRequestId = requestId;
    this.#lastError = null;
    this.#lastNotice = null;
    try {
      const result = await connection.executeSessionDelete(
        {
          targetId: preview.targetId,
          scopeTargets: [...preview.scopeTargets],
          scopeDigest: preview.scopeDigest,
          expectedControlEpoch: preview.control.controllerClientId !== null
            ? preview.control.controlEpoch
            : undefined,
        },
        requestId,
      );
      if (generation !== this.#port.getManagementGeneration() || this.#port.getManagement() !== connection) {
        return null;
      }
      this.#lastExecute = result;
      this.#scopeConfirmed = false;
      this.#preview = null;
      this.#port.onSessionDeleted?.(preview.targetId, record, generation);
      this.#lastNotice = result.operation.auditWarningCode !== null
        ? `原生删除已确认完成并已清除展示快照（告警：${result.operation.auditWarningCode}）。`
        : "原生删除已确认完成，展示快照与实时视图已同步擦除。";
      this.#finishAction(record, submit, this.#lastNotice);
      return result;
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration()) return null;
      if (error instanceof ManagementRequestError && error.code === "delete_scope_changed") {
        this.#preview = null;
        this.#scopeConfirmed = false;
        this.#lastError = "级联范围已变化（外部可能新增了子会话），原授权已作废；请重新预览并确认后再删除。";
      } else if (error instanceof ManagementRequestError && error.code === "delete_outcome_unknown") {
        this.#scopeConfirmed = false;
        this.#lastError = "删除请求已派发但结果未知（超时或断连），已锁定避免重复发包；请点击“查询删除状态”核实。";
      } else {
        this.#lastError = `原生删除未执行或失败：${this.#format(error)}`;
      }
      this.#finishAction(record, submit, undefined, this.#lastError);
      return null;
    } finally {
      this.#busy = false;
      if (submit !== undefined) submit.disabled = false;
    }
  }

  async refreshStatus(
    record: IdentityRecord,
    submit?: HTMLButtonElement,
  ): Promise<SessionDeleteStatusResult | null> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    const operationId = this.#lastExecute?.operation.operationId;
    const requestId = this.#lastRequestId ?? undefined;
    const targetId = this.#port.getTargetId() ?? undefined;
    if (connection === null || (!operationId && !requestId && !targetId)) {
      if (submit !== undefined) submit.disabled = false;
      this.#lastError = connection === null ? "管理连接尚未认证。" : "缺少可查询的操作、请求或会话标识。";
      this.#port.renderDashboard(record, undefined, this.#lastError);
      return null;
    }
    this.#busy = true;
    this.#lastError = null;
    try {
      const status = await connection.getSessionDeleteStatus(
        operationId !== undefined ? { operationId } : requestId !== undefined ? { requestId } : { targetId },
      );
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastStatus = status;
      this.#lastNotice = status.found && status.operation !== null
        ? `当前删除记录阶段：${status.operation.phase}（快照状态：${status.operation.snapshotPurgeState}）。`
        : "未找到匹配的删除操作记录（可能已完成清理并进入墓碑期）。";
      this.#finishAction(record, submit, this.#lastNotice);
      return status;
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastError = `查询删除状态失败：${this.#format(error)}`;
      this.#finishAction(record, submit, undefined, this.#lastError);
      return null;
    } finally {
      this.#busy = false;
      if (submit !== undefined) submit.disabled = false;
    }
  }

  async loadAudits(
    record: IdentityRecord,
    cursor: string | null = null,
    submit?: HTMLButtonElement,
  ): Promise<SessionDeleteAuditListResult | null> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    if (connection === null) {
      if (submit !== undefined) submit.disabled = false;
      return null;
    }
    this.#busy = true;
    this.#lastError = null;
    try {
      const targetId = this.#port.getTargetId() ?? undefined;
      const audits = await connection.listSessionDeleteAudits({
        targetId,
        limit: "20",
        cursor: cursor ?? undefined,
      });
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastAudits = audits;
      this.#lastNotice = `已加载 ${audits.items.length} 条最小删除审计记录。`;
      this.#finishAction(record, submit, this.#lastNotice);
      return audits;
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastError = `加载删除审计失败：${this.#format(error)}`;
      this.#finishAction(record, submit, undefined, this.#lastError);
      return null;
    } finally {
      this.#busy = false;
      if (submit !== undefined) submit.disabled = false;
    }
  }

  async runMaintenance(
    record: IdentityRecord,
    submit?: HTMLButtonElement,
  ): Promise<LifecycleMaintenanceRunResult | null> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    if (connection === null) {
      if (submit !== undefined) submit.disabled = false;
      return null;
    }
    this.#busy = true;
    this.#lastError = null;
    try {
      const report = await connection.runLifecycleMaintenance(this.#maintenanceScope);
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastMaintenance = report;
      this.#lastNotice = `维护完成（scope=${this.#maintenanceScope}）：淘汰快照 ${report.transcriptCachePrunedSessions}，回收上传 ${report.uploadsReclaimed}，元数据墓碑化 ${report.metadataPrune.retiredDeleteCount}。`;
      this.#finishAction(record, submit, this.#lastNotice);
      return report;
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration()) return null;
      this.#lastError = `生命周期维护失败：${this.#format(error)}`;
      this.#finishAction(record, submit, undefined, this.#lastError);
      return null;
    } finally {
      this.#busy = false;
      if (submit !== undefined) submit.disabled = false;
    }
  }

  sessionDeletePanel(record: IdentityRecord): HTMLElement {
    const doc = this.#port.getDocument?.() ?? globalThis.document;
    return sessionDeletePanelSection(
      doc,
      {
        connected: this.#port.getManagement() !== null,
        targetId: this.#port.getTargetId(),
        selfClientId: this.#port.getSelfClientId(),
        busy: this.#busy,
        scopeConfirmed: this.#scopeConfirmed,
        maintenanceScope: this.#maintenanceScope,
        preview: this.#preview,
        lastExecute: this.#lastExecute,
        lastStatus: this.#lastStatus,
        lastAudits: this.#lastAudits,
        lastMaintenance: this.#lastMaintenance,
        lastNotice: this.#lastNotice,
        lastError: this.#lastError,
      },
      {
        onPreview: (btn) => void this.previewDelete(record, btn),
        onToggleConfirm: (checked) => {
          this.setScopeConfirmed(checked);
          this.#port.renderDashboard(record);
        },
        onExecute: (btn) => void this.executeDelete(record, btn),
        onRefreshStatus: (btn) => void this.refreshStatus(record, btn),
        onLoadAudits: (cursor, btn) => void this.loadAudits(record, cursor, btn),
        onMaintenanceScopeChange: (scope) => {
          this.setMaintenanceScope(scope);
        },
        onRunMaintenance: (btn) => void this.runMaintenance(record, btn),
      },
    );
  }
}
