import type { FieldMaterial, RawValue, ViewContentStore } from "./content-store";
import type { ProjectedItem } from "./projection";
import { buildRawIndex, visibleRawText, type RawIndex } from "./raw-inspector-data";
import type { RawJsonDocument } from "./raw-json";

export interface ChildStepDescriptor {
  readonly anchorId: bigint;
  readonly kind: "subagent" | "delegation";
  readonly childSessionIds: readonly string[];
  readonly senderSessionId: string | null;
  readonly promptSummary: string | null;
  readonly titleText: string;
  readonly statusText: string;
}

export interface TimelineChildStepHandle {
  readonly element: HTMLElement;
  update(descriptor: ChildStepDescriptor): void;
  dispose(): void;
}

export interface TimelineChildStepPort {
  mountStep(owner: Document, descriptor: ChildStepDescriptor): TimelineChildStepHandle;
}

export interface ChildStepViewCallbacks {
  readonly onToggle: () => void;
  readonly onSelectChild: (childSessionId: string) => void;
  readonly onTurnsChange: (turns: string) => void;
  readonly onOlder: () => void;
  readonly onNewer: () => void;
}

export interface ChildStepViewState {
  readonly childSessionIds: readonly string[];
  readonly selectedChildId: string | null;
  readonly turns: string;
  readonly expanded: boolean;
  readonly loading: boolean;
  readonly sharedScope: boolean;
  readonly statusText: string | null;
  readonly hasOlder: boolean;
  readonly hasNewer: boolean;
  readonly pageLabel: string | null;
}

export interface ChildStepView {
  readonly element: HTMLElement;
  readonly childHost: HTMLElement;
  currentTurns(): string;
  update(state: ChildStepViewState): void;
  dispose(): void;
}

const TOOL_STATUS_LABELS: Readonly<Record<string, string>> = {
  pending: "等待中",
  in_progress: "执行中",
  running: "执行中",
  requires_action: "等待处理",
  idle: "空闲",
  completed: "已完成",
  failed: "失败",
  cancelled: "已取消",
  closed: "已关闭",
};

function findMember(
  doc: RawJsonDocument,
  index: RawIndex,
  objectToken: number,
  key: string,
): number | null {
  if (doc.tokens[objectToken]?.kind !== "object") return null;
  const members = index.children[objectToken];
  if (members === undefined) return null;
  for (const member of members) {
    if (member.key !== null && doc.stringValue(member.key) === key) {
      return member.value;
    }
  }
  return null;
}

function readStringToken(doc: RawJsonDocument, token: number | null): string | null {
  if (token === null || doc.tokens[token]?.kind !== "string") return null;
  return doc.stringValue(token);
}

function readStringArrayToken(
  doc: RawJsonDocument,
  index: RawIndex,
  token: number | null,
): string[] {
  if (token === null || doc.tokens[token]?.kind !== "array") return [];
  const members = index.children[token] ?? [];
  const out: string[] = [];
  for (const member of members) {
    const val = readStringToken(doc, member.value);
    if (val !== null && val.length > 0) out.push(val);
  }
  return out;
}

function collectRefsFromObject(
  doc: RawJsonDocument,
  index: RawIndex,
  objectToken: number,
  out: string[],
): void {
  for (const arrayKey of ["receiverThreadIds", "childSessionIds"] as const) {
    const token = findMember(doc, index, objectToken, arrayKey);
    out.push(...readStringArrayToken(doc, index, token));
  }
  for (const key of ["sessionId", "childSessionId", "agentThreadId"] as const) {
    const val = readStringToken(doc, findMember(doc, index, objectToken, key));
    if (val !== null && val.length > 0) out.push(val);
  }
  const statesToken = findMember(doc, index, objectToken, "agentsStates");
  if (statesToken !== null && doc.tokens[statesToken]?.kind === "object") {
    for (const member of index.children[statesToken] ?? []) {
      if (member.key !== null) {
        const key = doc.stringValue(member.key);
        if (key.length > 0) out.push(key);
      }
    }
  }
}

function collectRefsFromRawValue(raw: RawValue | null, out: string[]): void {
  if (raw === null || raw.document.tokens.length === 0) return;
  const index = buildRawIndex(raw.document.tokens);
  collectRefsFromObject(raw.document, index, raw.token, out);
}

function collectTextFromRawValue(raw: RawValue | null): string | null {
  if (raw === null) return null;
  const token = raw.document.tokens[raw.token];
  if (token?.kind === "string") return visibleRawText(raw.document.stringValue(raw.token));
  if (token?.kind === "object") {
    const index = buildRawIndex(raw.document.tokens);
    const prompt = readStringToken(raw.document, findMember(raw.document, index, raw.token, "prompt"));
    if (prompt !== null && prompt.length > 0) return visibleRawText(prompt);
    const text = readStringToken(raw.document, findMember(raw.document, index, raw.token, "text"));
    if (text !== null && text.length > 0) return visibleRawText(text);
  }
  return null;
}

function decodeComponentSafe(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function normalizeCandidateId(
  candidate: string,
  senderSessionId: string | null,
  knownSubagents: readonly string[],
): string {
  for (const known of knownSubagents) {
    if (known === candidate) return known;
    const splitAt = known.lastIndexOf(":subagent:");
    if (splitAt >= 0) {
      const tail = known.slice(splitAt + ":subagent:".length);
      if (tail === candidate || decodeComponentSafe(tail) === candidate) {
        return known;
      }
    }
  }
  if (candidate.includes(":subagent:") || senderSessionId === null || senderSessionId.length === 0) {
    return candidate;
  }
  const subAt = senderSessionId.indexOf(":subagent:");
  const encodedRoot = subAt >= 0 ? senderSessionId.slice(0, subAt) : encodeURIComponent(senderSessionId);
  return `${encodedRoot}:subagent:${encodeURIComponent(candidate)}`;
}

function readKnownSubagents(store: ViewContentStore, segmentId: string): string[] {
  const known: string[] = [];
  for (const entry of store.items(segmentId)) {
    if (entry.kind !== "subagent") continue;
    const nameRaw = store.field(entry, "name").primary?.value ?? null;
    if (nameRaw === null) continue;
    const sid = readStringToken(nameRaw.document, nameRaw.token);
    if (sid !== null && sid.length > 0 && !known.includes(sid)) known.push(sid);
  }
  return known;
}

export function formatSubagentStatusText(value: FieldMaterial): string {
  if (value.primary !== null && value.primary.value === null) return "状态片段未收到";
  const raw = value.primary?.value ?? null;
  if (raw === null) return value.knowledge === "knownAbsent" ? "未提供状态" : "未解析状态";
  const tok = raw.document.tokens[raw.token];
  if (tok?.kind === "null") return "未提供状态";
  if (tok?.kind === "string") {
    const str = raw.document.stringValue(raw.token);
    return TOOL_STATUS_LABELS[str] ?? visibleRawText(str);
  }
  if (tok?.kind === "object") {
    const index = buildRawIndex(raw.document.tokens);
    const inner = readStringToken(raw.document, findMember(raw.document, index, raw.token, "state"));
    if (inner !== null) return TOOL_STATUS_LABELS[inner] ?? visibleRawText(inner);
  }
  return "未解析状态";
}

export function extractChildStepDescriptor(
  store: ViewContentStore,
  item: ProjectedItem,
  segmentId: string,
  fallbackParentSessionId: string | null = null,
): ChildStepDescriptor | null {
  if (item.kind !== "subagent" && item.kind !== "delegation") return null;
  const nameRaw = store.field(item, "name").primary?.value ?? null;
  const titleRaw = store.field(item, "title").primary?.value ?? null;
  const metaRaw = store.field(item, "metadata").primary?.value ?? null;
  const inputRaw = store.field(item, "rawInput").primary?.value ?? null;
  const outputRaw = store.field(item, "rawOutput").primary?.value ?? null;
  const contentRaw = store.field(item, "content").primary?.value ?? null;
  const statusMat = store.field(item, "status");

  let senderSessionId: string | null = null;
  const rawDoc = store.rawDocument(item);
  const rawRefs: string[] = [];
  if (rawDoc !== null && rawDoc.tokens[0]?.kind === "object") {
    const docIndex = buildRawIndex(rawDoc.tokens);
    const params = findMember(rawDoc, docIndex, 0, "params");
    if (params !== null) {
      senderSessionId = readStringToken(rawDoc, findMember(rawDoc, docIndex, params, "sessionId"));
      const update = findMember(rawDoc, docIndex, params, "update");
      if (update !== null) {
        const updateSid = readStringToken(rawDoc, findMember(rawDoc, docIndex, update, "sessionId"));
        if (updateSid !== null && updateSid.length > 0) rawRefs.push(updateSid);
      }
    }
  }
  if (senderSessionId === null && inputRaw !== null && inputRaw.document.tokens[inputRaw.token]?.kind === "object") {
    const inputIdx = buildRawIndex(inputRaw.document.tokens);
    senderSessionId = readStringToken(
      inputRaw.document,
      findMember(inputRaw.document, inputIdx, inputRaw.token, "senderThreadId"),
    );
  }
  if (senderSessionId === null) senderSessionId = fallbackParentSessionId;

  if (nameRaw !== null) {
    const nameStr = readStringToken(nameRaw.document, nameRaw.token);
    if (
      nameStr !== null &&
      nameStr.length > 0 &&
      (item.kind === "subagent" || nameStr.includes(":subagent:"))
    ) {
      rawRefs.push(nameStr);
    }
  }
  collectRefsFromRawValue(metaRaw, rawRefs);
  collectRefsFromRawValue(inputRaw, rawRefs);
  collectRefsFromRawValue(outputRaw, rawRefs);

  const knownSubagents = readKnownSubagents(store, segmentId);
  const normalized: string[] = [];
  for (const ref of rawRefs) {
    const resolved = normalizeCandidateId(ref, senderSessionId, knownSubagents);
    if (resolved.length > 0 && !normalized.includes(resolved)) normalized.push(resolved);
  }

  const titleStr = titleRaw !== null ? readStringToken(titleRaw.document, titleRaw.token) : null;
  const titleText = titleStr !== null && titleStr.length > 0
    ? visibleRawText(titleStr)
    : item.kind === "subagent" ? "子会话" : "协作委派";
  const promptSummary = collectTextFromRawValue(inputRaw) ?? collectTextFromRawValue(contentRaw);

  return Object.freeze({
    anchorId: item.anchorId,
    kind: item.kind,
    childSessionIds: Object.freeze(normalized),
    senderSessionId,
    promptSummary,
    titleText,
    statusText: formatSubagentStatusText(statusMat),
  });
}

export function hasUnverifiedChildHint(store: ViewContentStore, item: ProjectedItem): boolean {
  if (item.kind !== "tool") return false;
  for (const fieldName of ["rawInput", "rawOutput", "metadata"] as const) {
    const raw = store.field(item, fieldName).primary?.value ?? null;
    if (raw === null) continue;
    const refs: string[] = [];
    collectRefsFromRawValue(raw, refs);
    if (refs.length > 0) return true;
    const tok = raw.document.tokens[raw.token];
    if (tok !== undefined) {
      const text = raw.document.tokenLexeme(raw.token);
      if (text.includes(":subagent:")) return true;
    }
  }
  return false;
}

export function createChildStepView(
  owner: Document,
  callbacks: ChildStepViewCallbacks,
): ChildStepView {
  const listeners = new AbortController();
  const root = owner.createElement("div");
  root.className = "acp-timeline__child-step";

  const controls = owner.createElement("div");
  controls.className = "acp-timeline__child-controls";

  const receiverSelect = owner.createElement("select");
  receiverSelect.className = "acp-timeline__select";
  receiverSelect.setAttribute("aria-label", "目标子会话");
  receiverSelect.hidden = true;
  receiverSelect.addEventListener(
    "change",
    () => callbacks.onSelectChild(receiverSelect.value),
    { signal: listeners.signal },
  );

  const turnsSelect = owner.createElement("select");
  turnsSelect.className = "acp-timeline__select";
  turnsSelect.setAttribute("aria-label", "子会话每页轮数");
  for (const count of ["5", "10", "20", "50"]) {
    const option = owner.createElement("option");
    option.value = count;
    option.textContent = `每页 ${count} 轮`;
    if (count === "10") option.selected = true;
    turnsSelect.append(option);
  }
  turnsSelect.value = "10";
  turnsSelect.addEventListener(
    "change",
    () => callbacks.onTurnsChange(turnsSelect.value),
    { signal: listeners.signal },
  );

  const toggleBtn = owner.createElement("button");
  toggleBtn.type = "button";
  toggleBtn.className = "acp-timeline__button";
  toggleBtn.textContent = "展开子会话";
  toggleBtn.setAttribute("aria-expanded", "false");
  toggleBtn.addEventListener("click", () => callbacks.onToggle(), { signal: listeners.signal });

  const olderBtn = owner.createElement("button");
  olderBtn.type = "button";
  olderBtn.className = "acp-timeline__button";
  olderBtn.textContent = "更早";
  olderBtn.hidden = true;
  olderBtn.addEventListener("click", () => callbacks.onOlder(), { signal: listeners.signal });

  const newerBtn = owner.createElement("button");
  newerBtn.type = "button";
  newerBtn.className = "acp-timeline__button";
  newerBtn.textContent = "更新";
  newerBtn.hidden = true;
  newerBtn.addEventListener("click", () => callbacks.onNewer(), { signal: listeners.signal });

  controls.append(receiverSelect, turnsSelect, toggleBtn, olderBtn, newerBtn);

  const scopeNotice = owner.createElement("p");
  scopeNotice.className = "acp-timeline__notice acp-timeline__scope-notice";
  scopeNotice.textContent =
    "该委派指向同一子会话完整上下文（未按单次委派切片）；展开与翻页状态彼此独立。";
  scopeNotice.hidden = true;

  const statusNotice = owner.createElement("p");
  statusNotice.className = "acp-timeline__notice";
  statusNotice.setAttribute("role", "status");
  statusNotice.hidden = true;

  const childHost = owner.createElement("div");
  childHost.className = "acp-timeline__child-host";

  root.append(controls, scopeNotice, statusNotice, childHost);

  return {
    element: root,
    childHost,
    currentTurns: (): string => turnsSelect.value,
    update(state: ChildStepViewState): void {
      const options = owner.createDocumentFragment();
      for (const sid of state.childSessionIds) {
        const option = owner.createElement("option");
        option.value = sid;
        const short = sid.includes(":subagent:") ? sid.slice(sid.lastIndexOf(":subagent:") + ":subagent:".length) : sid;
        option.textContent = visibleRawText(decodeComponentSafe(short));
        options.append(option);
      }
      receiverSelect.replaceChildren(options);
      if (state.selectedChildId !== null) receiverSelect.value = state.selectedChildId;
      receiverSelect.hidden = state.childSessionIds.length <= 1;
      receiverSelect.disabled = state.loading;

      turnsSelect.value = state.turns;
      turnsSelect.disabled = state.loading;

      toggleBtn.textContent = state.expanded ? "收起子会话" : "展开子会话";
      toggleBtn.setAttribute("aria-expanded", String(state.expanded));
      toggleBtn.disabled = state.loading || state.childSessionIds.length === 0;

      olderBtn.hidden = !state.expanded;
      newerBtn.hidden = !state.expanded;
      olderBtn.disabled = state.loading || !state.hasOlder;
      newerBtn.disabled = state.loading || !state.hasNewer;

      scopeNotice.hidden = !state.sharedScope;

      const summary = [state.pageLabel, state.statusText].filter(Boolean).join(" · ");
      statusNotice.textContent = summary;
      statusNotice.hidden = summary.length === 0;
    },
    dispose(): void {
      listeners.abort();
      childHost.replaceChildren();
      root.replaceChildren();
      root.remove();
    },
  };
}
