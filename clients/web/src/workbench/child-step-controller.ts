import { ManagementRequestError } from "../management/client";
import type { SessionViewOpened } from "../management/session-protocol";
import { historyTurns, type HistoryPage, type HistoryRequest } from "../management/session-protocol/history";
import { SessionViewDisplay } from "../management/session-view-display";
import type { ViewDataFrame } from "../views/binary";
import {
  createChildStepView,
  type ChildStepDescriptor,
  type ChildStepView,
  type TimelineChildStepHandle,
  type TimelineChildStepPort,
} from "../views/subagent-step";
import { managementErrorMessage } from "./error-formatting";

export interface ChildStepControllerPort {
  readonly getDocument?: () => Document;
  readonly rootSessionId?: string | null;
  readHistoryPage(request: HistoryRequest): Promise<SessionViewOpened>;
  closeSessionView(streamId: string): Promise<unknown>;
  detachSessionStream(streamId: string): void;
  sendSessionViewCredit(streamId: string, packetSequence: bigint): void;
}

interface StepEntry {
  readonly id: symbol;
  readonly parentEntryId: symbol | null;
  readonly owner: Document;
  readonly target: HistoryRequest["target"];
  readonly defaultParentSessionId: string | null;
  readonly view: ChildStepView;
  descriptor: ChildStepDescriptor;
  selectedChildId: string | null;
  countedChildId: string | null;
  turns: string;
  expanded: boolean;
  loading: boolean;
  attempt: number;
  statusText: string | null;
  page: HistoryPage | null;
  display: SessionViewDisplay | null;
  streamId: string | null;
  disposed: boolean;
}

function pageSummary(page: HistoryPage | null): string | null {
  if (page === null) return null;
  if (page.turnStatus === "unprovable") return "无法证明轮次边界";
  if (page.firstTurn !== null && page.lastTurn !== null) {
    return `第 ${page.firstTurn}–${page.lastTurn} / ${page.totalTurns} 轮`;
  }
  return null;
}

function formatChildError(error: unknown): string {
  if (error instanceof ManagementRequestError) {
    if (error.code === "unsupported_capability") return "当前连接暂不支持对该子会话按轮次分页。";
    if (error.code === "not_found") return "目标子会话轮次已不存在。";
    if (error.code === "invalid_stage") return "根会话当前不可中断，请稍后重试或等待完成后展开。";
    if (error.code === "session_tree_unverified") return "未能验证该子会话与父级的从属关系，拒绝跨树访问。";
  }
  return managementErrorMessage(error);
}

export function createSharedChildStepController(
  getConnection: () => {
    readHistoryPage(request: HistoryRequest): Promise<SessionViewOpened>;
    closeSessionView(streamId: string): Promise<unknown>;
    detachSessionStream(streamId: string): void;
    sendSessionViewCredit(streamId: string, packetSequence: bigint): void;
  } | null,
  getDocument: () => Document,
): ChildStepController {
  return new ChildStepController({
    getDocument,
    readHistoryPage: r => getConnection() ? getConnection()!.readHistoryPage(r) : Promise.reject(new Error("not_connected")),
    closeSessionView: id => getConnection()?.closeSessionView(id) ?? Promise.resolve(),
    detachSessionStream: id => getConnection()?.detachSessionStream(id),
    sendSessionViewCredit: (id, seq) => getConnection()?.sendSessionViewCredit(id, seq),
  });
}

/** Owns expanded child/grandchild step timelines and routes their view streams by streamId. */
export class ChildStepController {
  readonly #port: ChildStepControllerPort;
  readonly #entries = new Set<StepEntry>();
  readonly #byStreamId = new Map<string, StepEntry>();
  readonly #sessionRefCounts = new Map<string, number>();
  #rootSessionId: string | null;
  #disposed = false;

  constructor(port: ChildStepControllerPort) {
    this.#port = port;
    this.#rootSessionId = port.rootSessionId ?? null;
  }

  setRootSessionId(rootSessionId: string | null): void {
    this.#rootSessionId = rootSessionId;
  }

  createRootPort(target: HistoryRequest["target"], rootSessionId?: string | null): TimelineChildStepPort {
    if (rootSessionId !== undefined) this.#rootSessionId = rootSessionId;
    return this.#makePort(target, null, null);
  }

  createNestedPort(
    target: HistoryRequest["target"],
    parentSessionId: string,
    _ownerKey?: string,
  ): TimelineChildStepPort {
    return this.#makePort(target, parentSessionId, null);
  }

  acceptViewFrame(frame: ViewDataFrame): boolean {
    const entry = this.#byStreamId.get(frame.streamId);
    if (entry === undefined || entry.disposed || entry.display === null) return false;
    entry.display.accept(frame);
    return true;
  }

  historyInvalidated(streamId: string): boolean {
    const entry = this.#byStreamId.get(streamId);
    if (entry === undefined || entry.disposed) return false;
    entry.statusText = "子会话历史已更新，请重新展开以查看最新内容。";
    this.#renderEntry(entry);
    return true;
  }

  suspendAll(): void {
    for (const entry of [...this.#entries]) {
      entry.attempt++;
      entry.loading = false;
      this.#releaseStream(entry);
      if (entry.expanded) {
        entry.statusText = "连接已中断，已停止子会话实时读取。";
      }
      this.#renderEntry(entry);
    }
  }

  resetAll(): void {
    for (const entry of [...this.#entries]) {
      this.#disposeEntry(entry);
    }
    this.#byStreamId.clear();
    this.#sessionRefCounts.clear();
  }

  disposeAll(): void {
    this.#disposed = true;
    this.resetAll();
  }

  #makePort(
    target: HistoryRequest["target"],
    nestedParentId: string | null,
    parentEntryId: symbol | null,
  ): TimelineChildStepPort {
    return {
      mountStep: (owner: Document, descriptor: ChildStepDescriptor): TimelineChildStepHandle =>
        this.#mountStep(owner, target, nestedParentId, parentEntryId, descriptor),
    };
  }

  #mountStep(
    owner: Document,
    target: HistoryRequest["target"],
    defaultParentSessionId: string | null,
    parentEntryId: symbol | null,
    descriptor: ChildStepDescriptor,
  ): TimelineChildStepHandle {
    let entry!: StepEntry;
    const view = createChildStepView(owner, {
      onToggle: () => void this.#handleToggle(entry),
      onSelectChild: (childId) => void this.#handleSelectChild(entry, childId),
      onTurnsChange: (turns) => void this.#handleTurnsChange(entry, turns),
      onOlder: () => void this.#handleNavigate(entry, "older"),
      onNewer: () => void this.#handleNavigate(entry, "newer"),
    });
    const initialChild = descriptor.childSessionIds[0] ?? null;
    entry = {
      id: Symbol("child-step"),
      parentEntryId,
      owner,
      target,
      defaultParentSessionId,
      view,
      descriptor,
      selectedChildId: initialChild,
      countedChildId: null,
      turns: "10",
      expanded: false,
      loading: false,
      attempt: 0,
      statusText: null,
      page: null,
      display: null,
      streamId: null,
      disposed: false,
    };
    this.#entries.add(entry);
    this.#updateCountedChild(entry, initialChild);
    this.#renderEntry(entry);

    return {
      element: view.element,
      update: (next) => this.#updateStep(entry, next),
      dispose: () => this.#disposeEntry(entry),
    };
  }

  #updateStep(entry: StepEntry, next: ChildStepDescriptor): void {
    if (entry.disposed) return;
    entry.descriptor = next;
    if (
      entry.selectedChildId === null ||
      !next.childSessionIds.includes(entry.selectedChildId)
    ) {
      const nextChild = next.childSessionIds[0] ?? null;
      if (nextChild !== entry.selectedChildId) {
        this.#collapseEntry(entry, false);
        entry.selectedChildId = nextChild;
        this.#updateCountedChild(entry, nextChild);
      }
    }
    this.#renderEntry(entry);
  }

  #updateCountedChild(entry: StepEntry, nextChildId: string | null): void {
    if (entry.countedChildId === nextChildId) return;
    const prev = entry.countedChildId;
    if (prev !== null) {
      const count = (this.#sessionRefCounts.get(prev) ?? 1) - 1;
      if (count <= 0) this.#sessionRefCounts.delete(prev);
      else this.#sessionRefCounts.set(prev, count);
    }
    entry.countedChildId = nextChildId;
    if (nextChildId !== null) {
      this.#sessionRefCounts.set(nextChildId, (this.#sessionRefCounts.get(nextChildId) ?? 0) + 1);
    }
    for (const item of this.#entries) {
      if (item.countedChildId === prev || item.countedChildId === nextChildId) {
        this.#renderEntry(item);
      }
    }
  }

  #resolveParentSession(entry: StepEntry): string | null {
    return (
      entry.defaultParentSessionId ??
      entry.descriptor.senderSessionId ??
      this.#rootSessionId
    );
  }

  async #handleToggle(entry: StepEntry): Promise<void> {
    if (this.#disposed || entry.disposed) return;
    if (entry.expanded) {
      this.#collapseEntry(entry, true);
      return;
    }
    try {
      entry.turns = historyTurns(entry.view.currentTurns());
    } catch {
      entry.statusText = "每页轮数须为 1 至 50 的整数。";
      this.#renderEntry(entry);
      return;
    }
    await this.#openPage(entry, { kind: "first" });
  }

  async #handleSelectChild(entry: StepEntry, childId: string): Promise<void> {
    if (this.#disposed || entry.disposed || childId === entry.selectedChildId) return;
    entry.selectedChildId = childId;
    this.#updateCountedChild(entry, childId);
    if (entry.expanded) {
      await this.#openPage(entry, { kind: "first" });
    } else {
      this.#renderEntry(entry);
    }
  }

  async #handleTurnsChange(entry: StepEntry, rawTurns: string): Promise<void> {
    if (this.#disposed || entry.disposed) return;
    try {
      entry.turns = historyTurns(rawTurns);
    } catch {
      entry.statusText = "每页轮数须为 1 至 50 的整数。";
      this.#renderEntry(entry);
      return;
    }
    if (entry.expanded) {
      await this.#openPage(entry, { kind: "first" });
    } else {
      this.#renderEntry(entry);
    }
  }

  async #handleNavigate(entry: StepEntry, direction: "older" | "newer"): Promise<void> {
    if (this.#disposed || entry.disposed || !entry.expanded || entry.page === null) return;
    const cursor = direction === "older" ? entry.page.olderCursor : entry.page.newerCursor;
    const boundary = direction === "older" ? entry.page.firstTurn : entry.page.lastTurn;
    if (cursor === null || boundary === null) return;
    const coordinate = (BigInt(boundary) + (direction === "older" ? -1n : 1n)).toString();
    await this.#openPage(entry, { kind: "continue", direction, cursor }, coordinate);
  }

  async #openPage(
    entry: StepEntry,
    mode: HistoryRequest["mode"],
    locateTurn?: string,
  ): Promise<void> {
    const child = entry.selectedChildId;
    if (child === null) return;
    const attempt = ++entry.attempt;
    entry.loading = true;
    entry.statusText = "正在加载子会话…";
    this.#renderEntry(entry);

    const parent = this.#resolveParentSession(entry);
    const request: HistoryRequest = {
      target: entry.target,
      child,
      ...(parent !== null && parent.length > 0 ? { parent } : {}),
      turns: entry.turns,
      mode,
    };

    try {
      let opened: SessionViewOpened;
      try {
        opened = await this.#port.readHistoryPage(request);
      } catch (error) {
        if (attempt !== entry.attempt || entry.disposed || this.#disposed) return;
        if (
          error instanceof ManagementRequestError &&
          error.code === "stale_cursor" &&
          mode.kind === "continue" &&
          locateTurn !== undefined
        ) {
          opened = await this.#port.readHistoryPage({
            ...request,
            mode: { kind: "locate", direction: mode.direction, fromTurn: locateTurn },
          });
        } else {
          throw error;
        }
      }

      if (attempt !== entry.attempt || entry.disposed || this.#disposed) {
        this.#closeRemoteStream(opened.streamId);
        return;
      }
      if (!opened.page) {
        this.#closeRemoteStream(opened.streamId);
        throw new Error("节点未返回子会话分页元数据");
      }

      let nextDisplay: SessionViewDisplay;
      try {
        const nestedPort = this.#makePort(entry.target, child, entry.id);
        nextDisplay = new SessionViewDisplay(entry.owner, opened, {
          credit: (streamId, seq) => this.#port.sendSessionViewCredit(streamId, seq),
          detach: (streamId) => this.#port.detachSessionStream(streamId),
          childStepPort: nestedPort,
          readFailed: (reason) => {
            if (entry.disposed || entry.streamId !== opened.streamId) return;
            entry.statusText = reason;
            this.#renderEntry(entry);
          },
          snapshotReady: () => {
            if (entry.disposed || entry.streamId !== opened.streamId) return;
            entry.statusText = opened.page?.relocated && opened.page.continuity === "unproven"
              ? "已在最新同步代际中重新定位。"
              : null;
            this.#renderEntry(entry);
          },
        });
      } catch (error) {
        this.#closeRemoteStream(opened.streamId);
        throw error;
      }

      this.#releaseStream(entry);
      entry.streamId = opened.streamId;
      entry.display = nextDisplay;
      entry.page = opened.page;
      entry.expanded = true;
      entry.loading = false;
      entry.statusText = opened.page.relocated && opened.page.continuity === "unproven"
        ? "已在最新同步代际中重新定位。"
        : null;
      this.#byStreamId.set(opened.streamId, entry);
      entry.view.childHost.replaceChildren(nextDisplay.element);
      this.#renderEntry(entry);
      nextDisplay.start();
    } catch (error) {
      if (attempt !== entry.attempt || entry.disposed || this.#disposed) return;
      entry.loading = false;
      entry.statusText = formatChildError(error);
      this.#renderEntry(entry);
    }
  }

  #collapseEntry(entry: StepEntry, rerender: boolean): void {
    entry.attempt++;
    entry.expanded = false;
    entry.loading = false;
    entry.page = null;
    entry.statusText = null;
    this.#disposeChildrenOf(entry.id);
    this.#releaseStream(entry);
    entry.view.childHost.replaceChildren();
    if (rerender) this.#renderEntry(entry);
  }

  #disposeChildrenOf(parentEntryId: symbol): void {
    for (const candidate of [...this.#entries]) {
      if (candidate.parentEntryId === parentEntryId) {
        this.#disposeEntry(candidate);
      }
    }
  }

  #releaseStream(entry: StepEntry): void {
    if (entry.streamId !== null) {
      this.#byStreamId.delete(entry.streamId);
      if (entry.display === null || !entry.display.detached) {
        this.#closeRemoteStream(entry.streamId);
      }
      entry.streamId = null;
    }
    if (entry.display !== null) {
      const display = entry.display;
      entry.display = null;
      display.dispose();
    }
  }

  #closeRemoteStream(streamId: string): void {
    try { this.#port.detachSessionStream(streamId); } catch { /* Best effort detach. */ }
    void this.#port.closeSessionView(streamId).catch(() => undefined);
  }

  #disposeEntry(entry: StepEntry): void {
    if (entry.disposed) return;
    entry.disposed = true;
    entry.attempt++;
    this.#disposeChildrenOf(entry.id);
    this.#releaseStream(entry);
    this.#entries.delete(entry);
    this.#updateCountedChild(entry, null);
    entry.view.dispose();
  }

  #renderEntry(entry: StepEntry): void {
    if (entry.disposed) return;
    const selected = entry.selectedChildId;
    const sharedScope = selected !== null && (this.#sessionRefCounts.get(selected) ?? 0) > 1;
    entry.view.update({
      childSessionIds: entry.descriptor.childSessionIds,
      selectedChildId: selected,
      turns: entry.turns,
      expanded: entry.expanded,
      loading: entry.loading,
      sharedScope,
      statusText: entry.statusText,
      hasOlder: entry.page?.olderCursor !== null && entry.page?.olderCursor !== undefined,
      hasNewer: entry.page?.newerCursor !== null && entry.page?.newerCursor !== undefined,
      pageLabel: pageSummary(entry.page),
    });
  }
}
