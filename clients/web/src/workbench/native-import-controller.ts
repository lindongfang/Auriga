import type { ManagementConnection } from "../management/client";
import { nativeImportPanelSection } from "../management/native-import-view";
import type {
  SessionImportResult,
  SourceLaunchSelectionInput,
} from "../management/session-protocol";
import type { IdentityRecord } from "../pairing/identity";
import { managementErrorMessage } from "./error-formatting";

export interface NativeImportHostPort {
  readonly getManagement: () => ManagementConnection | null;
  readonly getManagementGeneration: () => number;
  readonly getDocument?: () => Document;
  readonly renderDashboard: (
    record: IdentityRecord,
    notice?: string,
    failure?: string,
  ) => void;
  readonly formatError?: (error: unknown) => string;
  readonly onOpenImportedTarget: (
    record: IdentityRecord,
    targetId: string,
    submit: HTMLButtonElement | null,
    generation: number,
  ) => void;
  readonly onImported?: (
    record: IdentityRecord,
    result: SessionImportResult,
    generation: number,
  ) => void;
}

export class NativeImportController {
  readonly #port: NativeImportHostPort;

  #takeControlDraft = false;
  #importing = false;
  #lastResult: SessionImportResult | null = null;
  #lastError: string | null = null;

  constructor(port: NativeImportHostPort) {
    this.#port = port;
  }

  get takeControlDraft(): boolean {
    return this.#takeControlDraft;
  }

  get lastResult(): SessionImportResult | null {
    return this.#lastResult;
  }

  setTakeControlDraft(checked: boolean): void {
    this.#takeControlDraft = checked;
  }

  reset(): void {
    this.#takeControlDraft = false;
    this.#importing = false;
    this.#lastResult = null;
    this.#lastError = null;
  }

  async importSession(
    record: IdentityRecord,
    selection: SourceLaunchSelectionInput,
    nativeSessionId: string,
    submit?: HTMLButtonElement,
  ): Promise<SessionImportResult | null> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    if (connection === null) {
      if (submit !== undefined) submit.disabled = false;
      this.#port.renderDashboard(record, undefined, "管理连接尚未认证。");
      return null;
    }
    if (nativeSessionId.length === 0) {
      if (submit !== undefined) submit.disabled = false;
      this.#port.renderDashboard(record, undefined, "请输入外部原生会话 ID。");
      return null;
    }
    this.#importing = true;
    this.#lastError = null;
    try {
      const result = await connection.importSession(
        selection,
        nativeSessionId,
        this.#takeControlDraft,
      );
      if (
        generation !== this.#port.getManagementGeneration() ||
        this.#port.getManagement() !== connection
      ) {
        return null;
      }
      this.#importing = false;
      this.#lastResult = result;
      this.#port.onImported?.(record, result, generation);
      const notice = `已显式纳管原生会话：Target ${result.targetId}（${result.loadState} / ${result.syncOutcome}）。`;
      this.#port.renderDashboard(record, notice);
      return result;
    } catch (error) {
      if (
        generation !== this.#port.getManagementGeneration() ||
        this.#port.getManagement() !== connection
      ) {
        return null;
      }
      this.#importing = false;
      const format = this.#port.formatError ?? managementErrorMessage;
      const message = format(error);
      this.#lastError = message;
      if (submit !== undefined) submit.disabled = false;
      this.#port.renderDashboard(record, undefined, `显式纳管失败：${message}`);
      return null;
    }
  }

  renderPanelSection(
    record: IdentityRecord,
    connected: boolean,
    selectionOrGetter:
      | SourceLaunchSelectionInput
      | (() => SourceLaunchSelectionInput),
    manualIdOrGetter: string | (() => string),
  ): HTMLElement {
    const getSelection =
      typeof selectionOrGetter === "function"
        ? selectionOrGetter
        : () => selectionOrGetter;
    const getManualNativeSessionId =
      typeof manualIdOrGetter === "function"
        ? manualIdOrGetter
        : () => manualIdOrGetter;
    const doc = this.#port.getDocument?.() ?? globalThis.document;
    const connection = this.#port.getManagement();
    const selfClientId = connection?.clientId ?? record.clientId ?? null;
    return nativeImportPanelSection(
      doc,
      {
        connected,
        manualNativeSessionId: getManualNativeSessionId(),
        takeControl: this.#takeControlDraft,
        importing: this.#importing,
        selfClientId,
        lastResult: this.#lastResult,
        lastError: this.#lastError,
      },
      {
        onTakeControlChange: (checked) => {
          this.#takeControlDraft = checked;
        },
        onImportManual: (submit) => {
          void this.importSession(
            record,
            getSelection(),
            getManualNativeSessionId(),
            submit,
          );
        },
        onOpenImportedTarget: (targetId, submit) => {
          this.#port.onOpenImportedTarget(
            record,
            targetId,
            submit,
            this.#port.getManagementGeneration(),
          );
        },
      },
    );
  }
}
