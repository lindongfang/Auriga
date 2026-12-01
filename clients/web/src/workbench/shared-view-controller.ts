import { createSharedChildStepController, type ChildStepController } from "./child-step-controller";
import { HistoryPageController } from "./history-page-controller";
import type { IdentityRecord } from "../pairing/identity";
import { ManagementRequestError, type ManagementConnection } from "../management/client";
import type {
  SessionViewOpened,
  SourceLaunchSelectionInput,
} from "../management/session-protocol";
import {
  SessionViewDisplay,
  type ViewDisplayTransport,
} from "../management/session-view-display";
import type { ViewDataFrame } from "../views/binary";
import { managementErrorMessage } from "./error-formatting";

export type SharedViewOpenReason =
  | "first_open"
  | "explicit_refresh"
  | "reopen"
  | "reconnect"
  | "reacquire";

export type SharedViewSpec =
  | { readonly kind: "target"; readonly targetId: string }
  | {
      readonly kind: "source";
      readonly selection: SourceLaunchSelectionInput;
      readonly nativeSessionId: string;
    };

export interface SharedViewDisplayLike {
  readonly streamId: string;
  readonly detached?: boolean;
  readonly element:
    | HTMLElement
    | {
        dataset: Record<string, string>;
        removeAttribute: (key: string) => void;
      };
  start(): void;
  suspend(): void;
  dispose(): void;
  accept?(frame: ViewDataFrame): void;
  beginStagingRebind?(opened: SessionViewOpened, transport: ViewDisplayTransport): boolean;
  historyInvalidated?(id: string): void;
  acceptStagedFrame?(frame: ViewDataFrame): boolean;
  abortStagingRebind?(reason?: string): void;
}

export type SharedViewDisplayFactory = (
  doc: Document,
  opened: SessionViewOpened,
  callbacks: ViewDisplayTransport,
) => SharedViewDisplayLike;

export interface SharedViewHostPort {
  readonly getManagement: () => ManagementConnection | null;
  readonly getManagementGeneration: () => number;
  readonly getInspectedQueueTargetId: () => string | null;
  readonly getSharedViewHost: () => { append: (element: HTMLElement) => void };
  readonly getDocument?: () => Document;
  readonly displayFactory?: SharedViewDisplayFactory;
  readonly persistSourceViewSpec?: (
    selection: SourceLaunchSelectionInput,
    nativeSessionId: string,
  ) => void;
  readonly clearPersistedSourceViewSpec?: () => void;
  readonly renderDashboard: (
    record: IdentityRecord,
    notice?: string,
    failure?: string,
  ) => void;
  readonly formatError?: (error: unknown) => string;
}

export function releaseSharedDisplay(
  display: Pick<SharedViewDisplayLike, "streamId"> & { readonly detached?: boolean },
  connection: {
    detachSessionStream: (streamId: string) => void;
    closeSessionView: (streamId: string) => Promise<unknown>;
  } | null,
): void {
  if (connection === null) return;
  if (display.detached !== true) {
    try {
      connection.detachSessionStream(display.streamId);
    } catch {
      /* Best effort on the original transport. */
    }
  }
  void connection.closeSessionView(display.streamId).catch(() => undefined);
}

export class SharedViewController {
  readonly #port: SharedViewHostPort;

  #openedSessionView: SessionViewOpened | null = null;
  #sharedSessionDisplay: SharedViewDisplayLike | null = null;
  #sharedSessionConnection: ManagementConnection | null = null;
  #sharedViewTargetId: string | null = null;
  #sharedViewSpec: SharedViewSpec | null = null;
  #sharedViewAttempt = 0;
  #sharedViewStaleNotice: string | null = null;
  readonly #staleSharedDisplays = new Set<SharedViewDisplayLike>();
  readonly #children: ChildStepController;

  constructor(port: SharedViewHostPort) {
    this.#port = port;
    this.#children = createSharedChildStepController(
      () => this.#sharedSessionConnection ?? this.#port.getManagement(),
      () => this.#port.getDocument?.() ?? globalThis.document,
    );
  }

  get openedSessionView(): SessionViewOpened | null { return this.#openedSessionView; }
  get sharedSessionDisplay(): SharedViewDisplayLike | null { return this.#sharedSessionDisplay; }
  get sharedSessionConnection(): ManagementConnection | null { return this.#sharedSessionConnection; }
  get sharedViewTargetId(): string | null { return this.#sharedViewTargetId; }
  get sharedViewSpec(): SharedViewSpec | null { return this.#sharedViewSpec; }
  get sharedViewAttempt(): number { return this.#sharedViewAttempt; }
  get sharedViewStaleNotice(): string | null { return this.#sharedViewStaleNotice; }
  get staleSharedDisplays(): ReadonlySet<SharedViewDisplayLike> { return this.#staleSharedDisplays; }

  restoreSharedViewSpec(spec: SharedViewSpec): void {
    this.#sharedViewSpec = spec;
  }

  restorePersistedSourceViewIfIdle(
    loadPersisted: () => Extract<SharedViewSpec, { readonly kind: "source" }> | null,
    inspectedQueueTargetId: string | null,
  ): Extract<SharedViewSpec, { readonly kind: "source" }> | null {
    if (
      this.#sharedViewSpec === null &&
      this.#sharedViewTargetId === null &&
      inspectedQueueTargetId === null
    ) {
      const persisted = loadPersisted();
      if (persisted !== null) {
        this.#sharedViewSpec = persisted;
        return persisted;
      }
    }
    return null;
  }

  historyInvalidated(id: string): void {
    if (!this.#children.historyInvalidated(id)) this.#sharedSessionDisplay?.historyInvalidated?.(id);
  }

  acceptViewFrame(frame: ViewDataFrame): boolean {
    if (this.#children.acceptViewFrame(frame)) return true;
    if (this.#sharedSessionDisplay !== null) {
      if (this.#sharedSessionDisplay.acceptStagedFrame?.(frame) === true) {
        return true;
      }
      if (frame.streamId === this.#sharedSessionDisplay.streamId) {
        this.#sharedSessionDisplay.accept?.(frame);
        return true;
      }
    }
    return false;
  }

  suspendSharedView(): void {
    ++this.#sharedViewAttempt;
    this.#children.suspendAll();
    this.#sharedSessionDisplay?.suspend();
  }

  disposeSharedViews(): void {
    ++this.#sharedViewAttempt;
    this.#children.resetAll();
    this.#sharedViewTargetId = null;
    if (this.#sharedSessionDisplay !== null) {
      releaseSharedDisplay(this.#sharedSessionDisplay, this.#sharedSessionConnection);
      this.#sharedSessionDisplay.dispose();
    }
    for (const stale of this.#staleSharedDisplays) stale.dispose();
    this.#staleSharedDisplays.clear();
    this.#sharedSessionDisplay = null;
    this.#sharedSessionConnection = null;
    this.#openedSessionView = null;
  }

  clearSharedSourceViewSpec(): void {
    this.#sharedViewSpec = null;
    this.#sharedViewStaleNotice = null;
    this.#port.clearPersistedSourceViewSpec?.();
  }

  async openTargetSharedView(
    record: IdentityRecord,
    targetId: string,
    submit: HTMLButtonElement | null,
    reason: SharedViewOpenReason = "first_open",
  ): Promise<void> {
    this.clearSharedSourceViewSpec();
    this.#sharedViewSpec = { kind: "target", targetId };
    this.#sharedViewStaleNotice = null;
    await this.openSharedSessionView(record, targetId, submit, reason);
  }

  async closeTargetSharedView(
    record: IdentityRecord,
    opened: SessionViewOpened,
    submit: HTMLButtonElement,
  ): Promise<void> {
    if (this.#sharedViewSpec?.kind === "target") {
      this.#sharedViewSpec = null;
      this.#sharedViewStaleNotice = null;
    }
    await this.closeSharedSessionView(record, opened, submit);
  }

  #instantiateDisplay(
    record: IdentityRecord,
    opened: SessionViewOpened,
    connection: ManagementConnection,
    clearStaleOnSnapshot: boolean,
    turns?: string,
  ): SharedViewDisplayLike {
    const factory =
      this.#port.displayFactory ??
      ((doc, openedView, callbacks) =>
        new SessionViewDisplay(doc, openedView, callbacks));
    const doc = this.#port.getDocument?.() ?? globalThis.document;
    const spec = this.#sharedViewSpec;
    const childTarget = spec?.kind === "target" ? { kind: "target" as const, targetId: spec.targetId }
      : spec?.kind === "source" ? { kind: "source" as const, selection: spec.selection, nativeSessionId: spec.nativeSessionId } : undefined;
    const childStepPort = childTarget ? this.#children.createRootPort(childTarget, spec?.kind === "source" ? spec.nativeSessionId : null) : undefined;
    let display!: SharedViewDisplayLike;
    let history: HistoryPageController | undefined;
    display = factory(doc, opened, {
      childStepPort,
      turnStarted: turn => history?.turnStarted(turn),
      credit: (streamId, sequence) =>
        connection.sendSessionViewCredit(streamId, sequence),
      detach: (streamId) => connection.detachSessionStream(streamId),
      reopenRequested: full => {
        if (this.#sharedSessionDisplay !== display) return;
        const spec = this.#sharedViewSpec;
        const page = full ? null : turns ? { turns } : {};
        if (opened.page && spec?.kind === "target") {
          void this.openSharedSessionView(record, spec.targetId, null, "reopen", page);
        } else if (opened.page && spec?.kind === "source") {
          void this.openSharedSourceView(record, spec.selection, spec.nativeSessionId, null, "reopen", page);
        } else void this.rebindSharedView(record, opened);
      },
      retrySyncRequested: () => {
        if (this.#sharedSessionDisplay !== display) return;
        const spec = this.#sharedViewSpec;
        if (spec?.kind === "target") {
          return this.openSharedSessionView(record, spec.targetId, null, "explicit_refresh", turns ? { turns } : {});
        } else if (spec?.kind === "source") {
          return this.openSharedSourceView(record, spec.selection, spec.nativeSessionId, null, "explicit_refresh", turns ? { turns } : {});
        }
      },
      snapshotReady: () => {
        if (this.#sharedSessionDisplay !== display) return;
        if (clearStaleOnSnapshot) {
          if ("removeAttribute" in display.element) {
            display.element.removeAttribute("data-stale");
          }
          this.#sharedViewStaleNotice = null;
        }
        for (const stale of this.#staleSharedDisplays) stale.dispose();
        this.#staleSharedDisplays.clear();
      },
    });
    if (!opened.page || !spec || !(display instanceof SessionViewDisplay)) return display;
    let root = display;
    let retired = false;
    const reload = (windowTurns?: string) => {
      const page = windowTurns ? { turns: windowTurns } : {};
      if (spec.kind === "target") return this.openSharedSessionView(record, spec.targetId, null, "explicit_refresh", page);
      return this.openSharedSourceView(record, spec.selection, spec.nativeSessionId, null, "explicit_refresh", page);
    };
    const controller = new HistoryPageController(doc, spec, connection, {
      childStepPort,
      credit: (id, seq) => connection.sendSessionViewCredit(id, seq),
      detach: id => connection.detachSessionStream(id),
      reopenRequested: full => {
        const page = full ? null : turns ? { turns } : {};
        if (spec.kind === "target") void this.openSharedSessionView(record, spec.targetId, null, "reopen", page);
        else void this.openSharedSourceView(record, spec.selection, spec.nativeSessionId, null, "reopen", page);
      },
    }, undefined, reload, () => this.#sharedSessionDisplay === display && this.#port.getManagement() === connection && this.#sharedViewSpec === spec, () => {
      retired = true;
      releaseSharedDisplay(root, connection);
      root.dispose();
    }, {
      open: () => spec.kind === "target"
        ? connection.openSessionView(spec.targetId, "explicit_refresh", { turns }, true)
        : connection.openSourceSessionView(spec.selection, spec.nativeSessionId, "explicit_refresh", { turns }, true),
      retrySync: () => reload(turns),
      promote: (latest, latestDisplay) => {
        root = latestDisplay;
        retired = false;
        this.#openedSessionView = latest;
        this.#port.renderDashboard(record, "历史已刷新。");
      },
    });
    history = controller;
    controller.attach(opened, root);
    controller.view.turns.value = turns ?? "";
    display = {
      element: controller.element, get streamId() { return root.streamId; },
      get detached() { return retired || root.detached; },
      start: () => root.start(),
      historyInvalidated: id => controller.invalidate(id),
      accept: frame => root.accept(frame),
      acceptStagedFrame: frame => controller.accept(frame),
      suspend: () => { root.suspend(); controller.suspend(); },
      dispose: () => { controller.dispose(); root.dispose(); },
    };
    return display;
  }

  async openSharedSessionView(
    record: IdentityRecord,
    targetId: string,
    submit: HTMLButtonElement | null,
    reason: SharedViewOpenReason = "first_open",
    page: { turns?: string } | null = {},
  ): Promise<void> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    const attempt = ++this.#sharedViewAttempt;
    this.#sharedViewTargetId = targetId;
    if (connection === null) {
      this.#port.renderDashboard(record, undefined, "管理连接已经关闭，无法打开共享视图。");
      return;
    }
    try {
      const opened = await connection.openSessionView(targetId, reason, page ?? undefined);
      if (
        generation !== this.#port.getManagementGeneration() ||
        this.#port.getManagement() !== connection ||
        attempt !== this.#sharedViewAttempt ||
        this.#sharedViewTargetId !== targetId ||
        this.#port.getInspectedQueueTargetId() !== targetId
      ) {
        releaseSharedDisplay(opened, connection);
        return;
      }
      const previous = this.#sharedSessionDisplay;
      const previousConnection = this.#sharedSessionConnection;
      const previousOpened = this.#openedSessionView;
      let display: SharedViewDisplayLike | null = null;
      try {
        display = this.#instantiateDisplay(record, opened, connection, false, page?.turns);
        this.#sharedSessionDisplay = display;
        this.#sharedSessionConnection = connection;
        this.#openedSessionView = opened;
        this.#port.getSharedViewHost().append(display.element as HTMLElement);
        display.start();
      } catch (error) {
        if (display !== null && this.#sharedSessionDisplay === display) {
          this.#sharedSessionDisplay = previous;
          this.#sharedSessionConnection = previousConnection;
          this.#openedSessionView = previousOpened;
        }
        releaseSharedDisplay(opened, connection);
        display?.dispose();
        throw error;
      }
      if (previous !== null) {
        previous.suspend();
        releaseSharedDisplay(previous, previousConnection);
        this.#staleSharedDisplays.add(previous);
      }
      this.#port.renderDashboard(record, "共享视图已打开，正在读取快照及后续增量。");
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration() || attempt !== this.#sharedViewAttempt) return;
      if (submit !== null) submit.disabled = false;
      this.#handleOpenFailure(record, reason, "共享视图", error);
    }
  }

  async closeSharedSessionView(
    record: IdentityRecord,
    opened: SessionViewOpened,
    submit: HTMLButtonElement,
  ): Promise<void> {
    const connection = this.#sharedSessionConnection;
    const generation = this.#port.getManagementGeneration();
    const display = this.#sharedSessionDisplay;
    if (display === null || display.streamId !== opened.streamId) return;
    const attempt = ++this.#sharedViewAttempt;
    this.#sharedViewTargetId = null;
    this.#sharedSessionDisplay = null;
    this.#sharedSessionConnection = null;
    this.#openedSessionView = null;
    display.dispose();
    for (const stale of this.#staleSharedDisplays) stale.dispose();
    this.#staleSharedDisplays.clear();
    if (connection === null) {
      this.#port.renderDashboard(
        record,
        undefined,
        "本地视图已释放；管理连接已关闭，未确认远端关闭。",
      );
      return;
    }
    try {
      const closed = await connection.closeSessionView(opened.streamId);
      if (
        generation !== this.#port.getManagementGeneration() ||
        attempt !== this.#sharedViewAttempt
      ) {
        return;
      }
      this.#port.renderDashboard(
        record,
        `共享视图已关闭，状态 ${closed.state}，最后确认分块 ${closed.lastCommittedPacket}。`,
      );
    } catch (error) {
      if (
        generation !== this.#port.getManagementGeneration() ||
        attempt !== this.#sharedViewAttempt
      ) {
        return;
      }
      if (!display.detached) {
        try {
          connection.detachSessionStream(opened.streamId);
        } catch {}
      }
      submit.disabled = false;
      const format = this.#port.formatError ?? managementErrorMessage;
      this.#port.renderDashboard(record, undefined, `共享视图关闭未完成：${format(error)}`);
    }
  }

  async rebindSharedView(
    record: IdentityRecord,
    previousOpened: SessionViewOpened,
  ): Promise<void> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    const previous = this.#sharedSessionDisplay;
    const previousConnection = this.#sharedSessionConnection;
    if (
      connection === null ||
      previous === null ||
      previous.streamId !== previousOpened.streamId
    ) {
      return;
    }
    const attempt = ++this.#sharedViewAttempt;
    try {
      const reopened = await connection.rebindSessionView(previousOpened.streamId);
      if (
        generation !== this.#port.getManagementGeneration() ||
        this.#port.getManagement() !== connection ||
        attempt !== this.#sharedViewAttempt ||
        this.#sharedSessionDisplay !== previous
      ) {
        releaseSharedDisplay(reopened, connection);
        return;
      }
      if (previous.beginStagingRebind !== undefined) {
        const stagedTransport: ViewDisplayTransport = {
          credit: (streamId, sequence) =>
            connection.sendSessionViewCredit(streamId, sequence),
          detach: (streamId) => connection.detachSessionStream(streamId),
          reopenRequested: () => {
            void this.rebindSharedView(record, reopened);
          },
          retrySyncRequested: () => {
            const spec = this.#sharedViewSpec;
            if (spec?.kind === "target") {
              void this.openSharedSessionView(record, spec.targetId, null, "explicit_refresh");
            } else if (spec?.kind === "source") {
              void this.openSharedSourceView(
                record,
                spec.selection,
                spec.nativeSessionId,
                null,
                "explicit_refresh",
              );
            }
          },
          snapshotReady: () => {
            if (this.#sharedSessionDisplay !== previous) return;
            this.#sharedSessionConnection = connection;
            this.#openedSessionView = reopened;
            this.#sharedViewStaleNotice = null;
            for (const stale of this.#staleSharedDisplays) stale.dispose();
            this.#staleSharedDisplays.clear();
          },
        };
        if (previous.beginStagingRebind(reopened, stagedTransport)) {
          this.#port.renderDashboard(record, "正在后台准备最新会话快照，准备就绪后将无缝切换。");
          return;
        }
      }
      let display: SharedViewDisplayLike | null = null;
      try {
        display = this.#instantiateDisplay(record, reopened, connection, true);
        this.#sharedSessionDisplay = display;
        this.#sharedSessionConnection = connection;
        this.#openedSessionView = reopened;
        this.#sharedViewStaleNotice = null;
        this.#port.getSharedViewHost().append(display.element as HTMLElement);
        display.start();
      } catch (error) {
        if (display !== null && this.#sharedSessionDisplay === display) {
          this.#sharedSessionDisplay = previous;
          this.#sharedSessionConnection = previousConnection;
          this.#openedSessionView = previousOpened;
        }
        releaseSharedDisplay(reopened, connection);
        display?.dispose();
        throw error;
      }
      previous.suspend();
      this.#staleSharedDisplays.add(previous);
      this.#port.renderDashboard(record, "共享视图已按最新状态重新绑定并刷新。");
    } catch (error) {
      if (
        generation !== this.#port.getManagementGeneration() ||
        attempt !== this.#sharedViewAttempt
      ) {
        return;
      }
      if ("dataset" in previous.element) previous.element.dataset.stale = "true";
      const format = this.#port.formatError ?? managementErrorMessage;
      this.#sharedViewStaleNotice = `共享视图重绑定失败，当前保留旧视图状态：${format(error)}`;
      this.#port.renderDashboard(record, undefined, this.#sharedViewStaleNotice);
    }
  }

  async openSharedSourceView(
    record: IdentityRecord,
    selection: SourceLaunchSelectionInput,
    nativeSessionId: string,
    submit: HTMLButtonElement | null,
    reason: SharedViewOpenReason = "first_open",
    page: { turns?: string } | null = {},
  ): Promise<void> {
    const connection = this.#port.getManagement();
    const generation = this.#port.getManagementGeneration();
    const attempt = ++this.#sharedViewAttempt;
    this.#sharedViewTargetId = null;
    const previousSpec = this.#sharedViewSpec;
    if (previousSpec?.kind !== "source" || previousSpec.selection !== selection || previousSpec.nativeSessionId !== nativeSessionId) {
      this.#sharedViewSpec = { kind: "source", selection, nativeSessionId };
    }
    this.#port.persistSourceViewSpec?.(selection, nativeSessionId);
    if (connection === null) {
      if (submit !== null) submit.disabled = false;
      const keepStale =
        (reason === "reconnect" || reason === "explicit_refresh") &&
        this.#sharedSessionDisplay !== null;
      this.#sharedViewStaleNotice = keepStale
        ? "管理连接已关闭，未能从来源重新校验；当前保留旧缓存视图。"
        : "管理连接已经关闭，无法打开来源只读视图。";
      if (keepStale && this.#sharedSessionDisplay !== null && "dataset" in this.#sharedSessionDisplay.element) {
        this.#sharedSessionDisplay.element.dataset.stale = "true";
      }
      this.#port.renderDashboard(record, undefined, this.#sharedViewStaleNotice);
      return;
    }
    try {
      const opened = await connection.openSourceSessionView(selection, nativeSessionId, reason, page ?? undefined);
      if (
        generation !== this.#port.getManagementGeneration() ||
        this.#port.getManagement() !== connection ||
        attempt !== this.#sharedViewAttempt ||
        this.#sharedViewSpec?.kind !== "source" ||
        this.#sharedViewSpec.nativeSessionId !== nativeSessionId
      ) {
        releaseSharedDisplay(opened, connection);
        return;
      }
      const previous = this.#sharedSessionDisplay;
      const previousConnection = this.#sharedSessionConnection;
      const previousOpened = this.#openedSessionView;
      let display: SharedViewDisplayLike | null = null;
      try {
        display = this.#instantiateDisplay(record, opened, connection, true, page?.turns);
        this.#sharedSessionDisplay = display;
        this.#sharedSessionConnection = connection;
        this.#openedSessionView = opened;
        this.#sharedViewStaleNotice = null;
        this.#port.getSharedViewHost().append(display.element as HTMLElement);
        display.start();
      } catch (error) {
        if (display !== null && this.#sharedSessionDisplay === display) {
          this.#sharedSessionDisplay = previous;
          this.#sharedSessionConnection = previousConnection;
          this.#openedSessionView = previousOpened;
        }
        releaseSharedDisplay(opened, connection);
        display?.dispose();
        throw error;
      }
      if (previous !== null) {
        previous.suspend();
        releaseSharedDisplay(previous, previousConnection);
        this.#staleSharedDisplays.add(previous);
      }
      this.#port.renderDashboard(
        record,
        opened.status.historyIncomplete
          ? "来源只读视图已打开（当前模式仅包含实时连接与有限缓存，无法补全未缓存前文）。"
          : "来源只读视图已打开，正在读取快照及后续增量。",
      );
    } catch (error) {
      if (generation !== this.#port.getManagementGeneration() || attempt !== this.#sharedViewAttempt) return;
      if (submit !== null) submit.disabled = false;
      this.#handleOpenFailure(record, reason, "来源只读视图", error);
    }
  }

  #handleOpenFailure(record: IdentityRecord, reason: SharedViewOpenReason, label: string, error: unknown): void {
    const failureText = (this.#port.formatError ?? managementErrorMessage)(error);
    if (error instanceof ManagementRequestError && error.code === "native_session_not_found") {
      this.disposeSharedViews(); this.clearSharedSourceViewSpec();
      this.#port.renderDashboard(record, undefined, `${label}：${failureText}`); return;
    }
    if ((reason === "reconnect" || reason === "explicit_refresh") && this.#sharedSessionDisplay !== null) {
      if ("dataset" in this.#sharedSessionDisplay.element) this.#sharedSessionDisplay.element.dataset.stale = "true";
      this.#sharedViewStaleNotice = `${label}重新校验失败，当前保留旧视图状态：${failureText}`;
      this.#port.renderDashboard(record, undefined, this.#sharedViewStaleNotice); return;
    }
    if (label.startsWith("来源")) this.clearSharedSourceViewSpec();
    this.#port.renderDashboard(record, undefined, `${label}未打开：${failureText}`);
  }

  async closeSharedSourceView(
    record: IdentityRecord,
    opened: SessionViewOpened,
    submit: HTMLButtonElement,
  ): Promise<void> {
    this.clearSharedSourceViewSpec();
    await this.closeSharedSessionView(record, opened, submit);
  }
}
