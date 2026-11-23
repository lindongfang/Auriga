import { describe, expect, it, vi } from "vitest";
import {
  ManagementConnection,
  ManagementRequestError,
} from "../src/management/client";
import { managementRequestErrorMessage } from "../src/management/error-messages";
import {
  parseManagementFrame,
  type ExpectedIdentity,
} from "../src/management/protocol";
import {
  encodeSessionCommand,
  parseSessionCommand,
  parseSessionImportResult,
  SessionProtocolError,
  type SessionImportResult,
  type SourceLaunchSelectionInput,
} from "../src/management/session-protocol";
import { sourceSessionPanelView } from "../src/management/source-session-view";
import {
  decodeBase64urlStrict,
  encodeBase64url,
  signCompactJws,
  verifyCompactJws,
  type JsonValue,
} from "../src/protocol/jws";
import { publicKeyFingerprint } from "../src/protocol/pairing";
import type { IdentityRecord } from "../src/pairing/identity";
import { managementErrorMessage } from "../src/workbench/error-formatting";
import { RawJsonDocument } from "../src/views/raw-json";
import { NativeImportController } from "../src/workbench/native-import-controller";

const ORIGIN = "https://node.example.test";
const ENCODER = new TextEncoder();

function id(byte: number): string {
  return encodeBase64url(new Uint8Array(16).fill(byte));
}

function validSelection() {
  return {
    sourceId: id(1),
    harnessId: id(2),
    profileId: id(3),
    profileRevision: "7",
    workspaceId: id(4),
    launchPath: "/workspace/demo",
  } as const;
}

function makeRecord(clientId = id(9)): IdentityRecord {
  return {
    schemaVersion: 1,
    id: "primary",
    origin: ORIGIN,
    nodeId: "0123456789abcdef".repeat(4),
    nodePublicKey: id(10),
    clientId,
    publicKey: id(11),
    privateKey: {} as CryptoKey,
    displayName: "NSI Test Client",
    status: "approved",
    pairingId: id(12),
    pendingClaim: null,
    createdAt: 1700000000,
    updatedAt: 1700000000,
  };
}

function makeImportResult(
  overrides: Partial<SessionImportResult> = {},
): SessionImportResult {
  const targetId = overrides.targetId ?? id(20);
  const rootTargetId = overrides.rootTargetId ?? targetId;
  return {
    targetId,
    rootTargetId,
    sourceId: id(1),
    nativeSessionId: "ext-native-1",
    isChild: false,
    parentTargetId: null,
    loadState: "loaded_replayable",
    syncOutcome: "snapshot_resynced",
    historyGap: false,
    concurrencyAdvisory: "occupancy_detection_available",
    singleflightJoined: false,
    control: {
      targetId,
      rootTargetId,
      sourceId: id(1),
      rootNativeSessionId: "ext-native-1",
      controllerClientId: id(9),
      controllerDisplayName: "Client A",
      controlEpoch: "1",
    },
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
  placeholder = "";
  autocomplete = "";
  spellcheck = false;
  checked = false;
  disabled = false;
  hidden = false;
  tabIndex = 0;
  dataset: Record<string, string> = {};
  children: StrictDomElement[] = [];
  attributes = new Map<string, string>();
  listeners = new Map<string, Array<(event: unknown) => void>>();

  set innerHTML(_value: string) {
    throw new Error("innerHTML assignment is forbidden in native-import DOM");
  }

  setAttribute(key: string, value: string): void {
    this.attributes.set(key, value);
  }

  removeAttribute(key: string): void {
    this.attributes.delete(key);
  }

  append(...elements: Array<StrictDomElement | string>): void {
    for (const item of elements) {
      if (typeof item === "string") {
        const text = new StrictDomElement();
        text.textContent = item;
        this.children.push(text);
      } else {
        this.children.push(item);
      }
    }
  }

  click(): void {
    for (const fn of this.listeners.get("click") ?? []) {
      fn({ preventDefault: () => {} });
    }
  }

  addEventListener(type: string, fn: (event: unknown) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(fn);
    this.listeners.set(type, list);
  }
}

function createFakeDocument(): Document {
  return {
    createElement: () => new StrictDomElement(),
    createDocumentFragment: () => new StrictDomElement(),
  } as unknown as Document;
}

function collectText(node: StrictDomElement): string {
  return [node.textContent, ...node.children.map(collectText)].join("\n");
}

function findBy(
  node: StrictDomElement,
  pred: (el: StrictDomElement) => boolean,
): StrictDomElement[] {
  const hits: StrictDomElement[] = [];
  if (pred(node)) hits.push(node);
  for (const child of node.children) {
    hits.push(...findBy(child, pred));
  }
  return hits;
}

class FakeSocket extends EventTarget {
  readyState = 0;
  onSend: ((value: Record<string, unknown>) => void | Promise<void>) | null = null;

  constructor(
    readonly url: string,
    readonly protocols: readonly string[],
  ) {
    super();
    queueMicrotask(() => {
      if (this.readyState === 0) {
        this.readyState = 1;
        this.dispatchEvent(new Event("open"));
      }
    });
  }

  send(value: string | Uint8Array): void {
    if (typeof value !== "string") return;
    void Promise.resolve(this.onSend?.(JSON.parse(value) as Record<string, unknown>));
  }

  receive(value: unknown): void {
    const event = new Event("message") as MessageEvent<unknown>;
    Object.defineProperty(event, "data", { value: JSON.stringify(value) });
    this.dispatchEvent(event);
  }

  close(): void {
    this.readyState = 3;
  }
}

async function generateKeyPair() {
  const pair = await globalThis.crypto.subtle.generateKey(
    { name: "ECDSA", namedCurve: "P-256" },
    true,
    ["sign", "verify"],
  );
  const raw = await globalThis.crypto.subtle.exportKey("raw", pair.publicKey);
  return {
    privateKey: pair.privateKey,
    publicKey: encodeBase64url(new Uint8Array(raw)),
  };
}

async function connectFakeManagement(
  handler: (frame: Record<string, unknown>, socket: FakeSocket) => void | Promise<void>,
) {
  const node = await generateKeyPair();
  const client = await generateKeyPair();
  const clientId = id(9);
  const expected: ExpectedIdentity = {
    origin: ORIGIN,
    nodeId: await publicKeyFingerprint(node.publicKey),
    nodePublicKey: node.publicKey,
    clientId,
    clientPublicKey: client.publicKey,
  };
  const fake = new FakeSocket(
    "wss://node.example.test/api/access/v1/control",
    ["acpr.access.v1"],
  );
  fake.onSend = async (frame) => {
    if (frame.type === "hello") {
      const now = Math.floor(Date.now() / 1_000);
      const binding = {
        v: 1,
        nodeId: expected.nodeId,
        nodePublicKey: expected.nodePublicKey,
        origin: expected.origin,
        connectionId: id(10),
        challengeId: id(11),
        nonce: encodeBase64url(new Uint8Array(32).fill(5)),
        iat: now,
        exp: now + 20,
        clientId: frame.clientId,
        clientPublicKey: frame.clientPublicKey,
        clientNonce: frame.clientNonce,
      };
      const hostProof = await signCompactJws(
        "acpr-auth-host+jwt",
        ENCODER.encode(JSON.stringify(binding)),
        node.privateKey,
      );
      fake.receive({
        v: 1,
        type: "challenge",
        nodeId: binding.nodeId,
        nodePublicKey: binding.nodePublicKey,
        origin: binding.origin,
        connectionId: binding.connectionId,
        challengeId: binding.challengeId,
        nonce: binding.nonce,
        iat: binding.iat,
        exp: binding.exp,
        hostProof,
      });
      return;
    }
    if (frame.type === "proof") {
      await verifyCompactJws(
        String(frame.proof),
        decodeBase64urlStrict(client.publicKey),
        ["acpr-auth-client+jwt"],
      );
      fake.receive({ v: 1, type: "authenticated", clientId, connectionId: id(10) });
      return;
    }
    await handler(frame, fake);
  };
  const connection = new ManagementConnection(expected, client.privateKey, {
    origin: ORIGIN,
    socketFactory: () => fake as unknown as WebSocket,
  });
  await connection.connect();
  return connection;
}

describe("NSI-013 session.import wire protocol, closed DTOs, and error messages", () => {
  it("round-trips session.import command and enforces strict closed payload bounds", () => {
    const selection = validSelection();
    const cmd = parseSessionCommand(
      encodeSessionCommand({
        v: 1,
        type: "command",
        requestId: id(1),
        action: "session.import",
        payload: {
          selection,
          nativeSessionId: "ext-codex-001",
          takeControl: true,
        },
      }),
    );
    expect(cmd.action).toBe("session.import");
    expect(cmd.payload).toEqual({
      selection,
      nativeSessionId: "ext-codex-001",
      takeControl: true,
    });

    const optionalOmitted = parseSessionCommand(
      encodeSessionCommand({
        v: 1,
        type: "command",
        requestId: id(2),
        action: "session.import",
        payload: {
          selection,
          nativeSessionId: "ext-codex-002",
        },
      }),
    );
    expect(optionalOmitted.payload).toEqual({
      selection,
      nativeSessionId: "ext-codex-002",
    });

    for (const bad of [
      { selection, nativeSessionId: "" },
      { selection, nativeSessionId: "abc\0def" },
      { selection, nativeSessionId: "x".repeat(4097) },
      { selection, nativeSessionId: "ok", takeControl: "true" },
      { selection, nativeSessionId: "ok", extra: 1 },
    ]) {
      expect(() =>
        parseSessionCommand(
          JSON.stringify({
            v: 1,
            type: "command",
            requestId: id(3),
            action: "session.import",
            payload: bad,
          }),
        ),
      ).toThrow(SessionProtocolError);
    }
  });

  it("parses strict 12-field SessionImportResult with 7-field control snapshot and child parentTargetId", () => {
    const child = makeImportResult({
      targetId: id(21),
      rootTargetId: id(20),
      nativeSessionId: "child-session-1",
      isChild: true,
      parentTargetId: id(20),
      loadState: "loaded_resume_only",
      syncOutcome: "snapshot_preserved_with_gap",
      historyGap: true,
      concurrencyAdvisory: "no_occupancy_detection",
      singleflightJoined: true,
    });
    expect(parseSessionImportResult(child as unknown as JsonValue)).toEqual(child);

    expect(() =>
      parseSessionImportResult({ ...child, extra: true } as unknown as JsonValue),
    ).toThrow(SessionProtocolError);
    expect(() =>
      parseSessionImportResult({
        ...child,
        control: { ...child.control, controllerDisplayName: null },
      } as unknown as JsonValue),
    ).toThrow(SessionProtocolError);
  });

  it("parses and translates all 4 import wire error codes into distinct Chinese messages", () => {
    const codes = [
      "external_session_occupied",
      "pure_memory_unimportable",
      "import_cleanup_unconfirmed",
      "invalid_selection",
    ] as const;
    const seen = new Set<string>();
    for (const code of codes) {
      const frame = parseManagementFrame(
        JSON.stringify({
          v: 1,
          type: "result",
          requestId: id(5),
          ok: false,
          result: null,
          error: { code },
        }),
      );
      expect(frame).toMatchObject({ type: "result", ok: false, error: { code } });
      const msg = managementRequestErrorMessage(code);
      expect(msg.length).toBeGreaterThan(8);
      expect(managementErrorMessage(new ManagementRequestError(code))).toBe(msg);
      seen.add(msg);
    }
    expect(seen.size).toBe(codes.length);
  });

  it("executes ManagementConnection.importSession over WSS and validates identity invariants", async () => {
    const selection = validSelection();
    const expected = makeImportResult({
      sourceId: selection.sourceId,
      nativeSessionId: "ext-ws-1",
    });
    const connection = await connectFakeManagement((frame, socket) => {
      if (frame.action === "session.import") {
        socket.receive({
          v: 1,
          type: "result",
          requestId: frame.requestId,
          ok: true,
          result: expected,
          error: null,
        });
      }
    });
    const actual = await connection.importSession(selection, "ext-ws-1", true);
    expect(actual).toEqual(expected);
    connection.disconnect();
  });
});

describe("NSI-013 NativeImportController, SourceSession view isolation, advisories, and XSS escaping", () => {
  it("separates discovered readonly view from explicit import and safely renders XSS/gap/advisory/control", async () => {
    const doc = createFakeDocument();
    const selection = validSelection();
    const record = makeRecord(id(9));
    const renderDashboard = vi.fn();
    const onImported = vi.fn();
    const onOpenImportedTarget = vi.fn();
    const openSourceView = vi.fn();

    const importedResult = makeImportResult({
      nativeSessionId: "<img src=x onerror=alert(1)>",
      loadState: "loaded_resume_only",
      syncOutcome: "cache_uninitialized",
      historyGap: true,
      concurrencyAdvisory: "no_occupancy_detection",
      singleflightJoined: false,
      control: {
        targetId: id(20),
        rootTargetId: id(20),
        sourceId: selection.sourceId,
        rootNativeSessionId: "<img src=x onerror=alert(1)>",
        controllerClientId: id(77),
        controllerDisplayName: "<script>alert(2)</script>",
        controlEpoch: "4",
      },
    });
    const importSessionRpc = vi.fn().mockResolvedValue(importedResult);
    const conn = {
      clientId: id(9),
      importSession: importSessionRpc,
    } as unknown as ManagementConnection;

    let gen = 1;
    const ctrl = new NativeImportController({
      getManagement: () => conn,
      getManagementGeneration: () => gen,
      getDocument: () => doc,
      renderDashboard,
      onImported,
      onOpenImportedTarget,
    });

    ctrl.setTakeControlDraft(true);
    expect(ctrl.takeControlDraft).toBe(true);

    // Clicking discovered readonly open button must NOT trigger session.import
    const panelBefore = sourceSessionPanelView(
      doc,
      {
        connected: true,
        selection,
        cursor: "",
        manualNativeSessionId: "manual-v1-id",
        registration: null,
        fact: null,
        result: {
          kind: "sessions",
          sessions: [
            {
              sessionId: "ext-row-1",
              title: "Ext Session",
              cwd: "/demo",
              updatedAt: null,
            },
          ],
          nextCursor: null,
          rawDocument: RawJsonDocument.parse(ENCODER.encode("{}")),
          safeRawText: "{}",
        },
        rawExpanded: false,
        activeSourceView: null,
        openedView: null,
        staleNotice: null,
        nativeImportSection: ctrl.renderPanelSection(
          record,
          true,
          selection,
          "manual-v1-id",
        ),
      },
      {
        onSelectionFieldChange: () => {},
        onCursorChange: () => {},
        onManualNativeSessionIdChange: () => {},
        onRegister: () => {},
        onExecute: () => {},
        onRefreshStatus: () => {},
        onReconcile: () => {},
        onOpenResult: () => {},
        onReleaseResult: () => {},
        onClearOperation: () => {},
        onUseNextCursor: () => {},
        onOpenDiscoveredView: openSourceView,
        onImportDiscovered: (sid, submit) =>
          void ctrl.importSession(record, selection, sid, submit),
        onOpenManualView: () => {},
        onRefreshSourceView: () => {},
        onCloseSourceView: () => {},
        onAbandonSourceView: () => {},
        onToggleRawResult: () => {},
        onRegisterInspector: () => {},
      },
    ) as unknown as StrictDomElement;

    const readonlyBtn = findBy(
      panelBefore,
      (el) => el.textContent === "打开只读视图",
    )[0]!;
    readonlyBtn.click();
    expect(openSourceView).toHaveBeenCalledWith("ext-row-1", expect.anything());
    expect(importSessionRpc).not.toHaveBeenCalled();

    // Perform explicit import with malicious display strings + gap + no_occupancy + other controller
    const manualBtn = findBy(
      panelBefore,
      (el) => el.id === "source-import-manual-btn",
    )[0]!;
    manualBtn.click();
    await new Promise((r) => setTimeout(r, 0));

    expect(importSessionRpc).toHaveBeenCalledWith(selection, "manual-v1-id", true);
    expect(onImported).toHaveBeenCalledWith(record, importedResult, 1);

    const renderedAfter = ctrl.renderPanelSection(
      record,
      true,
      selection,
      importedResult.nativeSessionId,
    ) as unknown as StrictDomElement;
    const text = collectText(renderedAfter);
    expect(text).toContain("历史缺口提示");
    expect(text).toContain("no_occupancy_detection");
    expect(text).toContain("不会夺取他人控制权");
    expect(text).toContain("<script>alert(2)</script>");
    expect(text).toContain("<img src=x onerror=alert(1)>");

    const resultCard = findBy(
      renderedAfter,
      (el) => el.dataset.panel === "native-import-result",
    )[0]!;
    expect(resultCard.dataset.controlOwner).toBe("other");
    expect(resultCard.dataset.historyGap).toBe("true");
    expect(resultCard.dataset.concurrencyAdvisory).toBe("no_occupancy_detection");

    // Stale management generation discards late result
    let resolveLate!: (v: SessionImportResult) => void;
    importSessionRpc.mockImplementationOnce(
      () => new Promise<SessionImportResult>((resolve) => {
        resolveLate = resolve;
      }),
    );
    const pendingPromise = ctrl.importSession(record, selection, "ext-stale");
    gen = 2;
    resolveLate(makeImportResult({ nativeSessionId: "ext-stale" }));
    expect(await pendingPromise).toBeNull();
    expect(ctrl.lastResult).toEqual(importedResult);
  });

  it("reads updated manualNativeSessionId and selection dynamically at click time without re-render", async () => {
    const doc = createFakeDocument();
    const record = makeRecord(id(9));
    let liveSelection: SourceLaunchSelectionInput = validSelection();
    let liveManualId = "";
    const importSessionRpc = vi.fn().mockResolvedValue(
      makeImportResult({ nativeSessionId: "updated-after-render" }),
    );
    const conn = {
      clientId: id(9),
      importSession: importSessionRpc,
    } as unknown as ManagementConnection;

    const ctrl = new NativeImportController({
      getManagement: () => conn,
      getManagementGeneration: () => 1,
      getDocument: () => doc,
      renderDashboard: vi.fn(),
      onOpenImportedTarget: vi.fn(),
    });

    const rendered = ctrl.renderPanelSection(
      record,
      true,
      () => liveSelection,
      () => liveManualId,
    ) as unknown as StrictDomElement;

    // Mutate state after render without re-rendering DOM (mirrors input event updates)
    liveSelection = { ...validSelection(), launchPath: "/workspace/updated" };
    liveManualId = "updated-after-render";

    const manualBtn = findBy(
      rendered,
      (el) => el.id === "source-import-manual-btn",
    )[0]!;
    manualBtn.click();
    await new Promise((r) => setTimeout(r, 0));

    expect(importSessionRpc).toHaveBeenCalledWith(
      liveSelection,
      "updated-after-render",
      false,
    );
  });
});
