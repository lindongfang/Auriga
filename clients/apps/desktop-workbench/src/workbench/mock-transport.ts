/**
 * 独立高保真内存模拟传输驱动（非 Tauri 浏览器预览 & Playwright 双内核端到端验收专用）。
 *
 * 直接基于 `@auriga/contract-client` 的 `FrameSessionTransport` + `RawFrameChannel` 运行，
 * 确保控制帧格式、并发 `Command`、单调 `Watch`、`CursorStream` 增量与 `SessionActor` 语义一致。
 */

import {
  FrameSessionTransport,
  PROTOCOL_VERSION,
  type AccessScope,
  type ApprovalCardPayload,
  type ClientFrame,
  type CommandAction,
  type CommandPayload,
  type CommandResponse,
  type ExternalNativeSessionSummary,
  type ExternalPreviewItem,
  type HarnessCapabilities,
  type HarnessCircuitReasonWire,
  type HarnessDeploymentAdvisoryWire,
  type HarnessDoctorEntry,
  type HarnessRuntimeConfigItem,
  type PairedDeviceSummary,
  type PendingPairingRequestSummary,
  type RawFrameChannel,
  type RemoteGatewayStatusResult,
  type RemoteTlsProvisioningModeWire,
  type ServerFrame,
  type SessionSummary,
  type StorageCompactColdResult,
  type StorageStatsResult,
  type SubagentIndexEntry,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineHistoryItem,
  type WelcomeFrame,
} from "@auriga/contract-client";
import type {
  CloseGuardSummary,
  DesktopBootstrapState,
  DesktopStartupMode,
  NonTauriBridgeTestControl,
  PairingPollView,
  RemoteNodeSnapshot,
  RemoteServerFrameEvent,
} from "./platform-port.js";
import { formatSpkiGrouped, parsePairingCodeClientSide } from "./pairing-helpers.js";

export interface RecordedCommandCall {
  readonly requestId: string;
  readonly action: CommandAction;
  readonly payload: unknown;
  readonly nodeId?: string | undefined;
}

export type MockReconnectOutcome =
  | { readonly ok: true }
  | { readonly ok: false; readonly message: string };

export interface MockPrewarmOptions {
  readonly delayMs?: number | undefined;
  readonly failNext?: boolean | undefined;
  readonly failAll?: boolean | undefined;
  readonly alreadyWarm?: boolean | undefined;
}

export interface MockHostTestHandle {
  getCommandCalls(): readonly RecordedCommandCall[];
  getFrameTrace(): readonly string[];
  getReleasedBlobIds(): readonly string[];
  getSpawnedProcessCount(): number;
  setApprovalDelayMs(delayMs: number): void;
  setPrewarmOptions(opts: MockPrewarmOptions): void;
  injectXssSamples(sessionId?: string): void;
  injectWideOverflowSamples(sessionId?: string): void;
  pushDeltaItem(
    sessionId: string,
    itemKey: string,
    text: string,
    eventSeqOverride?: number,
  ): void;
  startStreamBurst(sessionId?: string, count?: number): void;
  stopStreamBurst(): void;
  resolveApprovalRemotely(
    sessionId: string,
    approvalId: string,
    outcome: "approved" | "cancelled",
    selectedOptionId?: string | null,
  ): void;
  setSessionsSummary(nextSessions: readonly SessionSummary[]): void;
  triggerCloseGuardWarning(summary: CloseGuardSummary): void;
  triggerHostDisconnect(reason: string): void;
  setNextReconnectOutcome(outcome: MockReconnectOutcome): void;
  getConfirmCloseWindowCalls(): number;
  getReconnectHostCalls(): number;
  setExternalListUnsupported(flag: boolean): void;
  getProbeRemoteConnectionsCalls(): number;
  getPairingSubmitCalls(): number;
  getRemoteGatewayEnableCalls(): number;
  setNextPairingOutcome(outcome: "approved" | "rejected" | "expired"): void;
  setTamperedRecordCount(count: number): void;
  setHarnessCircuitOpen(
    harnessId: string,
    reason?: HarnessCircuitReasonWire,
    detail?: string | null,
  ): void;
  injectRemoteNodeState(
    patch: Partial<RemoteNodeSnapshot> & { readonly nodeId: string },
  ): void;
  addMockRemoteNode(snap: RemoteNodeSnapshot, sessions?: readonly SessionSummary[]): void;
  pushPairedDevicesWatchSnapshot(devices: readonly PairedDeviceSummary[]): void;
  injectPushGovernanceFixture(): {
    readonly secretHpkePubkey: string;
    readonly secretPushTargetId: string;
    readonly notifierDeviceId: string;
    readonly clientDeviceId: string;
  };
  createBridgeTestControl(): NonTauriBridgeTestControl;
  createTransport(): FrameSessionTransport;
}

declare global {
  interface Window {
    __aurigaMockHost?: MockHostTestHandle;
  }
}

const GEN_ALPHA = "gen-alpha-1" as TimelineGenerationToken;
const GEN_BETA = "gen-beta-1" as TimelineGenerationToken;
const GEN_ARCHIVED = "gen-archived-1" as TimelineGenerationToken;

function buildSampleLongOutput(): string {
  const lines = Array.from({ length: 34 }, (_, idx) => `stdout line ${idx + 1}: check ok`);
  return [
    "[bash] cargo test -p auriga-host",
    ...lines,
    "完整日志已保存：auriga-blob://localhost/blob-0123456789abcdef",
  ].join("\n");
}

function buildSampleDiffOutput(): string {
  return [
    "[edit_file] 更新 src/workbench/DesktopWorkbenchApp.tsx",
    "```diff",
    "--- a/src/workbench/DesktopWorkbenchApp.tsx",
    "+++ b/src/workbench/DesktopWorkbenchApp.tsx",
    "@@ -10,3 +10,4 @@",
    " export function DesktopWorkbenchApp() {",
    "-  const mode = 'legacy';",
    "+  const mode = 'workbench';",
    "+  const strict = true;",
    " }",
    "```",
  ].join("\n");
}

function makeApprovalCard(
  approvalId: string,
  toolCallId: string,
  toolName: string,
  subagentSessionId: string | null,
  optionCount: 4 | 2,
): ApprovalCardPayload {
  const fourOptions = [
    {
      optionId: "allow_once",
      optionIdRawJson: '"allow_once"',
      label: "仅本次允许",
      kind: "allow_once",
      rawJson: '{"optionId":"allow_once","name":"仅本次允许","kind":"allow_once"}',
    },
    {
      optionId: "allow_always",
      optionIdRawJson: '"allow_always"',
      label: "始终允许",
      kind: "allow_always",
      rawJson: '{"optionId":"allow_always","name":"始终允许","kind":"allow_always"}',
    },
    {
      optionId: "reject_once",
      optionIdRawJson: '"reject_once"',
      label: "本次拒绝",
      kind: "reject_once",
      rawJson: '{"optionId":"reject_once","name":"本次拒绝","kind":"reject_once"}',
    },
    {
      optionId: "reject_always",
      optionIdRawJson: '"reject_always"',
      label: "永久拒绝",
      kind: "reject_always",
      rawJson: '{"optionId":"reject_always","name":"永久拒绝","kind":"reject_always"}',
    },
  ];
  const twoOptions = [
    {
      optionId: "approve_read",
      optionIdRawJson: '"approve_read"',
      label: "授权读取目录",
      kind: "allow_once",
      rawJson: '{"optionId":"approve_read","name":"授权读取目录","kind":"allow_once"}',
    },
    {
      optionId: "deny_read",
      optionIdRawJson: '"deny_read"',
      label: "拒绝读取",
      kind: "reject_once",
      rawJson: '{"optionId":"deny_read","name":"拒绝读取","kind":"reject_once"}',
    },
  ];
  return {
    approvalId,
    toolCallId,
    toolName,
    status: "pending",
    selectedOptionId: null,
    options: optionCount === 4 ? fourOptions : twoOptions,
    subagentSessionId,
  };
}

export function parseMockScopeFromSearch(search: string): AccessScope {
  const scope = new URLSearchParams(search).get("scope");
  switch (scope) {
    case "local_admin":
    case "remote_client":
    case "remote_notifier":
    case "unknown":
    case "local_owner":
      return scope;
    default:
      return "local_owner";
  }
}

export interface MockWorkbenchOptions {
  readonly startupMode?: DesktopStartupMode | undefined;
  readonly multinode?: boolean | undefined;
  readonly tamperedRecordCount?: number | undefined;
  readonly circuitOpenHarness?: string | undefined;
}

export function parseMockBootOptionsFromSearch(search: string): MockWorkbenchOptions {
  const params = new URLSearchParams(search);
  const rawMode = params.get("mode");
  let startupMode: DesktopStartupMode = "local_host";
  if (rawMode === "pending_mode_choice" || rawMode === "remote_only" || rawMode === "local_host") {
    startupMode = rawMode;
  }
  const multinode = params.get("multinode") === "1";
  const rawTamper = Number(params.get("tamperCount") ?? "0");
  const tamperedRecordCount = Number.isFinite(rawTamper) && rawTamper > 0 ? Math.floor(rawTamper) : 0;
  const circuitOpenHarness = params.get("circuitOpen")?.trim() || undefined;
  return { startupMode, multinode, tamperedRecordCount, circuitOpenHarness };
}

function encodeBase64UrlUtf8(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i] ?? 0);
  }
  if (typeof globalThis.btoa !== "function") {
    throw new Error("当前运行时缺少 Base64 编码器");
  }
  return globalThis
    .btoa(bin)
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");
}

export function createMockWorkbenchTransport(
  grantedScope: AccessScope = "local_owner",
  options: MockWorkbenchOptions = {},
): { readonly transport: FrameSessionTransport; readonly host: MockHostTestHandle } {
  const nodeId = "auriga-preview";
  const mockIdentityFp = "1234567890abcdef".repeat(4);
  const mockCustomCertSpki = "fedcba9876543210".repeat(4);
  const frameListeners = new Set<(frame: ServerFrame) => void>();
  const disconnectListeners = new Set<(reason: string) => void>();
  const closeGuardListeners = new Set<(summary: CloseGuardSummary) => void>();
  const bridgeDisconnectListeners = new Set<(reason: string) => void>();
  const remoteFrameListeners = new Set<(event: RemoteServerFrameEvent) => void>();
  const remoteNodeStateListeners = new Set<(snapshot: RemoteNodeSnapshot) => void>();
  const commandCalls: RecordedCommandCall[] = [];
  const frameTrace: string[] = [];
  const releasedBlobIds: string[] = [];
  let approvalDelayMs = 0;
  let prewarmDelayMs = 0;
  let prewarmFailNext = false;
  let prewarmFailAll = false;
  let prewarmAlreadyWarm = false;
  let watchRevision = 1;
  let eventSeqCounter = 200;
  let nextAnchorSeq = 200;
  let sessionSeq = 1;
  let spawnedProcessCount = 0;
  let burstTimer: ReturnType<typeof setInterval> | null = null;
  let confirmCloseWindowCalls = 0;
  let reconnectHostCalls = 0;
  let externalListUnsupported = false;
  let nextReconnectOutcome: MockReconnectOutcome = { ok: true };
  let startupMode: DesktopStartupMode = options.startupMode ?? "local_host";
  let probeRemoteConnectionsCalls = 0;
  let pairingSubmitCalls = 0;
  let remoteGatewayEnableCalls = 0;
  let nextPairingOutcome: "approved" | "rejected" | "expired" = "approved";

  // 远程网关与 2A 审批模拟状态
  let remoteGatewayEnabled = false;
  let remoteListenAddr: string | null = null;
  let remoteTlsMode: RemoteTlsProvisioningModeWire | null = null;
  let remoteTlsSpki: string | null = null;
  let activePairingWindows = 0;
  let tamperedRecordCount = options.tamperedRecordCount ?? 0;

  interface MockHarnessState {
    enabled: boolean;
    customProgram: string | null;
    detectedProgram: string | null;
    maxConcurrentProcesses: number;
    readonly minConcurrentProcesses: number;
    readonly maxConcurrentProcessesLimit: number;
    circuitState: "closed" | "open";
    circuitReason: HarnessCircuitReasonWire;
    circuitOpenedAtMs: number | null;
    circuitDetail: string | null;
  }

  const initialCircuitOpen = options.circuitOpenHarness;
  const harnessStates = new Map<string, MockHarnessState>([
    [
      "codex",
      {
        enabled: true,
        customProgram: null,
        detectedProgram: "D:/Tools/codex.exe",
        maxConcurrentProcesses: 8,
        minConcurrentProcesses: 1,
        maxConcurrentProcessesLimit: 16,
        circuitState: initialCircuitOpen === "codex" ? "open" : "closed",
        circuitReason: initialCircuitOpen === "codex" ? "quota_exhausted" : "none",
        circuitOpenedAtMs: initialCircuitOpen === "codex" ? 1_764_900_120_000 : null,
        circuitDetail:
          initialCircuitOpen === "codex"
            ? "检测到配额或速率限制 (429)，已开启风控熔断（请等待配额恢复后手动重置）"
            : null,
      },
    ],
    [
      "pi",
      {
        enabled: true,
        customProgram: null,
        detectedProgram: "D:/Tools/pi.exe",
        maxConcurrentProcesses: 8,
        minConcurrentProcesses: 1,
        maxConcurrentProcessesLimit: 16,
        circuitState: initialCircuitOpen === "pi" ? "open" : "closed",
        circuitReason: initialCircuitOpen === "pi" ? "quota_exhausted" : "none",
        circuitOpenedAtMs: initialCircuitOpen === "pi" ? 1_764_900_120_000 : null,
        circuitDetail:
          initialCircuitOpen === "pi"
            ? "检测到配额或速率限制 (429)，已开启风控熔断（请等待配额恢复后手动重置）"
            : null,
      },
    ],
    [
      "agy",
      {
        enabled: true,
        customProgram: null,
        detectedProgram: "C:/Program Files/Antigravity/agy.exe",
        maxConcurrentProcesses: 2,
        minConcurrentProcesses: 1,
        maxConcurrentProcessesLimit: 3,
        circuitState: initialCircuitOpen === "agy" ? "open" : "closed",
        circuitReason: initialCircuitOpen === "agy" ? "tos_restricted" : "none",
        circuitOpenedAtMs: initialCircuitOpen === "agy" ? 1_764_900_120_000 : null,
        circuitDetail:
          initialCircuitOpen === "agy"
            ? "检测到条款或账号限制 (403/ToS)，已开启风控熔断（请核查账号状态并避免高频并发）"
            : null,
      },
    ],
  ]);

  const toAdvisory = (id: string): HarnessDeploymentAdvisoryWire =>
    id === "agy" && remoteGatewayEnabled
      ? "remote_headless_byok_recommended"
      : "local_single_tenant";

  const mockCapabilitiesFor = (harnessId: string): HarnessCapabilities =>
    harnessId.trim().toLowerCase() === "codex"
      ? {
          driverTrack: "native",
          supportsEffort: true,
          supportedEfforts: ["low", "medium", "high", "xhigh"],
          supportsSteer: true,
          supportsFork: true,
          supportsRevert: true,
          supportsReview: true,
          supportsStructuredDiff: true,
          supportsUsageTelemetry: true,
          models: [],
          permissionModes: [],
        }
      : {
          driverTrack: "standard_acp",
          supportsEffort: false,
          supportedEfforts: [],
          supportsSteer: false,
          supportsFork: false,
          supportsRevert: false,
          supportsReview: false,
          supportsStructuredDiff: false,
          supportsUsageTelemetry: false,
          models: [],
          permissionModes: [],
        };

  const toRuntimeItem = (harnessId: string, st: MockHarnessState): HarnessRuntimeConfigItem => ({
    harnessId,
    enabled: st.enabled,
    customProgram: st.customProgram,
    detectedProgram: st.detectedProgram,
    maxConcurrentProcesses: st.maxConcurrentProcesses,
    minConcurrentProcesses: st.minConcurrentProcesses,
    maxConcurrentProcessesLimit: st.maxConcurrentProcessesLimit,
    activeProcesses: 0,
    circuitState: st.circuitState,
    circuitReason: st.circuitReason,
    circuitOpenedAtMs: st.circuitOpenedAtMs,
    circuitDetail: st.circuitDetail,
    deploymentAdvisory: toAdvisory(harnessId),
    capabilities: mockCapabilitiesFor(harnessId),
  });

  const buildDoctorHarnesses = (): HarnessDoctorEntry[] =>
    ["codex", "pi", "agy"].map((id) => {
      const st = harnessStates.get(id)!;
      const resolvedBin = st.customProgram ?? st.detectedProgram;
      const advisory = toAdvisory(id);
      const notice =
        st.circuitState === "open"
          ? (st.circuitDetail ?? "已开启风控熔断，请核查后手动重置")
          : advisory === "remote_headless_byok_recommended"
            ? "远程/无头部署建议改用商业 API Key (BYOK)"
            : "本机单租户 BYO-CLI 正常模式（禁共享账号池）";
      return {
        harnessId: id,
        enabled: st.enabled,
        binaryFound: resolvedBin !== null,
        binaryPath: resolvedBin,
        acpProbeOk: null,
        versionSummary: null,
        maxConcurrentProcesses: st.maxConcurrentProcesses,
        activeProcesses: 0,
        circuitState: st.circuitState,
        circuitReason: st.circuitReason,
        circuitOpenedAtMs: st.circuitOpenedAtMs,
        deploymentAdvisory: advisory,
        guardrailNotice: notice,
        capabilities: mockCapabilitiesFor(id),
      };
    });

  let pendingPairingRequests: PendingPairingRequestSummary[] = [
    {
      requestId: "req-pair-alpha",
      deviceId: "dev_mobile_alpha",
      role: "client",
      publicKeyFingerprint: "aaaa1111bbbb2222cccc3333dddd4444eeee5555ffff66661111222233334444",
      status: "pending",
      createdAtMs: 1_764_900_001_000,
      expiresAtMs: 1_764_900_301_000,
    },
    {
      requestId: "req-pair-beta",
      deviceId: "dev_notifier_beta",
      role: "notifier",
      publicKeyFingerprint: "9999888877776666555544443333222211110000aaaabbbbccccddddeeeeffff",
      status: "pending",
      createdAtMs: 1_764_900_002_000,
      expiresAtMs: 1_764_900_302_000,
    },
  ];

  let pairedDevices: PairedDeviceSummary[] = [
    {
      deviceId: "dev_existing_workstation",
      role: "client",
      revoked: false,
      authGeneration: 1,
      publicKeyFingerprint: "abcdef0123456789".repeat(4),
      pushTargetConfigured: false,
      pushBindingNotifierId: null,
    },
  ];
  // 模拟控制面后端隐私账本（严禁透传至桌面端 PairedDeviceSummary 或 DOM）。
  const mockBackendPushSecrets = new Map<
    string,
    { readonly notifierDeviceId: string; readonly hpkePublicKeyB64: string; readonly pushTargetId: string }
  >();

  interface MockPairingWindowRecord {
    readonly nodeId: string;
    readonly url: string;
    readonly spkiSha256: string;
    readonly label: string;
    readonly requestId: string;
    readonly expiresAtMs: number;
    pollCount: number;
  }
  const pairingSessions = new Map<string, MockPairingWindowRecord>();

  const remoteNodesMap = new Map<string, RemoteNodeSnapshot>();
  const remoteSessionsByNode = new Map<string, SessionSummary[]>();
  const remoteWatchSubs = new Map<string, Set<{ subId: string; topic: string }>>();
  const remoteStorageByNode = new Map<string, StorageStatsResult>();

  const buildInitialLocalStorageStats = (): StorageStatsResult => ({
    controlDbBytes: 131_072,
    transcriptDbBytes: 6_291_456,
    transcriptWalBytes: 524_288,
    transcriptUsedBytes: 6_029_312,
    transcriptFreelistBytes: 262_144,
    transcriptFreelistPages: 64,
    transcriptPageCount: 1536,
    transcriptPageSize: 4096,
    subagentEventsBytes: 1_572_864,
    subagentShareBps: 2450,
    blobsTotalBytes: 6_422_528,
    blobsAttachmentsBytes: 1_048_576,
    blobsInlineMediaBytes: 2_097_152,
    blobsOffloadedTextBytes: 3_145_728,
    blobsEphemeralBytes: 131_072,
    aurigaManagedTotalBytes: 13_369_344,
    diskAvailableBytes: 2_147_483_648,
    nativeHarnessDirs: [
      {
        harnessId: "codex",
        displayPath: "C:\\Users\\demo\\.codex",
        byteLen: 4_194_304,
        fileCount: 42,
        truncated: false,
      },
      {
        harnessId: "pi",
        displayPath: "C:\\Users\\demo\\.pi",
        byteLen: 1_048_576,
        fileCount: 15,
        truncated: false,
      },
    ],
    softWarnings: [
      {
        kind: "disk_low_space",
        thresholdBytes: 5 * 1024 * 1024 * 1024,
        actualBytes: 2_147_483_648,
        message: "数据目录所在卷可用空间低于 5 GiB 软水位阈值（仅提示，不阻塞操作）",
      },
    ],
    eligibleArchivedSessions: 2,
    eligibleSettledSubagents: 3,
    alreadyCompactedItems: 4,
    autoCompactEnabled: false,
  });

  const buildInitialRemoteStorageStats = (): StorageStatsResult => ({
    controlDbBytes: 262_144,
    transcriptDbBytes: 10_485_760,
    transcriptWalBytes: 1_048_576,
    transcriptUsedBytes: 9_961_472,
    transcriptFreelistBytes: 524_288,
    transcriptFreelistPages: 128,
    transcriptPageCount: 2560,
    transcriptPageSize: 4096,
    subagentEventsBytes: 3_145_728,
    subagentShareBps: 3125,
    blobsTotalBytes: 8_650_752,
    blobsAttachmentsBytes: 1_572_864,
    blobsInlineMediaBytes: 2_621_440,
    blobsOffloadedTextBytes: 4_194_304,
    blobsEphemeralBytes: 262_144,
    aurigaManagedTotalBytes: 20_447_232,
    diskAvailableBytes: 10_737_418_240,
    nativeHarnessDirs: [
      {
        harnessId: "codex",
        displayPath: null,
        byteLen: 8_388_608,
        fileCount: 120,
        truncated: false,
      },
      {
        harnessId: "pi",
        displayPath: null,
        byteLen: 524_288,
        fileCount: 9,
        truncated: true,
      },
    ],
    softWarnings: [
      {
        kind: "snapshot_exceeds_soft_limit",
        thresholdBytes: 10 * 1024 * 1024,
        actualBytes: 20_447_232,
        message: "远程节点快照与附件总占用超出 10 MiB 软水位（仅提示）",
      },
    ],
    eligibleArchivedSessions: 3,
    eligibleSettledSubagents: 5,
    alreadyCompactedItems: 2,
    autoCompactEnabled: true,
  });

  const applyMockColdCompaction = (
    current: StorageStatsResult,
  ): { readonly next: StorageStatsResult; readonly report: StorageCompactColdResult } => {
    if (current.eligibleArchivedSessions === 0 && current.eligibleSettledSubagents === 0) {
      return {
        next: current,
        report: {
          compactedItems: 0,
          compactedSessions: 0,
          compactedSubagents: 0,
          freedLogicalBytes: 0,
          freedBlobBytes: 0,
          freedBlobFiles: 0,
          skippedActiveSessions: 0,
          vacuumReclaimedPages: 0,
        },
      };
    }
    const compactedSessions = current.eligibleArchivedSessions;
    const compactedSubagents = current.eligibleSettledSubagents;
    const compactedItems = compactedSessions * 4 + compactedSubagents * 2;
    const freedBlobBytes = Math.floor(current.blobsOffloadedTextBytes * 0.75);
    const freedLogicalBytes = freedBlobBytes * 2;
    const freedBlobFiles = compactedSessions * 2 + compactedSubagents;
    const vacuumReclaimedPages = Math.min(current.transcriptFreelistPages, 48);
    const reclaimedBytes = vacuumReclaimedPages * current.transcriptPageSize;

    const nextOffloaded = Math.max(0, current.blobsOffloadedTextBytes - freedBlobBytes);
    const nextBlobsTotal =
      current.blobsAttachmentsBytes +
      current.blobsInlineMediaBytes +
      nextOffloaded +
      current.blobsEphemeralBytes;
    const nextFreelistPages = Math.max(0, current.transcriptFreelistPages - vacuumReclaimedPages);
    const nextFreelistBytes = nextFreelistPages * current.transcriptPageSize;
    const nextPageCount = Math.max(0, current.transcriptPageCount - vacuumReclaimedPages);
    const nextTranscriptDbBytes = Math.max(0, current.transcriptDbBytes - reclaimedBytes);
    const nextManagedTotal =
      current.controlDbBytes + nextTranscriptDbBytes + current.transcriptWalBytes + nextBlobsTotal;

    const nextWarnings = current.softWarnings
      .map((w) =>
        w.kind === "snapshot_exceeds_soft_limit"
          ? { ...w, actualBytes: nextManagedTotal }
          : w,
      )
      .filter((w) =>
        w.kind === "snapshot_exceeds_soft_limit" ? w.actualBytes > w.thresholdBytes : true,
      );

    return {
      next: {
        ...current,
        transcriptDbBytes: nextTranscriptDbBytes,
        transcriptFreelistBytes: nextFreelistBytes,
        transcriptFreelistPages: nextFreelistPages,
        transcriptPageCount: nextPageCount,
        blobsOffloadedTextBytes: nextOffloaded,
        blobsTotalBytes: nextBlobsTotal,
        aurigaManagedTotalBytes: nextManagedTotal,
        softWarnings: nextWarnings,
        eligibleArchivedSessions: 0,
        eligibleSettledSubagents: 0,
        alreadyCompactedItems: current.alreadyCompactedItems + compactedItems,
      },
      report: {
        compactedItems,
        compactedSessions,
        compactedSubagents,
        freedLogicalBytes,
        freedBlobBytes,
        freedBlobFiles,
        skippedActiveSessions: 0,
        vacuumReclaimedPages,
      },
    };
  };

  let localStorageStats: StorageStatsResult = buildInitialLocalStorageStats();

  if (options.multinode) {
    const gpuSpki = "0011223344556677".repeat(4);
    const notifySpki = "8899aabbccddeeff".repeat(4);
    remoteNodesMap.set("remote-gpu-1", {
      nodeId: "remote-gpu-1",
      label: "GPU 算力节点",
      url: "https://10.20.0.18:8443",
      spkiSha256: gpuSpki,
      spkiGroupedFingerprint: formatSpkiGrouped(gpuSpki),
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_client",
      acceptedFeatures: ["cursor_stream", "sessions_summary"],
      addedAtMs: 1_764_900_000_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    remoteStorageByNode.set("remote-gpu-1", buildInitialRemoteStorageStats());
    remoteSessionsByNode.set("remote-gpu-1", [
      {
        sessionId: "sess-gpu-1",
        harnessId: "codex",
        workspacePath: "/srv/gpu-train",
        title: "远端多节点训练会话",
        isRunning: false,
        queuedInputs: 0,
        pendingApprovals: 0,
        archived: false,
        generation: GEN_BETA,
        capabilities: mockCapabilitiesFor("codex"),
        isWorktree: false,
        worktreeCleaned: false,
      },
    ]);
    remoteNodesMap.set("remote-notify-2", {
      nodeId: "remote-notify-2",
      label: "告警只读哨兵节点-超长名称验证换行防溢出样式表现",
      url: "wss://10.20.0.19:8443",
      spkiSha256: notifySpki,
      spkiGroupedFingerprint: formatSpkiGrouped(notifySpki),
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_notifier",
      acceptedFeatures: ["attention_digest"],
      addedAtMs: 1_764_900_010_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    remoteSessionsByNode.set("remote-notify-2", []);
  }

  const watchSubscriptions = new Map<string, string>();
  const streamSubscriptions = new Map<string, string>();

  const hasReadScope = () => grantedScope === "local_owner" || grantedScope === "remote_client";
  const hasWriteScope = () => grantedScope === "local_owner" || grantedScope === "remote_client";
  const hasAdminScope = () => grantedScope === "local_owner" || grantedScope === "local_admin";
  const hasNotifierScope = () => grantedScope === "remote_notifier";

  let externalSessions: ExternalNativeSessionSummary[] = [
    {
      nativeSessionId: "ext-nat-alpha",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: "已登记外部 Codex 会话",
      updatedAt: "2026-12-03T10:00:00Z",
      registeredSessionId: "sess-alpha",
    },
    {
      nativeSessionId: "ext-nat-xss",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: '<script>window.__aurigaXss=10</script>外部 XSS 原生标题',
      updatedAt: "2026-12-03T11:00:00Z",
      registeredSessionId: null,
    },
    {
      nativeSessionId: "ext-nat-page2",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: "第二页外部原生历史会话",
      updatedAt: "2026-12-03T12:00:00Z",
      registeredSessionId: null,
    },
  ];

  const externalPreviewsByNativeId = new Map<string, readonly ExternalPreviewItem[]>([
    [
      "ext-nat-alpha",
      [
        {
          kind: "user_prompt",
          text: "请帮我核查桌面工作台安全基线",
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "assistant_message",
          text: "已完成 CSP 与权限白名单只读检查。",
          isComplete: true,
          subagentSessionId: null,
        },
      ],
    ],
    [
      "ext-nat-xss",
      [
        {
          kind: "user_prompt",
          text: '<script>window.__aurigaXss=11</script>\n<img src=x onerror="window.__aurigaXss=12">',
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "assistant_message",
          text: '恶意载荷回放 [evil](javascript:window.__aurigaXss=13) 仅应以纯文本渲染。',
          isComplete: true,
          subagentSessionId: "sub-ext-preview",
        },
      ],
    ],
    [
      "ext-nat-page2",
      [
        {
          kind: "assistant_message",
          text: "第 2 页只读外部预览内容（零落库）。",
          isComplete: true,
          subagentSessionId: null,
        },
      ],
    ],
  ]);

  const truncatedExternalPreviewIds = new Set<string>(["ext-nat-page2"]);

  let sessions: SessionSummary[] = [
    {
      sessionId: "sess-alpha",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: "Alpha 工作台集成会话",
      generation: GEN_ALPHA,
      isRunning: false,
      pendingApprovals: 3,
      queuedInputs: 0,
      archived: false,
      capabilities: mockCapabilitiesFor("codex"),
      isWorktree: false,
      worktreeCleaned: false,
    },
    {
      sessionId: "sess-beta",
      workspacePath: "D:/Workspace/Docs",
      harnessId: "pi",
      title: "Beta 历史只读排查",
      generation: GEN_BETA,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: false,
      capabilities: mockCapabilitiesFor("pi"),
      isWorktree: false,
      worktreeCleaned: false,
    },
    {
      sessionId: "sess-archived",
      workspacePath: "D:/Workspace/Legacy",
      harnessId: "codex",
      title: "已归档旧会话",
      generation: GEN_ARCHIVED,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: true,
      capabilities: mockCapabilitiesFor("codex"),
      isWorktree: false,
      worktreeCleaned: false,
    },
  ];

  // Alpha 会话两页主历史（Turn 0 为较早页，Turn 1 为最新页）
  const alphaOlderItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "alpha-u0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "请先检索现有桌面桥接实现，参考 [规范文档](https://example.com/spec)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "alpha-r0",
      kind: "reasoning_block",
      mergeMode: "replace",
      isComplete: true,
      text: "思考步骤：先只读检索 crates/host/src/desktop 与 clients/ 目录结构。",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 3, anchorSeq: 3 },
      turnIndex: 0,
      itemKey: "alpha-ro-1",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] crates/host/src/desktop/attached_pipe.rs (ok)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 4, anchorSeq: 4 },
      turnIndex: 0,
      itemKey: "alpha-ro-2",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[grep] forward_server_frame_to_main (3 matches)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 5, anchorSeq: 5 },
      turnIndex: 0,
      itemKey: "alpha-ro-3",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[list_files] clients/apps/desktop-workbench/src/",
      subagentSessionId: null,
    },
  ];

  const alphaLatestItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 10, anchorSeq: 10 },
      turnIndex: 1,
      itemKey: "alpha-bash-long",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleLongOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 11, anchorSeq: 11 },
      turnIndex: 1,
      itemKey: "alpha-ro-single",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] single-after-bash.ts",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 12, anchorSeq: 12 },
      turnIndex: 1,
      itemKey: "alpha-diff",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleDiffOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 13, anchorSeq: 13 },
      turnIndex: 1,
      itemKey: "alpha-sub-del-1",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "委派安全审查子 Agent",
      subagentSessionId: null,
      delegation: {
        delegationId: "del-sub-1",
        subagentSessionId: "sub-sec-1",
        parentSessionId: "sess-alpha",
        parentToolCallId: "tc-sub-1",
        title: "安全与协议巡检子 Agent",
        status: "completed",
      },
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 14, anchorSeq: 14 },
      turnIndex: 1,
      itemKey: "alpha-appr-main",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "请求执行高风险命令",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-main-4",
        "tc-main-exec",
        "run_command: cargo build",
        null,
        4,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 16, anchorSeq: 16 },
      turnIndex: 1,
      itemKey: "alpha-appr-sub",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "子会话请求读取凭证目录",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-sub-2",
        "tc-sub-read",
        "inspect_config",
        "sub-sec-1",
        2,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 17, anchorSeq: 17 },
      turnIndex: 1,
      itemKey: "alpha-appr-cancel",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "待本地取消审批卡片",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-local-cancel",
        "tc-local-cancel",
        "write_temp_file",
        null,
        2,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 18, anchorSeq: 18 },
      turnIndex: 1,
      itemKey: "alpha-huge-blob",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] 超大日志输出 (>256KiB)\n请按 Range 分片拉取：auriga-blob://localhost/blob-huge0123456789",
      subagentSessionId: null,
    },
  ];

  const sub1Page0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 30, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "sub1-step-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话第 1 页：开始核查 CSP 与导航白名单。",
      subagentSessionId: "sub-sec-1",
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 31, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "sub1-nested-del",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "嵌套派发孙子验证器",
      subagentSessionId: "sub-sec-1",
      delegation: {
        delegationId: "del-nested-2",
        subagentSessionId: "sub-nested-2",
        parentSessionId: "sub-sec-1",
        parentToolCallId: "tc-nested",
        title: "嵌套 WebKit 核验子 Agent",
        status: "completed",
      },
    },
  ];

  const sub1Page1: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 32, anchorSeq: 3 },
      turnIndex: 1,
      itemKey: "sub1-step-2",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话第 2 页：全部核验通过。",
      subagentSessionId: "sub-sec-1",
    },
  ];

  const nestedSubPage0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 40, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "nested-step-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "嵌套子会话步骤：WebKit overflow 检查通过。",
      subagentSessionId: "sub-nested-2",
    },
  ];

  const betaOlderItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_BETA, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "beta-older-0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "Beta 第 1 页更早冷历史提示词（零进程翻页验证）。",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_BETA, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "beta-older-cancelled-1",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: '历史未派发排队输入：<script>window.__aurigaXss=2821</script> [link](javascript:window.__aurigaXss=2822)',
      subagentSessionId: null,
      promptStatus: "cancelled_queued",
    },
  ];

  const betaItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_BETA, eventSeq: 3, anchorSeq: 3 },
      turnIndex: 1,
      itemKey: "beta-msg-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "Beta 会话首屏快照已从 transcript.db 只读加载（零活跃进程）。\n\n```ts\nexport const ready = true;\n```",
      subagentSessionId: null,
    },
  ];

  const mainHistoryBySession = new Map<string, TimelineHistoryItem[][]>([
    ["sess-alpha", [alphaOlderItems, alphaLatestItems]],
    ["sess-beta", [betaOlderItems, betaItems]],
    ["sess-archived", []],
  ]);
  const queuedPromptsBySession = new Map<
    string,
    Array<{ readonly text: string }>
  >();

  const subagentsBySession = new Map<string, SubagentIndexEntry[]>([
    [
      "sess-alpha",
      [
        {
          delegationId: "del-sub-1",
          subagentSessionId: "sub-sec-1",
          parentSessionId: "sess-alpha",
          parentAnchorSeq: 13,
          parentTurnIndex: 1,
          parentToolCallId: "tc-sub-1",
          title: "安全与协议巡检子 Agent",
          status: "completed",
          hasHistory: true,
        },
      ],
    ],
  ]);

  const emitFrame = (frame: ServerFrame) => {
    for (const listener of frameListeners) {
      listener(frame);
    }
  };

  const broadcastSessionsSummary = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "sessions_summary") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: { topic: "sessions_summary", snapshot: [...sessions] },
        });
      }
    }
  };

  const broadcastHostStatus = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "host_status") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: {
            topic: "host_status",
            snapshot: {
              nodeId,
              protocolVersion: PROTOCOL_VERSION,
              productVersion: "0.1.0-preview",
              activeSessions: sessions.filter((s) => !s.archived).length,
              remoteGatewayEnabled,
              remoteListenAddr,
              remoteTlsSpkiFingerprint: remoteTlsSpki,
              identityFingerprint: mockIdentityFp,
              keyProtection: "os_protected_user_store",
              trustTamperedCount: tamperedRecordCount,
            },
          },
        });
      }
    }
  };

  const broadcastPairedDevices = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "paired_devices") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: {
            topic: "paired_devices",
            snapshot: pairedDevices.map((d) => ({ ...d })),
          },
        });
      }
    }
  };

  const buildRemoteGatewayStatus = (): RemoteGatewayStatusResult => ({
    enabled: remoteGatewayEnabled,
    listenAddr: remoteListenAddr,
    tlsMode: remoteTlsMode,
    tlsSpkiFingerprint: remoteTlsSpki,
    activeRemoteConnections: [...remoteNodesMap.values()].filter(
      (n) => n.status === "connected",
    ).length,
    activePairingWindows,
  });

  const emitRemoteNodeState = (snap: RemoteNodeSnapshot) => {
    for (const listener of remoteNodeStateListeners) {
      listener(snap);
    }
  };

  const emitRemoteFrame = (targetNodeId: string, frame: ServerFrame) => {
    for (const listener of remoteFrameListeners) {
      listener({ nodeId: targetNodeId, frame });
    }
  };

  const emitStreamDelta = (
    streamId: string,
    delta: TimelineDelta,
    mergeMode: "append" | "replace",
    anchorSeq: number,
  ) => {
    const sess = sessions.find((s) => s.sessionId === streamId);
    const generation = sess?.generation ?? GEN_ALPHA;
    eventSeqCounter += 1;
    for (const [subId, targetStreamId] of streamSubscriptions) {
      if (targetStreamId === streamId) {
        emitFrame({
          type: "stream_delta",
          subscriptionId: subId,
          frame: {
            streamId,
            stamp: {
              generation,
              eventSeq: eventSeqCounter,
              anchorSeq,
            },
            mergeMode,
            coalesced: false,
            delta,
          },
        });
      }
    }
  };

  const respondOk = (requestId: string, response: CommandResponse) => {
    emitFrame({
      type: "command_result",
      requestId,
      outcome: { status: "ok", response },
    });
  };

  const handleCommand = (requestId: string, command: CommandPayload) => {
    commandCalls.push({
      requestId,
      action: command.action,
      payload: command.payload,
      nodeId,
    });

    const rejectUnauthorized = (message: string) => {
      emitFrame({
        type: "command_result",
        requestId,
        outcome: {
          status: "err",
          category: "unauthorized",
          message,
        },
      });
    };

    const requireRead = () => {
      if (!hasReadScope()) {
        rejectUnauthorized("当前连接范围无会话读取权限");
        return false;
      }
      return true;
    };

    const requireWrite = () => {
      if (!hasWriteScope()) {
        rejectUnauthorized("当前连接范围无会话写入权限");
        return false;
      }
      return true;
    };

    const requireAdmin = () => {
      if (!hasAdminScope()) {
        rejectUnauthorized("缺少本机管理令牌");
        return false;
      }
      return true;
    };

    switch (command.action) {
      case "host_status":
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "host_status",
          data: {
            nodeId,
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0-preview",
            activeSessions: sessions.filter((s) => !s.archived).length,
            remoteGatewayEnabled,
            remoteListenAddr,
            remoteTlsSpkiFingerprint: remoteTlsSpki,
            identityFingerprint: mockIdentityFp,
            keyProtection: "os_protected_user_store",
            trustTamperedCount: tamperedRecordCount,
          },
        });
        return;

      case "host_doctor":
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "host_doctor",
          data: {
            os: "windows",
            arch: "x86_64",
            dataDirOk: true,
            pathEntriesCount: 12,
            keyringAvailable: true,
            keyProtection: "os_protected_user_store",
            keyDegraded: false,
            trustTamperedCount: 0,
            harnesses: buildDoctorHarnesses(),
          },
        });
        return;

      case "host_backup_create": {
        if (!requireAdmin()) return;
        const cleanOutput = command.payload.outputPath.trim();
        if (!cleanOutput) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "备份输出路径不能为空",
            },
          });
          return;
        }
        respondOk(requestId, {
          action: "host_backup_create",
          data: {
            outputPath: cleanOutput,
            nodeId,
            identityFingerprint: "fp-mock-auriga-node-0123456789abcdef",
            controlSchemaVersion: 4,
            controlDbSha256: "a".repeat(64),
            byteLen: 16384,
          },
        });
        return;
      }

      case "host_shutdown":
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "host_shutdown",
          data: { accepted: true },
        });
        return;

      case "session_list": {
        if (!requireRead()) return;
        const list = command.payload.includeArchived
          ? sessions
          : sessions.filter((s) => !s.archived);
        respondOk(requestId, {
          action: "session_list",
          data: { sessions: [...list] },
        });
        return;
      }

      case "session_create": {
        if (!requireWrite()) return;
        sessionSeq += 1;
        spawnedProcessCount += 1;
        const newId = `sess-created-${sessionSeq}`;
        const newGen = `gen-created-${sessionSeq}` as TimelineGenerationToken;
        const createdCaps = mockCapabilitiesFor(command.payload.harnessId);
        const createdSummary: SessionSummary = {
          sessionId: newId,
          workspacePath: command.payload.workspacePath,
          harnessId: command.payload.harnessId,
          title: command.payload.title ?? `会话 ${sessionSeq}`,
          generation: newGen,
          isRunning: false,
          pendingApprovals: 0,
          queuedInputs: 0,
          archived: false,
          capabilities: createdCaps,
          isWorktree: false,
          worktreeCleaned: false,
        };
        sessions = [createdSummary, ...sessions];
        mainHistoryBySession.set(newId, [[]]);
        respondOk(requestId, {
          action: "session_create",
          data: { sessionId: newId, generation: newGen, capabilities: createdCaps },
        });
        broadcastSessionsSummary();
        return;
      }

      case "session_prewarm": {
        if (!requireWrite()) return;
        const p = command.payload;
        const sid = p.sessionId.trim();
        const sess = sessions.find((s) => s.sessionId === sid);
        if (!sid || !sess) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: `未找到会话：${p.sessionId}`,
            },
          });
          return;
        }
        const finishPrewarm = () => {
          const shouldFail = prewarmFailAll || prewarmFailNext;
          prewarmFailNext = false;
          if (shouldFail) {
            emitFrame({
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "internal_unavailable",
                message: "模拟预热唤醒失败",
              },
            });
            return;
          }
          if (!prewarmAlreadyWarm) {
            spawnedProcessCount += 1;
          }
          respondOk(requestId, {
            action: "session_prewarm",
            data: {
              sessionId: sid,
              generation: sess.generation,
              alreadyWarm: prewarmAlreadyWarm,
            },
          });
        };
        if (prewarmDelayMs > 0) {
          setTimeout(finishPrewarm, prewarmDelayMs);
        } else {
          finishPrewarm();
        }
        return;
      }

      case "session_history_page": {
        if (!requireRead()) return;
        const p = command.payload;
        if (p.subagentSessionId === "sub-sec-1") {
          const turn = p.cursorTurn ?? 0;
          const items = turn === 0 ? sub1Page0 : sub1Page1;
          respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_ALPHA,
              subagentSessionId: "sub-sec-1",
              items,
              nextCursorTurn: turn === 0 ? 1 : null,
              persistedWatermarkSeq: 40,
              hasWriteGap: false,
            },
          });
          return;
        }
        if (p.subagentSessionId === "sub-nested-2") {
          respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_ALPHA,
              subagentSessionId: "sub-nested-2",
              items: nestedSubPage0,
              nextCursorTurn: null,
              persistedWatermarkSeq: 40,
              hasWriteGap: false,
            },
          });
          return;
        }
        const pages = mainHistoryBySession.get(p.sessionId) ?? [[]];
        const targetIdx =
          p.cursorTurn === null || p.cursorTurn === undefined
            ? Math.max(0, pages.length - 1)
            : Math.max(0, Math.min(pages.length - 1, p.cursorTurn));
        const items = pages[targetIdx] ?? [];
        const nextCursorTurn = targetIdx > 0 ? targetIdx - 1 : null;
        const sess = sessions.find((s) => s.sessionId === p.sessionId);
        respondOk(requestId, {
          action: "session_history_page",
          data: {
            sessionId: p.sessionId,
            generation: sess?.generation ?? GEN_ALPHA,
            subagentSessionId: null,
            items,
            nextCursorTurn,
            persistedWatermarkSeq: 15,
            hasWriteGap: false,
          },
        });
        return;
      }

      case "session_subagents_list": {
        if (!requireRead()) return;
        const p = command.payload;
        const sess = sessions.find((s) => s.sessionId === p.sessionId);
        respondOk(requestId, {
          action: "session_subagents_list",
          data: {
            sessionId: p.sessionId,
            generation: sess?.generation ?? GEN_ALPHA,
            subagents: subagentsBySession.get(p.sessionId) ?? [],
          },
        });
        return;
      }

      case "external_sessions_list": {
        if (!requireRead()) return;
        const p = command.payload;
        if (externalListUnsupported || p.harnessId === "pi") {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "capability_unsupported",
              message: `Harness "${p.harnessId}" 不支持 session/list 外部原生会话列举`,
            },
          });
          return;
        }
        const filtered = externalSessions.filter((s) => s.harnessId === p.harnessId);
        const pageItems =
          p.cursor === "ext-page-2" ? filtered.slice(2) : filtered.slice(0, 2);
        const nextCursor =
          p.cursor !== "ext-page-2" && filtered.length > 2 ? "ext-page-2" : null;
        respondOk(requestId, {
          action: "external_sessions_list",
          data: {
            sessions: pageItems.map((item) => ({
              ...item,
              workspacePath: p.workspacePath || item.workspacePath,
            })),
            nextCursor,
          },
        });
        return;
      }

      case "external_session_preview": {
        if (!requireRead()) return;
        const p = command.payload;
        if (externalListUnsupported || p.harnessId === "pi") {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "capability_unsupported",
              message: `Harness "${p.harnessId}" 不支持 session/load 只读预览`,
            },
          });
          return;
        }
        const previewItems = externalPreviewsByNativeId.get(p.nativeSessionId) ?? [
          {
            kind: "assistant_message",
            text: `外部原生会话 ${p.nativeSessionId} 只读预览`,
            isComplete: true,
            subagentSessionId: null,
          },
        ];
        respondOk(requestId, {
          action: "external_session_preview",
          data: {
            nativeSessionId: p.nativeSessionId,
            items: [...previewItems],
            truncated: truncatedExternalPreviewIds.has(p.nativeSessionId),
          },
        });
        return;
      }

      case "external_session_prompt": {
        if (!requireWrite()) return;
        const p = command.payload;
        const existingExt = externalSessions.find(
          (s) => s.nativeSessionId === p.nativeSessionId && s.harnessId === p.harnessId,
        );
        let boundSessionId = existingExt?.registeredSessionId ?? null;
        let newlyRegistered = false;
        let generation = GEN_ALPHA;

        if (!boundSessionId) {
          sessionSeq += 1;
          spawnedProcessCount += 1;
          newlyRegistered = true;
          boundSessionId = `sess-ext-${sessionSeq}`;
          generation = `gen-ext-${sessionSeq}` as TimelineGenerationToken;
          const previewHistory: TimelineHistoryItem[] = (
            externalPreviewsByNativeId.get(p.nativeSessionId) ?? []
          ).map((item, idx) => ({
            stamp: { generation, eventSeq: idx + 1, anchorSeq: idx + 1 },
            turnIndex: 0,
            itemKey: `ext-hist-${boundSessionId}-${idx}`,
            kind: item.kind,
            mergeMode: "replace",
            isComplete: item.isComplete,
            text: item.text,
            subagentSessionId: item.subagentSessionId ?? null,
          }));
          const newSummary: SessionSummary = {
            sessionId: boundSessionId,
            workspacePath: p.workspacePath,
            harnessId: p.harnessId,
            title: p.title ?? existingExt?.title ?? p.nativeSessionId,
            generation,
            isRunning: Boolean(p.text && p.text.trim().length > 0),
            pendingApprovals: 0,
            queuedInputs: 0,
            archived: false,
            capabilities: mockCapabilitiesFor(p.harnessId),
            isWorktree: false,
            worktreeCleaned: false,
          };
          sessions = [newSummary, ...sessions];
          mainHistoryBySession.set(boundSessionId, [previewHistory]);
          externalSessions = externalSessions.map((entry) =>
            entry.nativeSessionId === p.nativeSessionId
              ? { ...entry, registeredSessionId: boundSessionId }
              : entry,
          );
          broadcastSessionsSummary();
        } else {
          const existingSess = sessions.find((s) => s.sessionId === boundSessionId);
          generation = existingSess?.generation ?? GEN_ALPHA;
        }

        const promptText = p.text?.trim() ?? "";
        const runId = promptText.length > 0 ? `run-ext-${++eventSeqCounter}` : null;
        respondOk(requestId, {
          action: "external_session_prompt",
          data: {
            sessionId: boundSessionId,
            generation,
            runId,
            newlyRegistered,
          },
        });
        if (promptText.length > 0) {
          const anchor = ++nextAnchorSeq;
          const newUserItem: TimelineHistoryItem = {
            stamp: { generation, eventSeq: ++eventSeqCounter, anchorSeq: anchor },
            turnIndex: 1,
            itemKey: `ext-user-${anchor}`,
            kind: "user_prompt",
            mergeMode: "replace",
            isComplete: true,
            text: promptText,
            subagentSessionId: null,
          };
          const pages = mainHistoryBySession.get(boundSessionId) ?? [[]];
          const lastIdx = Math.max(0, pages.length - 1);
          const updatedLast = [...(pages[lastIdx] ?? []), newUserItem];
          pages[lastIdx] = updatedLast;
          mainHistoryBySession.set(boundSessionId, pages);
          emitStreamDelta(
            boundSessionId,
            {
              itemKey: newUserItem.itemKey,
              kind: "user_prompt",
              turnIndex: 1,
              isComplete: true,
              textDelta: promptText,
              subagentSessionId: null,
            },
            "replace",
            anchor,
          );
        }
        return;
      }

      case "session_prompt": {
        if (!requireWrite()) return;
        const p = command.payload;
        spawnedProcessCount += 1;
        const existing = sessions.find((s) => s.sessionId === p.sessionId);
        const wasRunning = existing?.isRunning ?? false;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId
            ? {
                ...s,
                isRunning: true,
                queuedInputs: wasRunning ? s.queuedInputs + 1 : s.queuedInputs,
              }
            : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_prompt",
          data: { sessionId: p.sessionId, runId: `run-${++eventSeqCounter}` },
        });
        if (wasRunning) {
          // 运行中排队提示词在真正派发前不得提前占坑时间线。
          const queued = queuedPromptsBySession.get(p.sessionId) ?? [];
          queued.push({ text: p.text });
          queuedPromptsBySession.set(p.sessionId, queued);
          return;
        }
        const anchor = ++nextAnchorSeq;
        emitStreamDelta(
          p.sessionId,
          {
            itemKey: `user-${anchor}`,
            kind: "user_prompt",
            turnIndex: 2,
            isComplete: true,
            textDelta: p.text,
            subagentSessionId: null,
          },
          "replace",
          anchor,
        );
        return;
      }

      case "session_cancel": {
        if (!requireWrite()) return;
        const p = command.payload;
        const drainedQueued = queuedPromptsBySession.get(p.sessionId) ?? [];
        queuedPromptsBySession.delete(p.sessionId);
        const targetSess = sessions.find((s) => s.sessionId === p.sessionId);
        const targetGen = targetSess?.generation ?? GEN_ALPHA;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId
            ? { ...s, isRunning: false, queuedInputs: 0 }
            : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_cancel",
          data: { accepted: true },
        });
        // 将运行中未曾派发的排队提示词按 FIFO 终态留痕并同步写入历史快照。
        if (drainedQueued.length > 0) {
          const pages = mainHistoryBySession.get(p.sessionId) ?? [[]];
          const lastIdx = Math.max(0, pages.length - 1);
          const tail = [...(pages[lastIdx] ?? [])];
          for (const queued of drainedQueued) {
            const anchor = ++nextAnchorSeq;
            const itemKey = `user-${anchor}`;
            const turnIndex = tail.reduce((maxT, it) => Math.max(maxT, it.turnIndex), 0) + 1;
            const histItem: TimelineHistoryItem = {
              stamp: { generation: targetGen, eventSeq: ++eventSeqCounter, anchorSeq: anchor },
              turnIndex,
              itemKey,
              kind: "user_prompt",
              mergeMode: "replace",
              isComplete: true,
              text: queued.text,
              subagentSessionId: null,
              promptStatus: "cancelled_queued",
            };
            tail.push(histItem);
            emitStreamDelta(
              p.sessionId,
              {
                itemKey,
                kind: "user_prompt",
                turnIndex,
                isComplete: true,
                textDelta: queued.text,
                subagentSessionId: null,
                promptStatus: "cancelled_queued",
              },
              "replace",
              anchor,
            );
          }
          pages[lastIdx] = tail;
          mainHistoryBySession.set(p.sessionId, pages);
        }
        return;
      }

      case "approval_decide": {
        if (!requireWrite()) return;
        const p = command.payload;
        const finishDecide = () => {
          const isSelected = p.decision.outcome === "selected";
          const cardMeta =
            p.approvalId === "appr-main-4"
              ? {
                  itemKey: "alpha-appr-main",
                  anchorSeq: 14,
                  baseCard: makeApprovalCard(
                    "appr-main-4",
                    "tc-main-exec",
                    "run_command: cargo build",
                    null,
                    4,
                  ),
                }
              : p.approvalId === "appr-local-cancel"
                ? {
                    itemKey: "alpha-appr-cancel",
                    anchorSeq: 17,
                    baseCard: makeApprovalCard(
                      "appr-local-cancel",
                      "tc-local-cancel",
                      "write_temp_file",
                      null,
                      2,
                    ),
                  }
                : {
                    itemKey: "alpha-appr-sub",
                    anchorSeq: 16,
                    baseCard: makeApprovalCard(
                      "appr-sub-2",
                      "tc-sub-read",
                      "inspect_config",
                      "sub-sec-1",
                      2,
                    ),
                  };
          emitStreamDelta(
            p.sessionId,
            {
              itemKey: cardMeta.itemKey,
              kind: "approval_card",
              turnIndex: 1,
              isComplete: true,
              textDelta: null,
              subagentSessionId: null,
              approvalCard: {
                ...cardMeta.baseCard,
                status: isSelected ? "approved" : "cancelled",
                selectedOptionId:
                  p.decision.outcome === "selected" ? p.decision.optionId : null,
              },
            },
            "replace",
            cardMeta.anchorSeq,
          );
          sessions = sessions.map((s) =>
            s.sessionId === p.sessionId
              ? { ...s, pendingApprovals: Math.max(0, s.pendingApprovals - 1) }
              : s,
          );
          broadcastSessionsSummary();
          respondOk(requestId, {
            action: "approval_decide",
            data: {
              sessionId: p.sessionId,
              approvalId: p.approvalId,
              applied: true,
            },
          });
        };
        if (approvalDelayMs > 0) {
          setTimeout(finishDecide, approvalDelayMs);
        } else {
          finishDecide();
        }
        return;
      }

      case "blob_lease_release": {
        if (!requireWrite()) return;
        releasedBlobIds.push(command.payload.blobId);
        respondOk(requestId, {
          action: "blob_lease_release",
          data: { accepted: true },
        });
        return;
      }

      case "session_archive": {
        if (!requireWrite()) return;
        const p = command.payload;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId ? { ...s, archived: p.archived } : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_archive",
          data: { sessionId: p.sessionId, archived: p.archived },
        });
        return;
      }

      case "session_delete_hard": {
        if (!requireWrite()) return;
        const p = command.payload;
        sessions = sessions.filter((s) => s.sessionId !== p.sessionId);
        mainHistoryBySession.delete(p.sessionId);
        queuedPromptsBySession.delete(p.sessionId);
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_delete_hard",
          data: {
            sessionId: p.sessionId,
            deleted: true,
            nativeDeleteAttempted: false,
            nativeDeleteSucceeded: false,
          },
        });
        return;
      }

      case "remote_status": {
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "remote_status",
          data: buildRemoteGatewayStatus(),
        });
        return;
      }

      case "remote_enable": {
        if (!requireAdmin()) return;
        remoteGatewayEnableCalls += 1;
        const p = command.payload;
        const requestedAddr = p.listenAddr?.trim() || "127.0.0.1:0";
        const resolvedAddr = requestedAddr.endsWith(":0")
          ? requestedAddr.replace(/:0$/, ":48443")
          : requestedAddr;
        const isCustom = Boolean(p.tlsCertPemPath?.trim() && p.tlsKeyPemPath?.trim());
        remoteGatewayEnabled = true;
        remoteListenAddr = resolvedAddr;
        remoteTlsMode = isCustom ? "custom_certificate" : "self_signed_spki_pinned";
        remoteTlsSpki = isCustom ? mockCustomCertSpki : mockIdentityFp;
        broadcastHostStatus();
        respondOk(requestId, {
          action: "remote_enable",
          data: buildRemoteGatewayStatus(),
        });
        return;
      }

      case "remote_disable": {
        if (!requireAdmin()) return;
        remoteGatewayEnabled = false;
        remoteListenAddr = null;
        remoteTlsMode = null;
        remoteTlsSpki = null;
        activePairingWindows = 0;
        broadcastHostStatus();
        respondOk(requestId, {
          action: "remote_disable",
          data: buildRemoteGatewayStatus(),
        });
        return;
      }

      case "remote_pairing_code": {
        if (!requireAdmin()) return;
        if (!remoteGatewayEnabled || !remoteListenAddr || !remoteTlsSpki) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "请先开启远程网关后再签发短期配对码",
            },
          });
          return;
        }
        const p = command.payload;
        const ttlSec = p.ttlSeconds ?? 300;
        if (ttlSec < 30 || ttlSec > 600) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "TTL 须在 30 至 600 秒之间",
            },
          });
          return;
        }
        const advertiseUrl = p.advertiseUrl?.trim() || `https://${remoteListenAddr}`;
        const expiresAtMs = Date.now() + ttlSec * 1000;
        const mockTok = `mock_tok_${Date.now().toString(36)}`;
        const payloadJson = JSON.stringify({
          v: 1,
          url: advertiseUrl,
          nodeId,
          spkiSha256: remoteTlsSpki,
          pairingToken: mockTok,
          expiresAtMs,
        });
        const pairingCode = `auriga-pair:v1:${encodeBase64UrlUtf8(payloadJson)}`;
        activePairingWindows += 1;
        respondOk(requestId, {
          action: "remote_pairing_code",
          data: {
            pairingCode,
            pairingToken: mockTok,
            advertiseUrl,
            nodeId,
            tlsSpkiFingerprint: remoteTlsSpki,
            expiresAtMs,
          },
        });
        return;
      }

      case "pairing_requests_list": {
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "pairing_requests_list",
          data: {
            requests: pendingPairingRequests.map((r) => ({ ...r })),
          },
        });
        return;
      }

      case "pairing_request_decide": {
        if (!requireAdmin()) return;
        const p = command.payload;
        const target = pendingPairingRequests.find((r) => r.requestId === p.requestId);
        if (!target) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: `未找到待审配对请求：${p.requestId}`,
            },
          });
          return;
        }
        pendingPairingRequests = pendingPairingRequests.filter(
          (r) => r.requestId !== p.requestId,
        );
        let approvedDevice: PairedDeviceSummary | null = null;
        if (p.approve) {
          const boundForNotifier = pairedDevices.filter(
            (d) =>
              d.role === "client" &&
              !d.revoked &&
              d.pushTargetConfigured === true &&
              d.pushBindingNotifierId === target.deviceId,
          ).length;
          const createdDevice: PairedDeviceSummary =
            target.role === "notifier"
              ? {
                  deviceId: target.deviceId,
                  role: target.role,
                  revoked: false,
                  authGeneration: 1,
                  publicKeyFingerprint: target.publicKeyFingerprint,
                  boundPushTargetCount: boundForNotifier,
                }
              : {
                  deviceId: target.deviceId,
                  role: target.role,
                  revoked: false,
                  authGeneration: 1,
                  publicKeyFingerprint: target.publicKeyFingerprint,
                  pushTargetConfigured: false,
                  pushBindingNotifierId: null,
                };
          approvedDevice = createdDevice;
          pairedDevices = [
            ...pairedDevices.filter((d) => d.deviceId !== target.deviceId),
            createdDevice,
          ];
          broadcastPairedDevices();
        }
        respondOk(requestId, {
          action: "pairing_request_decide",
          data: {
            requestId: p.requestId,
            status: p.approve ? "approved" : "rejected",
            approvedDevice,
          },
        });
        return;
      }

      case "device_list": {
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "device_list",
          data: {
            devices: pairedDevices.map((d) => ({ ...d })),
            tamperedRecordCount,
          },
        });
        return;
      }

      case "device_revoke": {
        if (!requireAdmin()) return;
        const p = command.payload;
        let updatedGen: number | null = null;
        let revokedAny = false;
        let revokedRole: string | null = null;
        pairedDevices = pairedDevices.map((d) => {
          if (d.deviceId === p.deviceId && !d.revoked) {
            revokedAny = true;
            revokedRole = d.role;
            updatedGen = d.authGeneration + 1;
            return {
              ...d,
              revoked: true,
              authGeneration: updatedGen,
              ...(d.role === "notifier" ? { boundPushTargetCount: 0 } : {}),
              ...(d.role === "client"
                ? { pushTargetConfigured: false, pushBindingNotifierId: null }
                : {}),
            };
          }
          return d;
        });
        if (revokedAny && revokedRole === "notifier") {
          for (const [cid, sec] of mockBackendPushSecrets.entries()) {
            if (sec.notifierDeviceId === p.deviceId) {
              mockBackendPushSecrets.delete(cid);
            }
          }
          pairedDevices = pairedDevices.map((d) =>
            d.role === "client" && d.pushBindingNotifierId === p.deviceId
              ? { ...d, pushTargetConfigured: false, pushBindingNotifierId: null }
              : d,
          );
        } else if (revokedAny && revokedRole === "client") {
          const prevSec = mockBackendPushSecrets.get(p.deviceId);
          mockBackendPushSecrets.delete(p.deviceId);
          if (prevSec) {
            pairedDevices = pairedDevices.map((d) =>
              d.deviceId === prevSec.notifierDeviceId && !d.revoked
                ? {
                    ...d,
                    boundPushTargetCount: Math.max(0, (d.boundPushTargetCount ?? 0) - 1),
                  }
                : d,
            );
          }
        }
        broadcastPairedDevices();
        respondOk(requestId, {
          action: "device_revoke",
          data: {
            deviceId: p.deviceId,
            revoked: revokedAny,
            authGeneration: updatedGen,
          },
        });
        return;
      }

      case "session_rename":
      case "session_config_update":
      case "elicitation_respond": {
        if (!requireWrite()) return;
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "capability_unsupported",
            message: `指令 ${command.action} 暂未启用`,
          },
        });
        return;
      }

      case "workspace_files_list":
      case "workspace_read_file": {
        if (!requireRead()) return;
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "capability_unsupported",
            message: `指令 ${command.action} 暂未启用`,
          },
        });
        return;
      }

      case "harness_config_list": {
        if (!requireAdmin()) return;
        const harnesses = ["codex", "pi", "agy"]
          .map((id) => {
            const st = harnessStates.get(id);
            return st ? toRuntimeItem(id, st) : null;
          })
          .filter((x): x is HarnessRuntimeConfigItem => x !== null);
        respondOk(requestId, {
          action: "harness_config_list",
          data: {
            harnesses,
            globalMaxConcurrentProcesses: 8,
            activeRootProcesses: 0,
          },
        });
        return;
      }

      case "harness_config_update": {
        if (!requireAdmin()) return;
        const p = command.payload;
        const hid = p.harnessId.trim();
        const existing = harnessStates.get(hid);
        if (!existing) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: `未知 Harness：${hid}`,
            },
          });
          return;
        }
        const customTrim = p.customProgram?.trim() || null;
        if (customTrim && /\.(cmd|bat)$/i.test(customTrim)) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "Windows 禁止配置 .cmd / .bat 批处理包装脚本，请使用原生 .exe",
            },
          });
          return;
        }
        existing.enabled = p.enabled;
        existing.customProgram = customTrim;
        if (p.maxConcurrentProcesses !== null && p.maxConcurrentProcesses !== undefined) {
          existing.maxConcurrentProcesses = Math.min(
            existing.maxConcurrentProcessesLimit,
            Math.max(existing.minConcurrentProcesses, Math.floor(p.maxConcurrentProcesses)),
          );
        }
        respondOk(requestId, {
          action: "harness_config_update",
          data: toRuntimeItem(hid, existing),
        });
        return;
      }

      case "host_concurrency_update": {
        if (!requireAdmin()) return;
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "capability_unsupported",
            message: "host_concurrency_update 暂未启用",
          },
        });
        return;
      }

      case "harness_circuit_reset": {
        if (!requireAdmin()) return;
        const hid = command.payload.harnessId.trim();
        const existing = harnessStates.get(hid);
        if (!existing) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: `未知 Harness：${hid}`,
            },
          });
          return;
        }
        existing.circuitState = "closed";
        existing.circuitReason = "none";
        existing.circuitOpenedAtMs = null;
        existing.circuitDetail = null;
        respondOk(requestId, {
          action: "harness_circuit_reset",
          data: toRuntimeItem(hid, existing),
        });
        return;
      }

      case "storage_stats": {
        if (!hasReadScope() && !hasAdminScope()) {
          rejectUnauthorized("当前连接范围无存储账单查看权限");
          return;
        }
        const sanitizedDirs = localStorageStats.nativeHarnessDirs.map((dir) =>
          grantedScope === "remote_client" ? { ...dir, displayPath: null } : { ...dir },
        );
        respondOk(requestId, {
          action: "storage_stats",
          data: {
            ...localStorageStats,
            nativeHarnessDirs: sanitizedDirs,
            softWarnings: localStorageStats.softWarnings.map((w) => ({ ...w })),
          },
        });
        return;
      }

      case "storage_compact_cold": {
        if (!hasWriteScope() && !hasAdminScope()) {
          rejectUnauthorized("当前连接范围无冷态存储瘦身权限");
          return;
        }
        const compacted = applyMockColdCompaction(localStorageStats);
        localStorageStats = compacted.next;
        respondOk(requestId, {
          action: "storage_compact_cold",
          data: compacted.report,
        });
        return;
      }

      default: {
        const fallbackAction = (command as { readonly action: string }).action;
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "capability_unsupported",
            message: `Mock 宿主暂未实现指令：${fallbackAction}`,
          },
        });
      }
    }
  };

  const welcomeFrame: WelcomeFrame = {
    nodeId,
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-preview",
    grantedScope,
    acceptedFeatures: ["cursor_stream", "sessions_summary"],
  };

  const createChannelTransport = (): FrameSessionTransport => {
    const channel: RawFrameChannel = {
      preAuthorizedWelcome: async () => welcomeFrame,
      async send(frame: ClientFrame): Promise<void> {
        if (frame.type === "subscribe") {
          if (frame.target.kind === "watch") {
            const topic = frame.target.topic;
            const authorized =
              (topic === "host_status" && (hasReadScope() || hasAdminScope())) ||
              (topic === "paired_devices" && hasAdminScope()) ||
              (topic === "sessions_summary" && hasReadScope()) ||
              (topic === "attention_digest" && hasNotifierScope());
            if (!authorized) {
              queueMicrotask(() => {
                emitFrame({
                  type: "subscription_rejected",
                  subscriptionId: frame.subscriptionId,
                  category: "unauthorized",
                  message: `当前连接范围无权订阅主题 ${topic}`,
                });
              });
              return;
            }
            watchSubscriptions.set(frame.subscriptionId, topic);
            queueMicrotask(() => {
              if (topic === "sessions_summary") {
                broadcastSessionsSummary();
              } else if (topic === "host_status") {
                broadcastHostStatus();
              } else if (topic === "paired_devices") {
                broadcastPairedDevices();
              }
            });
          } else {
            if (!hasReadScope()) {
              queueMicrotask(() => {
                emitFrame({
                  type: "subscription_rejected",
                  subscriptionId: frame.subscriptionId,
                  category: "unauthorized",
                  message: "当前连接范围无会话流读取权限",
                });
              });
              return;
            }
            streamSubscriptions.set(frame.subscriptionId, frame.target.streamId);
            frameTrace.push(`subscribe:cursor_stream:${frame.target.streamId}`);
          }
          return;
        }
        if (frame.type === "unsubscribe") {
          watchSubscriptions.delete(frame.subscriptionId);
          streamSubscriptions.delete(frame.subscriptionId);
          return;
        }
        if (frame.type === "command") {
          frameTrace.push(`command:${frame.command.action}`);
          queueMicrotask(() => {
            handleCommand(frame.requestId, frame.command);
          });
        }
      },
      onFrame(handler) {
        frameListeners.add(handler);
        return () => {
          frameListeners.delete(handler);
        };
      },
      onDisconnect(handler) {
        disconnectListeners.add(handler);
        return () => {
          disconnectListeners.delete(handler);
        };
      },
    };
    return new FrameSessionTransport(channel);
  };

  const transport = createChannelTransport();

  const host: MockHostTestHandle = {
    getCommandCalls: () => [...commandCalls],
    getFrameTrace: () => [...frameTrace],
    getReleasedBlobIds: () => [...releasedBlobIds],
    getSpawnedProcessCount: () => spawnedProcessCount,
    pushPairedDevicesWatchSnapshot: (nextDevices) => {
      pairedDevices = nextDevices.map((d) => ({ ...d }));
      broadcastPairedDevices();
    },
    injectPushGovernanceFixture: () => {
      const secretHpkePubkey = "BMOCK_SECRET_HPKE_PUBKEY_DO_NOT_LEAK_DOM_9999";
      const secretPushTargetId = "pt_0123456789abcdef0123456789abcdef";
      const notifierDeviceId = "dev_notifier_beta";
      const clientDeviceId = "dev_mobile_bound";
      mockBackendPushSecrets.set(clientDeviceId, {
        notifierDeviceId,
        hpkePublicKeyB64: secretHpkePubkey,
        pushTargetId: secretPushTargetId,
      });
      pairedDevices = [
        {
          deviceId: "dev_existing_workstation",
          role: "client",
          revoked: false,
          authGeneration: 1,
          publicKeyFingerprint: "abcdef0123456789".repeat(4),
          pushTargetConfigured: false,
          pushBindingNotifierId: null,
        },
        {
          deviceId: clientDeviceId,
          role: "client",
          revoked: false,
          authGeneration: 2,
          publicKeyFingerprint: "1122334455667788".repeat(4),
          pushTargetConfigured: true,
          pushBindingNotifierId: notifierDeviceId,
        },
      ];
      pendingPairingRequests = [
        {
          requestId: "req-pair-alpha",
          deviceId: "dev_mobile_alpha",
          role: "client",
          publicKeyFingerprint: "aaaa1111bbbb2222cccc3333dddd4444eeee5555ffff66661111222233334444",
          status: "pending",
          createdAtMs: 1_764_900_001_000,
          expiresAtMs: 1_764_900_301_000,
        },
        {
          requestId: "req-pair-beta",
          deviceId: notifierDeviceId,
          role: "notifier",
          publicKeyFingerprint: "9999888877776666555544443333222211110000aaaabbbbccccddddeeeeffff",
          status: "pending",
          createdAtMs: 1_764_900_002_000,
          expiresAtMs: 1_764_900_302_000,
        },
      ];
      broadcastPairedDevices();
      return {
        secretHpkePubkey,
        secretPushTargetId,
        notifierDeviceId,
        clientDeviceId,
      };
    },
    setApprovalDelayMs: (delayMs) => {
      approvalDelayMs = delayMs;
    },
    setPrewarmOptions: (opts) => {
      if (opts.delayMs !== undefined) prewarmDelayMs = opts.delayMs;
      if (opts.failNext !== undefined) prewarmFailNext = opts.failNext;
      if (opts.failAll !== undefined) prewarmFailAll = opts.failAll;
      if (opts.alreadyWarm !== undefined) prewarmAlreadyWarm = opts.alreadyWarm;
    },
    injectXssSamples: (sessionId = "sess-alpha") => {
      sessions = sessions.map((s) =>
        s.sessionId === sessionId
          ? { ...s, title: '<img src=x onerror="window.__aurigaXss=2">XSS标题' }
          : s,
      );
      broadcastSessionsSummary();
      const a1 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-msg-${a1}`,
          kind: "assistant_message",
          turnIndex: 3,
          isComplete: true,
          textDelta: [
            '<script>window.__aurigaXss=1</script>',
            '<img src=x onerror="window.__aurigaXss=2">',
            '<svg><script>window.__aurigaXss=3</script></svg>',
            "点击 [evil](javascript:window.__aurigaXss=4)",
            "或 data:text/html,<script>window.__aurigaXss=5</script>",
          ].join("\n"),
          subagentSessionId: null,
        },
        "replace",
        a1,
      );
      const a2 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-tool-${a2}`,
          kind: "tool_call",
          turnIndex: 3,
          isComplete: true,
          textDelta: [
            "[bash] xss output",
            "```diff",
            "--- a/xss.txt",
            "+++ b/xss.txt",
            "@@ -1,1 +1,2 @@",
            "-safe",
            '+<script>window.__aurigaXss=6</script>',
            "```",
          ].join("\n"),
          subagentSessionId: null,
        },
        "replace",
        a2,
      );
      const a3 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-appr-${a3}`,
          kind: "approval_card",
          turnIndex: 3,
          isComplete: false,
          textDelta: "XSS 审批卡片测试",
          subagentSessionId: null,
          approvalCard: {
            approvalId: `appr-xss-${a3}`,
            toolCallId: `tc-xss-${a3}`,
            toolName: '<img src=x onerror="window.__aurigaXss=7">bad_tool',
            status: "pending",
            selectedOptionId: null,
            options: [
              {
                optionId: "allow_once",
                optionIdRawJson: '"allow_once"',
                label: '<script>window.__aurigaXss=8</script>允许',
                kind: "allow_once",
                rawJson: "{}",
              },
            ],
            subagentSessionId: null,
          },
        },
        "replace",
        a3,
      );
    },
    injectWideOverflowSamples: (sessionId = "sess-alpha") => {
      const longToken = `WIDE_UNBREAKABLE_${"X".repeat(220)}_END`;
      sessions = sessions.map((s) =>
        s.sessionId === sessionId ? { ...s, title: longToken } : s,
      );
      broadcastSessionsSummary();
      const anchor = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `wide-msg-${anchor}`,
          kind: "assistant_message",
          turnIndex: 3,
          isComplete: true,
          textDelta: `${longToken}\n\n\`\`\`ts\nconst overflow = "${"Y".repeat(240)}";\n\`\`\``,
          subagentSessionId: null,
        },
        "replace",
        anchor,
      );
    },
    pushDeltaItem: (sessionId, itemKey, text, eventSeqOverride) => {
      const anchor = ++nextAnchorSeq;
      const sess = sessions.find((s) => s.sessionId === sessionId);
      const generation = sess?.generation ?? GEN_ALPHA;
      const seq = eventSeqOverride ?? ++eventSeqCounter;
      for (const [subId, targetStreamId] of streamSubscriptions) {
        if (targetStreamId === sessionId) {
          emitFrame({
            type: "stream_delta",
            subscriptionId: subId,
            frame: {
              streamId: sessionId,
              stamp: { generation, eventSeq: seq, anchorSeq: anchor },
              mergeMode: "replace",
              coalesced: false,
              delta: {
                itemKey,
                kind: "assistant_message",
                turnIndex: 3,
                isComplete: true,
                textDelta: text,
                subagentSessionId: null,
              },
            },
          });
        }
      }
    },
    startStreamBurst: (sessionId = "sess-alpha", count = 80) => {
      if (burstTimer !== null) {
        clearInterval(burstTimer);
      }
      const anchor = ++nextAnchorSeq;
      const itemKey = `burst-msg-${anchor}`;
      let tick = 0;
      burstTimer = setInterval(() => {
        tick += 1;
        emitStreamDelta(
          sessionId,
          {
            itemKey,
            kind: "assistant_message",
            turnIndex: 4,
            isComplete: tick >= count,
            textDelta: tick % 4 === 0 ? `replace-frame-${tick} ` : `chunk-${tick} `,
            subagentSessionId: null,
          },
          tick % 4 === 0 ? "replace" : "append",
          anchor,
        );
        sessions = sessions.map((s) =>
          s.sessionId === sessionId
            ? { ...s, isRunning: tick < count, queuedInputs: tick % 3 }
            : s,
        );
        broadcastSessionsSummary();
        if (tick >= count && burstTimer !== null) {
          clearInterval(burstTimer);
          burstTimer = null;
        }
      }, 15);
    },
    stopStreamBurst: () => {
      if (burstTimer !== null) {
        clearInterval(burstTimer);
        burstTimer = null;
      }
    },
    resolveApprovalRemotely: (sessionId, approvalId, outcome, selectedOptionId = null) => {
      const cardItemKey =
        approvalId === "appr-main-4" ? "alpha-appr-main" : "alpha-appr-sub";
      const baseCard =
        approvalId === "appr-main-4"
          ? makeApprovalCard("appr-main-4", "tc-main-exec", "run_command: cargo build", null, 4)
          : makeApprovalCard("appr-sub-2", "tc-sub-read", "inspect_config", "sub-sec-1", 2);
      emitStreamDelta(
        sessionId,
        {
          itemKey: cardItemKey,
          kind: "approval_card",
          turnIndex: 1,
          isComplete: true,
          textDelta: null,
          subagentSessionId: null,
          approvalCard: {
            ...baseCard,
            status: outcome,
            selectedOptionId: outcome === "approved" ? (selectedOptionId ?? "allow_once") : null,
          },
        },
        "replace",
        approvalId === "appr-main-4" ? 14 : 16,
      );
      sessions = sessions.map((s) =>
        s.sessionId === sessionId
          ? { ...s, pendingApprovals: Math.max(0, s.pendingApprovals - 1) }
          : s,
      );
      broadcastSessionsSummary();
    },
    setSessionsSummary: (nextSessions) => {
      sessions = [...nextSessions];
      broadcastSessionsSummary();
    },
    triggerCloseGuardWarning: (summary) => {
      for (const listener of closeGuardListeners) {
        listener(summary);
      }
    },
    triggerHostDisconnect: (reason) => {
      for (const listener of disconnectListeners) {
        listener(reason);
      }
      for (const listener of bridgeDisconnectListeners) {
        listener(reason);
      }
    },
    setNextReconnectOutcome: (outcome) => {
      nextReconnectOutcome = outcome;
    },
    getConfirmCloseWindowCalls: () => confirmCloseWindowCalls,
    getReconnectHostCalls: () => reconnectHostCalls,
    setExternalListUnsupported: (flag) => {
      externalListUnsupported = flag;
    },
    getProbeRemoteConnectionsCalls: () => probeRemoteConnectionsCalls,
    getPairingSubmitCalls: () => pairingSubmitCalls,
    getRemoteGatewayEnableCalls: () => remoteGatewayEnableCalls,
    setNextPairingOutcome: (outcome) => {
      nextPairingOutcome = outcome;
    },
    setTamperedRecordCount: (count) => {
      tamperedRecordCount = count;
    },
    setHarnessCircuitOpen: (harnessId, reason = "tos_restricted", detail) => {
      const existing = harnessStates.get(harnessId);
      if (!existing) return;
      existing.circuitState = "open";
      existing.circuitReason = reason;
      existing.circuitOpenedAtMs = Date.now();
      existing.circuitDetail =
        detail === undefined
          ? "检测到条款或账号限制 (403/ToS)，已开启风控熔断（请核查账号状态并避免高频并发）"
          : detail;
    },
    injectRemoteNodeState: (patch) => {
      const existing = remoteNodesMap.get(patch.nodeId);
      if (!existing) return;
      const updated: RemoteNodeSnapshot = { ...existing, ...patch };
      remoteNodesMap.set(patch.nodeId, updated);
      emitRemoteNodeState(updated);
    },
    addMockRemoteNode: (snap, nodeSessions = []) => {
      remoteNodesMap.set(snap.nodeId, snap);
      remoteSessionsByNode.set(snap.nodeId, [...nodeSessions]);
      emitRemoteNodeState(snap);
    },
    createBridgeTestControl: () => {
      const buildBootstrapSnapshot = (): DesktopBootstrapState => {
        const remoteNodes = [...remoteNodesMap.values()];
        if (startupMode === "pending_mode_choice") {
          return {
            connected: false,
            backing: "pending_mode_choice",
            mode: "pending_mode_choice",
            nodeId: "",
            grantedScope: "unknown",
            platform: "tauri-windows",
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0-preview",
            acceptedFeatures: [],
            remoteNodes,
          };
        }
        if (startupMode === "remote_only") {
          return {
            connected: false,
            backing: "remote_only",
            mode: "remote_only",
            nodeId: "",
            grantedScope: "unknown",
            platform: "tauri-windows",
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0-preview",
            acceptedFeatures: [],
            desktopDeviceId: "dev_desktop_preview",
            desktopKeyProtectionLevel: "os_protected_user_store",
            remoteNodes,
          };
        }
        return {
          connected: true,
          backing: "standalone_preview",
          mode: "local_host",
          localHost: {
            connected: true,
            nodeId,
            grantedScope,
            backing: "standalone_preview",
          },
          desktopDeviceId: "dev_desktop_preview",
          desktopKeyProtectionLevel: "os_protected_user_store",
          remoteNodes,
          nodeId,
          grantedScope,
          platform: "tauri-windows",
          protocolVersion: PROTOCOL_VERSION,
          productVersion: "0.1.0-preview",
          acceptedFeatures: ["cursor_stream", "sessions_summary"],
        };
      };

      const handleRemoteNodeFrame = (targetNodeId: string, frame: ClientFrame) => {
        const snap = remoteNodesMap.get(targetNodeId);
        if (!snap || snap.status !== "connected") return;
        const scope = snap.grantedScope ?? "remote_client";
        const canReadRemote = scope === "remote_client" || scope === "local_owner";
        const canWriteRemote = scope === "remote_client" || scope === "local_owner";
        let nodeSessions = remoteSessionsByNode.get(targetNodeId) ?? [];

        if (frame.type === "subscribe") {
          if (frame.target.kind === "watch" && frame.target.topic === "sessions_summary") {
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "subscription_rejected",
                subscriptionId: frame.subscriptionId,
                category: "unauthorized",
                message: "远程设备无会话列表订阅权限",
              });
              return;
            }
            const subs = remoteWatchSubs.get(targetNodeId) ?? new Set();
            subs.add({ subId: frame.subscriptionId, topic: "sessions_summary" });
            remoteWatchSubs.set(targetNodeId, subs);
            emitRemoteFrame(targetNodeId, {
              type: "watch_update",
              subscriptionId: frame.subscriptionId,
              revision: ++watchRevision,
              state: { topic: "sessions_summary", snapshot: [...nodeSessions] },
            });
          }
          return;
        }

        if (frame.type !== "command") return;
        const { requestId, command } = frame;
        commandCalls.push({
          requestId,
          action: command.action,
          payload: command.payload,
          nodeId: targetNodeId,
        });

        switch (command.action) {
          case "session_list":
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: { status: "err", category: "unauthorized", message: "无读取权限" },
              });
              return;
            }
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "session_list",
                  data: { sessions: [...nodeSessions] },
                },
              },
            });
            return;

          case "session_create": {
            if (!canWriteRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: { status: "err", category: "unauthorized", message: "无创建权限" },
              });
              return;
            }
            sessionSeq += 1;
            const createdId = `remote-${targetNodeId}-sess-${sessionSeq}`;
            const createdCaps = mockCapabilitiesFor(command.payload.harnessId);
            const createdSummary: SessionSummary = {
              sessionId: createdId,
              harnessId: command.payload.harnessId,
              workspacePath: command.payload.workspacePath,
              title: command.payload.title ?? `远程会话 ${sessionSeq}`,
              isRunning: false,
              queuedInputs: 0,
              pendingApprovals: 0,
              archived: false,
              generation: GEN_BETA,
              capabilities: createdCaps,
              isWorktree: false,
              worktreeCleaned: false,
            };
            nodeSessions = [createdSummary, ...nodeSessions];
            remoteSessionsByNode.set(targetNodeId, nodeSessions);
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "session_create",
                  data: { sessionId: createdId, generation: GEN_BETA, capabilities: createdCaps },
                },
              },
            });
            return;
          }

          case "session_history_page":
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "session_history_page",
                  data: {
                    sessionId: command.payload.sessionId,
                    subagentSessionId: command.payload.subagentSessionId ?? null,
                    generation: GEN_BETA,
                    persistedWatermarkSeq: 2,
                    hasWriteGap: false,
                    items: [
                      {
                        stamp: { generation: GEN_BETA, eventSeq: 1, anchorSeq: 1 },
                        turnIndex: 0,
                        itemKey: `remote-tool-${targetNodeId}`,
                        kind: "tool_call",
                        mergeMode: "replace",
                        isComplete: true,
                        text: [
                          `[bash] remote inspect (${targetNodeId})`,
                          ...Array.from(
                            { length: 24 },
                            (_, idx) => `remote stdout line ${idx + 1}: healthy`,
                          ),
                          "完整日志已保存：auriga-blob://localhost/blob-remote-demo-1",
                        ].join("\n"),
                        subagentSessionId: null,
                      },
                    ],
                    nextCursorTurn: null,
                  },
                },
              },
            });
            return;

          case "session_subagents_list":
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "session_subagents_list",
                  data: {
                    sessionId: command.payload.sessionId,
                    generation: GEN_BETA,
                    subagents: [],
                  },
                },
              },
            });
            return;

          case "session_prewarm": {
            if (!canWriteRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: { status: "err", category: "unauthorized", message: "无会话预热权限" },
              });
              return;
            }
            const sid = command.payload.sessionId.trim();
            const targetSess = nodeSessions.find((s) => s.sessionId === sid);
            if (!sid || !targetSess) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: { status: "err", category: "invalid_request", message: "未找到会话" },
              });
              return;
            }
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "session_prewarm",
                  data: {
                    sessionId: sid,
                    generation: targetSess.generation,
                    alreadyWarm: prewarmAlreadyWarm,
                  },
                },
              },
            });
            return;
          }

          case "storage_stats": {
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权查询存储账单",
                },
              });
              return;
            }
            const currentStats =
              remoteStorageByNode.get(targetNodeId) ?? buildInitialRemoteStorageStats();
            remoteStorageByNode.set(targetNodeId, currentStats);
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "storage_stats",
                  data: {
                    ...currentStats,
                    nativeHarnessDirs: currentStats.nativeHarnessDirs.map((dir) => ({
                      ...dir,
                      displayPath: null,
                    })),
                    softWarnings: currentStats.softWarnings.map((w) => ({ ...w })),
                  },
                },
              },
            });
            return;
          }

          case "storage_compact_cold": {
            if (!canWriteRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权执行冷态瘦身",
                },
              });
              return;
            }
            const currentStats =
              remoteStorageByNode.get(targetNodeId) ?? buildInitialRemoteStorageStats();
            const compacted = applyMockColdCompaction(currentStats);
            remoteStorageByNode.set(targetNodeId, compacted.next);
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "storage_compact_cold",
                  data: compacted.report,
                },
              },
            });
            return;
          }

          case "elicitation_respond": {
            if (!canWriteRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权响应结构化提问",
                },
              });
              return;
            }
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "capability_unsupported",
                message: `远程节点暂未启用指令：${command.action}`,
              },
            });
            return;
          }

          case "workspace_files_list":
          case "workspace_read_file": {
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权读取工作区文件",
                },
              });
              return;
            }
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "capability_unsupported",
                message: `远程节点暂未启用指令：${command.action}`,
              },
            });
            return;
          }
          default:
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "unauthorized",
                message: `远程节点无权或暂不支持指令：${command.action}`,
              },
            });
        }
      };

      return {
        onBootstrap: () => buildBootstrapSnapshot(),
        onSelectStartupMode: async (mode) => {
          startupMode = mode;
          return buildBootstrapSnapshot();
        },
        onEnableLocalHost: async () => {
          startupMode = "local_host";
          return buildBootstrapSnapshot();
        },
        subscribeCloseGuard: (handler) => {
          closeGuardListeners.add(handler);
          return () => {
            closeGuardListeners.delete(handler);
          };
        },
        subscribeHostDisconnected: (handler) => {
          bridgeDisconnectListeners.add(handler);
          return () => {
            bridgeDisconnectListeners.delete(handler);
          };
        },
        onConfirmCloseWindow: () => {
          confirmCloseWindowCalls += 1;
        },
        onReconnectHost: async () => {
          reconnectHostCalls += 1;
          if (!nextReconnectOutcome.ok) {
            throw new Error(nextReconnectOutcome.message);
          }
          watchSubscriptions.clear();
          streamSubscriptions.clear();
          return buildBootstrapSnapshot();
        },
        onSendRemoteFrame: async (targetNodeId, frame) => {
          queueMicrotask(() => handleRemoteNodeFrame(targetNodeId, frame));
        },
        subscribeRemoteServerFrame: (handler) => {
          remoteFrameListeners.add(handler);
          return () => {
            remoteFrameListeners.delete(handler);
          };
        },
        subscribeRemoteNodeState: (handler) => {
          remoteNodeStateListeners.add(handler);
          return () => {
            remoteNodeStateListeners.delete(handler);
          };
        },
        onListRemoteNodes: async () => [...remoteNodesMap.values()],
        onPreviewPairingCode: async (rawCode) => {
          const parsed = parsePairingCodeClientSide(rawCode);
          if (!parsed.ok) {
            throw new Error(parsed.message);
          }
          return parsed.preview;
        },
        onSubmitPairing: async (rawCode, label) => {
          pairingSubmitCalls += 1;
          const parsed = parsePairingCodeClientSide(rawCode);
          if (!parsed.ok) {
            throw new Error(parsed.message);
          }
          const sid = `pair-sess-${pairingSubmitCalls}`;
          const reqId = `req-2a-${pairingSubmitCalls}`;
          pairingSessions.set(sid, {
            nodeId: parsed.preview.nodeId,
            url: parsed.preview.url,
            spkiSha256: parsed.preview.spkiSha256,
            label: label?.trim() || parsed.preview.nodeId,
            requestId: reqId,
            expiresAtMs: parsed.preview.expiresAtMs || Date.now() + 300_000,
            pollCount: 0,
          });
          return {
            pairingSessionId: sid,
            nodeId: parsed.preview.nodeId,
            requestId: reqId,
            status: "pending",
            expiresAtMs: parsed.preview.expiresAtMs || Date.now() + 300_000,
          };
        },
        onPollPairing: async (pairingSessionId): Promise<PairingPollView> => {
          const rec = pairingSessions.get(pairingSessionId);
          if (!rec) {
            throw new Error("配对会话不存在或已清理");
          }
          rec.pollCount += 1;
          if (rec.pollCount === 1) {
            return {
              pairingSessionId,
              nodeId: rec.nodeId,
              requestId: rec.requestId,
              status: "pending",
              expiresAtMs: rec.expiresAtMs,
              node: null,
            };
          }
          pairingSessions.delete(pairingSessionId);
          if (nextPairingOutcome !== "approved") {
            return {
              pairingSessionId,
              nodeId: rec.nodeId,
              requestId: rec.requestId,
              status: nextPairingOutcome,
              expiresAtMs: rec.expiresAtMs,
              node: null,
            };
          }
          const newNode: RemoteNodeSnapshot = {
            nodeId: rec.nodeId,
            label: rec.label,
            url: rec.url,
            spkiSha256: rec.spkiSha256,
            spkiGroupedFingerprint: formatSpkiGrouped(rec.spkiSha256),
            status: "connected",
            disconnectCategory: null,
            errorMessage: null,
            grantedScope: "remote_client",
            acceptedFeatures: ["cursor_stream", "sessions_summary"],
            addedAtMs: Date.now(),
            autoReconnectAttempts: 0,
            connectionGeneration: 1,
            pingSentCount: 0,
          };
          remoteNodesMap.set(rec.nodeId, newNode);
          if (!remoteSessionsByNode.has(rec.nodeId)) {
            remoteSessionsByNode.set(rec.nodeId, [
              {
                sessionId: `sess-${rec.nodeId}-1`,
                harnessId: "codex",
                workspacePath: "/srv/remote-ws",
                title: `${rec.label} 默认会话`,
                isRunning: false,
                queuedInputs: 0,
                pendingApprovals: 0,
                archived: false,
                generation: GEN_BETA,
                capabilities: mockCapabilitiesFor("codex"),
                isWorktree: false,
                worktreeCleaned: false,
              },
            ]);
          }
          emitRemoteNodeState(newNode);
          return {
            pairingSessionId,
            nodeId: rec.nodeId,
            requestId: rec.requestId,
            status: "approved",
            expiresAtMs: rec.expiresAtMs,
            node: newNode,
          };
        },
        onConnectRemoteNode: async (targetId) => {
          const existing = remoteNodesMap.get(targetId);
          if (!existing) {
            throw new Error(`未知远程节点：${targetId}`);
          }
          const updated: RemoteNodeSnapshot = {
            ...existing,
            status: "connected",
            disconnectCategory: null,
            errorMessage: null,
            connectionGeneration: existing.connectionGeneration + 1,
          };
          remoteNodesMap.set(targetId, updated);
          emitRemoteNodeState(updated);
          return updated;
        },
        onDisconnectRemoteNode: async (targetId) => {
          const existing = remoteNodesMap.get(targetId);
          if (!existing) return;
          const updated: RemoteNodeSnapshot = {
            ...existing,
            status: "disconnected",
            disconnectCategory: "user_disconnected",
            errorMessage: "user_disconnected: 已由用户手动断开连接",
          };
          remoteNodesMap.set(targetId, updated);
          emitRemoteNodeState(updated);
        },
        onRemoveRemoteNode: async (targetId) => {
          remoteNodesMap.delete(targetId);
          remoteSessionsByNode.delete(targetId);
        },
        onProbeRemoteConnections: async () => {
          probeRemoteConnectionsCalls += 1;
        },
        onInspectTlsCert: async (certPath, keyPath) => {
          if (!certPath.trim() || !keyPath.trim()) {
            throw new Error("证书与私钥路径不能为空");
          }
          return {
            mode: "custom_certificate",
            spkiFingerprintHex: mockCustomCertSpki,
            spkiGroupedFingerprint: formatSpkiGrouped(mockCustomCertSpki),
          };
        },
      };
    },
    createTransport: () => createChannelTransport(),
  };

  if (typeof window !== "undefined") {
    window.__aurigaMockHost = host;
  }

  return { transport, host };
}
