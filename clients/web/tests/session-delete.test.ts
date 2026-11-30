import { describe, expect, it, vi } from "vitest";
import { ManagementRequestError, type ManagementConnection } from "../src/management/client";
import { managementRequestErrorMessage } from "../src/management/error-messages";
import { parseManagementFrame } from "../src/management/protocol";
import {
  encodeSessionCommand,
  parseLifecycleMaintenanceRunResult,
  parseSessionCommand,
  parseSessionDeleteAuditListResult,
  parseSessionDeleteExecuteResult,
  parseSessionDeletePreviewResult,
  parseSessionDeleteStatusResult,
  SessionProtocolError,
  type LifecycleMaintenanceRunResult,
  type SessionDeleteAuditListResult,
  type SessionDeleteExecuteResult,
  type SessionDeletePreviewResult,
  type SessionDeleteStatusResult,
  type SourceLaunchSelectionInput,
} from "../src/management/session-protocol";
import type { IdentityRecord } from "../src/pairing/identity";
import { encodeBase64url, type JsonValue } from "../src/protocol/jws";
import { managementErrorMessage } from "../src/workbench/error-formatting";
import { SessionDeleteController } from "../src/workbench/session-delete-controller";
import { SharedViewController } from "../src/workbench/shared-view-controller";
import { TranscriptCacheBanner } from "../src/management/transcript-cache-banner";

function id(byte: number): string {
  return encodeBase64url(new Uint8Array(16).fill(byte));
}

function makeRecord(clientId = id(9)): IdentityRecord {
  return {
    schemaVersion: 1,
    id: "primary",
    origin: "https://node.example.test",
    nodeId: "0123456789abcdef".repeat(4),
    nodePublicKey: id(10),
    clientId,
    publicKey: id(11),
    privateKey: {} as CryptoKey,
    displayName: "SDL Web Client",
    status: "approved",
    pairingId: id(12),
    pendingClaim: null,
    createdAt: 1700000000,
    updatedAt: 1700000000,
  };
}

function sampleSelection(): SourceLaunchSelectionInput {
  return {
    sourceId: id(1),
    harnessId: id(2),
    profileId: id(3),
    profileRevision: "1",
    workspaceId: id(4),
    launchPath: "/workspace/sdl",
  };
}

function samplePreview(overrides: Partial<SessionDeletePreviewResult> = {}): SessionDeletePreviewResult {
  const targetId = overrides.targetId ?? id(20);
  return {
    targetId,
    rootTargetId: targetId,
    sourceId: id(1),
    rootNativeId: "native-root-1",
    supported: true,
    capability: "verified_fixed_scope",
    reason: null,
    scopeTargets: ["native-root-1", "native-root-1:subagent:child-1"],
    scopeDigest: "digest-fixed-1",
    control: {
      targetId,
      rootTargetId: targetId,
      sourceId: id(1),
      rootNativeSessionId: "native-root-1",
      controllerClientId: id(9),
      controllerDisplayName: "SDL Web Client",
      controlEpoch: "3",
    },
    ...overrides,
  };
}

function sampleExecuteResult(overrides: Partial<SessionDeleteExecuteResult> = {}): SessionDeleteExecuteResult {
  return {
    operation: {
      operationId: id(30),
      requestId: id(31),
      actorId: id(9),
      sourceId: id(1),
      rootTargetId: id(20),
      rootNativeId: "native-root-1",
      scopeTargets: ["native-root-1", "native-root-1:subagent:child-1"],
      scopeDigest: "digest-fixed-1",
      phase: "native_confirmed",
      controlEpochChecked: "3",
      nativeOutcomeCode: null,
      snapshotPurgeState: "completed",
      auditWarningCode: null,
      acceptedAtMs: "1700000100000",
      dispatchedAtMs: "1700000100100",
      completedAtMs: "1700000100250",
    },
    control: {
      targetId: id(20),
      rootTargetId: id(20),
      sourceId: id(1),
      rootNativeSessionId: "native-root-1",
      controllerClientId: null,
      controllerDisplayName: null,
      controlEpoch: "4",
    },
    deduplicated: false,
    ...overrides,
  };
}

class StrictDomElement {
  textContent = "";
  className = "";
  id = "";
  name = "";
  htmlFor = "";
  type = "";
  value = "";
  checked = false;
  disabled = false;
  hidden = false;
  dataset: Record<string, string> = {};
  children: StrictDomElement[] = [];
  listeners = new Map<string, Array<(event: unknown) => void>>();

  set innerHTML(_v: string) {
    throw new Error("HTML sink innerHTML is strictly forbidden");
  }
  set outerHTML(_v: string) {
    throw new Error("HTML sink outerHTML is strictly forbidden");
  }
  insertAdjacentHTML(): void {
    throw new Error("HTML sink insertAdjacentHTML is strictly forbidden");
  }
  setAttribute(_k: string, _v: string): void {}
  removeAttribute(_k: string): void {}
  remove(): void {}
  append(...items: Array<StrictDomElement | string>): void {
    for (const item of items) {
      if (typeof item === "string") {
        const node = new StrictDomElement();
        node.textContent = item;
        this.children.push(node);
      } else {
        this.children.push(item);
      }
    }
  }
  replaceChildren(...items: Array<StrictDomElement | string>): void {
    this.children = [];
    this.append(...items);
  }
  addEventListener(event: string, cb: (event: unknown) => void): void {
    const list = this.listeners.get(event) ?? [];
    list.push(cb);
    this.listeners.set(event, list);
  }
  click(): void {
    for (const fn of this.listeners.get("click") ?? []) {
      fn({ preventDefault: () => {} });
    }
  }
  toggleCheck(next: boolean): void {
    this.checked = next;
    for (const fn of this.listeners.get("change") ?? []) {
      fn({ preventDefault: () => {} });
    }
  }
  selectValue(next: string): void {
    this.value = next;
    for (const fn of this.listeners.get("change") ?? []) {
      fn({ preventDefault: () => {} });
    }
  }
}

function createFakeDoc(): Document {
  return {
    createElement: () => new StrictDomElement(),
    createDocumentFragment: () => new StrictDomElement(),
  } as unknown as Document;
}

function collectText(el: StrictDomElement): string {
  return [el.textContent, ...el.children.map(collectText)].join("\n");
}

function findBy(el: StrictDomElement, pred: (node: StrictDomElement) => boolean): StrictDomElement[] {
  const out: StrictDomElement[] = [];
  if (pred(el)) out.push(el);
  for (const c of el.children) out.push(...findBy(c, pred));
  return out;
}

describe("SDL-003 Web session lifecycle protocol codecs and closed error set", () => {
  it("roundtrips all 5 closed lifecycle commands and rejects malformed payloads", () => {
    const valid = [
      { action: "session.delete.preview", payload: { targetId: id(1) } },
      {
        action: "session.delete.execute",
        payload: {
          targetId: id(1),
          scopeTargets: ["root", "root:subagent:c1"],
          scopeDigest: "abc",
          expectedControlEpoch: "18446744073709551615",
        },
      },
      { action: "session.delete.status", payload: { requestId: id(2) } },
      { action: "session.delete.audit.list", payload: { limit: "100", cursor: "cur-1" } },
      { action: "lifecycle.maintenance.run", payload: { scope: "transcript_cache" } },
    ] as const;

    for (const item of valid) {
      const wire = JSON.stringify({
        v: 1,
        type: "command",
        requestId: id(3),
        action: item.action,
        payload: item.payload,
      });
      const parsed = parseSessionCommand(wire);
      expect(parsed.action).toBe(item.action);
      expect(parseSessionCommand(encodeSessionCommand(parsed))).toEqual(parsed);
    }

    const invalid = [
      { action: "session.delete.preview", payload: { targetId: id(1), extra: 1 } },
      { action: "session.delete.execute", payload: { targetId: id(1), scopeTargets: [], scopeDigest: "abc" } },
      { action: "session.delete.execute", payload: { targetId: id(1), scopeTargets: ["a"], scopeDigest: "" } },
      { action: "session.delete.status", payload: {} },
      { action: "session.delete.audit.list", payload: { limit: "0" } },
      { action: "session.delete.audit.list", payload: { limit: "101" } },
      { action: "lifecycle.maintenance.run", payload: { scope: "invalid" } },
      { action: "session.hide", payload: { targetId: id(1) } },
    ];
    for (const bad of invalid) {
      expect(() =>
        parseSessionCommand(
          JSON.stringify({ v: 1, type: "command", requestId: id(4), action: bad.action, payload: bad.payload }),
        ),
      ).toThrow(SessionProtocolError);
    }
  });

  it("parses all 5 strict lifecycle response schemas and rejects unknown fields", () => {
    const preview = samplePreview();
    expect(parseSessionDeletePreviewResult(preview as unknown as JsonValue)).toEqual(preview);
    expect(() =>
      parseSessionDeletePreviewResult({ ...preview, unknown: true } as unknown as JsonValue),
    ).toThrow(SessionProtocolError);

    const executed = sampleExecuteResult();
    expect(parseSessionDeleteExecuteResult(executed as unknown as JsonValue)).toEqual(executed);

    const status: SessionDeleteStatusResult = { found: true, operation: executed.operation };
    expect(parseSessionDeleteStatusResult(status as unknown as JsonValue)).toEqual(status);

    const audits: SessionDeleteAuditListResult = {
      items: [
        {
          recordId: id(40),
          operationId: id(30),
          actorId: id(9),
          sourceId: id(1),
          rootTargetId: id(20),
          opaqueTargets: ["sha256:aaa"],
          scopeDigest: "digest-fixed-1",
          requestDigest: "req-digest-1",
          stageOutcome: "native_confirmed",
          recordedAtMs: "1700000100300",
          retainUntilMs: "1702592100300",
          retentionHold: true,
        },
      ],
      nextCursor: "next-1",
    };
    expect(parseSessionDeleteAuditListResult(audits as unknown as JsonValue)).toEqual(audits);

    const maint: LifecycleMaintenanceRunResult = {
      pendingPurgesChecked: "1",
      pendingPurgesCompleted: "1",
      pendingPurgesFailed: "0",
      transcriptCachePrunedSessions: "2",
      transcriptCacheRemainingBytes: "18446744073709551614",
      uploadsReclaimed: "3",
      auditPrune: {
        removedManagement: "1",
        removedApproval: "0",
        removedDelete: "0",
        remainingTotal: "10",
        auditConstrained: false,
      },
      metadataPrune: {
        retiredInputCount: "4",
        prunedInputOperations: "4",
        retiredDeleteCount: "1",
      },
      auditWarning: null,
    };
    expect(parseLifecycleMaintenanceRunResult(maint as unknown as JsonValue)).toEqual(maint);
  });

  it("parses and translates all 7 lifecycle error codes distinctly", () => {
    const codes = [
      "delete_scope_unverified",
      "delete_scope_changed",
      "delete_in_progress",
      "delete_outcome_unknown",
      "delete_failed_before_dispatch",
      "native_session_not_found",
      "audit_storage_constrained",
    ] as const;
    const msgs = new Set<string>();
    for (const code of codes) {
      const frame = parseManagementFrame(
        JSON.stringify({ v: 1, type: "result", requestId: id(5), ok: false, result: null, error: { code } }),
      );
      expect(frame).toMatchObject({ ok: false, error: { code } });
      const msg = managementRequestErrorMessage(code);
      expect(msg.length).toBeGreaterThan(8);
      expect(managementErrorMessage(new ManagementRequestError(code))).toBe(msg);
      msgs.add(msg);
    }
    expect(msgs.size).toBe(codes.length);
  });
});

describe("SDL-014 SessionDeleteController, pure-DOM delete view, and SharedViewController purge on native_session_not_found", () => {
  it("enforces unsupported/unverified disablement, control ownership protection, confirmation checkbox, scope-changed reset, and unknown outcome safety", async () => {
    const doc = createFakeDoc();
    const record = makeRecord(id(9));
    const renderDashboard = vi.fn();
    const onSessionDeleted = vi.fn();
    const previewRpc = vi.fn();
    const executeRpc = vi.fn();
    const statusRpc = vi.fn();
    const auditRpc = vi.fn();
    const maintRpc = vi.fn();

    const conn = {
      clientId: id(9),
      previewSessionDelete: previewRpc,
      executeSessionDelete: executeRpc,
      getSessionDeleteStatus: statusRpc,
      listSessionDeleteAudits: auditRpc,
      runLifecycleMaintenance: maintRpc,
    } as unknown as ManagementConnection;

    const ctrl = new SessionDeleteController({
      getManagement: () => conn,
      getManagementGeneration: () => 1,
      getTargetId: () => id(20),
      getSelfClientId: () => id(9),
      getDocument: () => doc,
      renderDashboard,
      onSessionDeleted,
    });

    // 1. UnverifiedScope disables confirmation and execute
    previewRpc.mockResolvedValueOnce(
      samplePreview({ supported: false, capability: "unverified_scope", reason: "missing guard" }),
    );
    await ctrl.previewDelete(record);
    let panel = ctrl.sessionDeletePanel(record) as unknown as StrictDomElement;
    let execBtn = findBy(panel, (n) => n.dataset.action === "delete-execute")[0]!;
    let chk = findBy(panel, (n) => n.dataset.action === "delete-confirm-checkbox")[0]!;
    expect(chk.disabled).toBe(true);
    expect(execBtn.disabled).toBe(true);
    expect(collectText(panel)).toContain("unverified_scope");

    // 2. Other client controlling blocks execute cleanly
    previewRpc.mockResolvedValueOnce(
      samplePreview({
        control: {
          ...samplePreview().control,
          controllerClientId: id(99),
          controllerDisplayName: "Other Device",
        },
      }),
    );
    await ctrl.previewDelete(record);
    panel = ctrl.sessionDeletePanel(record) as unknown as StrictDomElement;
    execBtn = findBy(panel, (n) => n.dataset.action === "delete-execute")[0]!;
    chk = findBy(panel, (n) => n.dataset.action === "delete-confirm-checkbox")[0]!;
    expect(chk.disabled).toBe(true);
    expect(execBtn.disabled).toBe(true);
    expect(collectText(panel)).toContain("Other Device");

    // 3. VerifiedFixedScope with cascade children -> requires checkbox, scope_changed clears stale preview
    previewRpc.mockResolvedValueOnce(samplePreview({ rootNativeId: "<script>alert(1)</script>" }));
    await ctrl.previewDelete(record);
    panel = ctrl.sessionDeletePanel(record) as unknown as StrictDomElement;
    execBtn = findBy(panel, (n) => n.dataset.action === "delete-execute")[0]!;
    chk = findBy(panel, (n) => n.dataset.action === "delete-confirm-checkbox")[0]!;
    expect(chk.disabled).toBe(false);
    expect(execBtn.disabled).toBe(true);
    expect(collectText(panel)).toContain("级联删除警示");
    expect(collectText(panel)).toContain("<script>alert(1)</script>");

    chk.toggleCheck(true);
    panel = ctrl.sessionDeletePanel(record) as unknown as StrictDomElement;
    execBtn = findBy(panel, (n) => n.dataset.action === "delete-execute")[0]!;
    expect(execBtn.disabled).toBe(false);

    executeRpc.mockRejectedValueOnce(new ManagementRequestError("delete_scope_changed"));
    execBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(ctrl.preview).toBeNull();
    panel = ctrl.sessionDeletePanel(record) as unknown as StrictDomElement;
    expect(collectText(panel)).toContain("重新预览并确认");

    // 4. Verified preview -> execute succeeds and calls onSessionDeleted
    previewRpc.mockResolvedValueOnce(samplePreview());
    await ctrl.previewDelete(record);
    ctrl.setScopeConfirmed(true);
    executeRpc.mockResolvedValueOnce(sampleExecuteResult());
    await ctrl.executeDelete(record);
    expect(onSessionDeleted).toHaveBeenCalledWith(id(20), record, 1);

    // 5. Audit pagination & maintenance invocation
    auditRpc.mockResolvedValueOnce({
      items: [
        {
          recordId: id(41),
          operationId: id(30),
          actorId: id(9),
          sourceId: id(1),
          rootTargetId: id(20),
          opaqueTargets: ["sha256:x"],
          scopeDigest: "d",
          requestDigest: "r",
          stageOutcome: "native_confirmed",
          recordedAtMs: "1700000100300",
          retainUntilMs: "1702592100300",
          retentionHold: true,
        },
      ],
      nextCursor: "c2",
    });
    await ctrl.loadAudits(record, null);
    panel = ctrl.sessionDeletePanel(record) as unknown as StrictDomElement;
    const nextBtn = findBy(panel, (n) => n.dataset.action === "delete-audit-next")[0]!;
    auditRpc.mockResolvedValueOnce({ items: [], nextCursor: null });
    nextBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(auditRpc).toHaveBeenCalledWith({ targetId: id(20), limit: "20", cursor: "c2" });

    maintRpc.mockResolvedValueOnce({
      pendingPurgesChecked: "0",
      pendingPurgesCompleted: "0",
      pendingPurgesFailed: "0",
      transcriptCachePrunedSessions: "1",
      transcriptCacheRemainingBytes: "100",
      uploadsReclaimed: "2",
      auditPrune: {
        removedManagement: "0",
        removedApproval: "0",
        removedDelete: "0",
        remainingTotal: "1",
        auditConstrained: false,
      },
      metadataPrune: { retiredInputCount: "0", prunedInputOperations: "0", retiredDeleteCount: "1" },
      auditWarning: null,
    });
    const scopeSelect = findBy(panel, (n) => n.dataset.action === "maintenance-scope")[0]!;
    scopeSelect.selectValue("metadata");
    const maintBtn = findBy(panel, (n) => n.dataset.action === "lifecycle-maintenance-run")[0]!;
    maintBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(maintRpc).toHaveBeenCalledWith("metadata");
  });

  it("unloads stale cached display and clears persisted sourceViewSpec when explicit_refresh returns native_session_not_found", async () => {
    const doc = createFakeDoc();
    const host = new StrictDomElement();
    const record = makeRecord(id(9));
    const renderDashboard = vi.fn();
    const clearPersisted = vi.fn();
    const disposeSpy = vi.fn();
    const openSourceRpc = vi.fn();
    const conn = {
      openSourceSessionView: openSourceRpc,
      closeSessionView: vi.fn().mockResolvedValue(undefined),
    } as unknown as ManagementConnection;

    const controller = new SharedViewController({
      getManagement: () => conn,
      getManagementGeneration: () => 1,
      getInspectedQueueTargetId: () => null,
      getSharedViewHost: () => host as unknown as HTMLElement,
      getDocument: () => doc,
      renderDashboard,
      clearPersistedSourceViewSpec: clearPersisted,
      displayFactory: (_rec, opened) => ({
        streamId: opened.streamId,
        element: new StrictDomElement() as unknown as HTMLElement,
        start: () => {},
        suspend: () => {},
        dispose: disposeSpy,
      }),
    });

    // Open initial source view
    openSourceRpc.mockResolvedValueOnce({
      streamId: id(50),
      targetId: null,
      mode: "cached",
      status: {
        source: "cached",
        syncState: "synced",
        capabilityBoundary: "replay_capable",
        continuable: true,
        historyIncomplete: false,
      },
    });
    await controller.openSharedSourceView(record, sampleSelection(), "ext-deleted-1", null, "first_open");
    expect(controller.sharedViewSpec).not.toBeNull();

    // Generic error preserves stale display during explicit_refresh
    openSourceRpc.mockRejectedValueOnce(new ManagementRequestError("read_failed"));
    await controller.openSharedSourceView(record, sampleSelection(), "ext-deleted-1", null, "explicit_refresh");
    expect(controller.sharedViewSpec).not.toBeNull();
    expect(disposeSpy).not.toHaveBeenCalled();

    // native_session_not_found immediately disposes display and clears persisted sourceViewSpec
    openSourceRpc.mockRejectedValueOnce(new ManagementRequestError("native_session_not_found"));
    await controller.openSharedSourceView(record, sampleSelection(), "ext-deleted-1", null, "explicit_refresh");
    expect(disposeSpy).toHaveBeenCalledTimes(1);
    expect(clearPersisted).toHaveBeenCalled();
    expect(controller.sharedViewSpec).toBeNull();
  });

  it("exposes explicit_refresh retry button when syncState transitions to native_unrecoverable", async () => {
    const doc = createFakeDoc();
    const onRetrySync = vi.fn().mockResolvedValue(undefined);
    const banner = new TranscriptCacheBanner(doc, { onRetrySync });
    banner.update({
      transcriptSource: "transcript_cache",
      syncState: "native_unrecoverable",
      capabilityBoundary: "replay_capable",
      continuable: false,
      cacheWarning: false,
    });
    const el = banner.element as unknown as StrictDomElement;
    const retryButtons = findBy(el, (n) => n.textContent === "重试同步");
    expect(retryButtons).toHaveLength(1);
    expect(retryButtons[0]!.hidden).toBe(false);
    retryButtons[0]!.click();
    await Promise.resolve();
    expect(onRetrySync).toHaveBeenCalledTimes(1);
    banner.dispose();
  });
});
