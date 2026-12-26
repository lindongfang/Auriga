/**
 * 强类型 `SessionTransportPort` 正反双向编译期类型契约检查（PROT-007）。
 *
 * 仅在 `tsc --noEmit -p tests/tsconfig.json` 下检查，不会构建进应用生产产物 `dist/`。
 */

import {
  FEATURE_ATTENTION_DIGEST_HPKE_V1,
  FEATURE_PUSH_TARGET_BINDING_V1,
  WORKSPACE_READ_FILE_INLINE_MAX_BYTES,
  WORKSPACE_READ_FILE_MAX_BYTES,
  type ApprovalCardPayload,
  type ApprovalDecidedResult,
  type AttentionDigestEnvelope,
  type AttentionDigestPlaintext,
  type ExtensionCommand,
  type ExtensionStatus,
  type ContractErrorCategory,
  type DeviceListResult,
  type DeviceRevokeResult,
  type DiagnosticNoticeKind,
  type DiagnosticNoticePayload,
  type DriverTrackWire,
  type ElicitationAnswerSnapshot,
  type ElicitationCardPayload,
  type ElicitationCardStatus,
  type ElicitationDecisionInput,
  type ElicitationMode,
  type ElicitationOpenUrlResult,
  type ElicitationOptionWire,
  type ElicitationQuestionAnswerWire,
  type ElicitationQuestionWire,
  type ElicitationRespondedResult,
  type ElicitationUrlAuthWire,
  type EmptyCommandAck,
  type ExternalSessionPreviewResult,
  type ExternalSessionPromptResult,
  type ExternalSessionsListResult,
  type FileDiffChangeKind,
  type FileDiffEntry,
  type FileDiffPayload,
  type HarnessCapabilities,
  type HarnessCatalogEntry,
  type HarnessConfigListResult,
  type HarnessConfigRemoveResult,
  type HarnessDoctorEntry,
  type HarnessIntegrationSource,
  type HarnessPermissionModeWire,
  type HarnessReloadEnvResult,
  type HarnessRuntimeConfigItem,
  type HostBackupCreatedResult,
  type HostCreateDirectoryResult,
  type HostDoctorSummary,
  type HostLogLevel,
  type HostStatusSnapshot,
  type KeyProtectionLevel,
  type NativeHarnessStorageRef,
  type PairedDeviceSummary,
  type PairingRequestDecidedResult,
  type PairingRequestsListResult,
  type PairingRequestStatusWire,
  type PendingPairingRequestSummary,
  type PermissionOptionWire,
  type PlanChecklistItem,
  type PlanChecklistItemStatus,
  type PlanChecklistPayload,
  type PushTargetRegisteredResult,
  type PushTargetUnregisteredResult,
  type RemoteGatewayStatusResult,
  type RemotePairingCodeResult,
  type RemoteTlsProvisioningModeWire,
  type ReviewTargetWire,
  type SessionArchivedResult,
  type SessionCreatedResult,
  type SessionMutationAck,
  type DeviceApprovedResult,
  type SessionDeletedResult,
  type SessionForkedResult,
  type SessionHistoryPageResult,
  type HistoryDetailParams,
  type HistoryDetailResult,
  type SessionListResult,
  type SessionOptionChoiceWire,
  type SessionOptionDescriptorWire,
  type SessionOptionScopeWire,
  type SessionRevertedResult,
  type SessionReviewStartedResult,
  type SessionSteeredResult,
  type SessionSubagentsListResult,
  type SessionSummary,
  type SessionTransportPort,
  type StorageCompactColdResult,
  type StorageSoftWarning,
  type StorageSoftWarningKind,
  type StorageStatsResult,
  type SubagentDelegationPayload,
  type SubagentIndexEntry,
  type SubagentStatus,
  type TimelineDelta,
  type TimelineHistoryItem,
  type TokenUsageBreakdownWire,
  type TurnIdleWarningPayload,
  type TurnPageDirectionWire,
  type TurnUsagePayload,
  type UserPromptStatus,
  type WorkspaceFileChangeKind,
  type WorkspaceFileEntryWire,
  type WorkspaceFilesListResult,
  type WorkspaceReadFileResult,
} from "@auriga/contract-client";

export async function verifyStrongCommandAndWatchTypes(
  port: SessionTransportPort,
): Promise<void> {
  // 正向匹配：sendCommand 参数与返回类型精确受 action 约束。
  const hostStatus: HostStatusSnapshot = await port.sendCommand("req-status", "host_status", {});
  const created: SessionCreatedResult = await port.sendCommand("req-create", "session_create", {
    workspacePath: "/repo",
    harnessId: "codex",
    title: null,
  });
  const canceled: EmptyCommandAck = await port.sendCommand("req-cancel", "session_cancel", {
    sessionId: created.sessionId,
  });
  const decided: ApprovalDecidedResult = await port.sendCommand("req-decide", "approval_decide", {
    sessionId: created.sessionId,
    approvalId: "appr-1",
    decision: {
      outcome: "selected",
      optionId: "allow_once",
    },
  });
  const decidedCancelled: ApprovalDecidedResult = await port.sendCommand(
    "req-decide-cancel",
    "approval_decide",
    {
      sessionId: created.sessionId,
      approvalId: "appr-2",
      decision: {
        outcome: "cancelled",
      },
    },
  );
  const blobReleased: EmptyCommandAck = await port.sendCommand(
    "req-blob-release",
    "blob_lease_release",
    {
      blobId: "deadbeef0123456789abcdef",
    },
  );
  const detail: HistoryDetailParams = {
    sessionId: "sess-01", generation: created.generation, itemKey: "item-1",
    field: "reasoning", revision: "rev-1", offset: 0,
  };
  const part: HistoryDetailResult = await port.sendCommand("req-detail", "history_detail", detail);
  const next: number | null | undefined = part.nextOffset;
  void next;
  // @ts-expect-error TSREF-001 详情必须包含不可变修订。
  await port.sendCommand("no-rev", "history_detail", {sessionId:"s", generation: created.generation, itemKey:"i",field:"message",offset:0});
  // @ts-expect-error TSREF-001 禁止附件寻址。
  await port.sendCommand("bad-field", "history_detail", {...detail,field:"attachment"});
  // @ts-expect-error TSREF-001 偏移是字节数。
  await port.sendCommand("bad-offset", "history_detail", {...detail,offset:"0"});
  // @ts-expect-error TSREF-001 未知动作。
  await port.sendCommand("unknown", "unknown_action", detail);
  // @ts-expect-error TSREF-001 响应类型须配对。
  const wrongDetail: SessionHistoryPageResult = part;
  void wrongDetail;
  const recovery = await port.sendCommand("req-recovery","session_history_page", {
    sessionId: "sess-01", generation: created.generation, recoveryAfterSeq: 1, targetSeq: 5, expandedScopes: ["child"],
  });
  await port.sendCommand("req-next","session_history_page", {
    sessionId: "sess-01", recoveryId: recovery.recoveryId ?? null, continuation: recovery.nextContinuation ?? null,
  });
  const histPageMinimal: SessionHistoryPageResult = await port.sendCommand(
    "req-hist-min",
    "session_history_page",
    {
      sessionId: created.sessionId,
    },
  );
  const dirWire: TurnPageDirectionWire = "forward_from_first";
  const histPageFull: SessionHistoryPageResult = await port.sendCommand(
    "req-hist-full",
    "session_history_page",
    {
      sessionId: created.sessionId,
      generation: created.generation,
      subagentSessionId: "sub-alpha",
      direction: dirWire,
      cursorTurn: 0,
      turnsPerPage: 10,
    },
  );
  const subagentsList: SessionSubagentsListResult = await port.sendCommand(
    "req-sub-list",
    "session_subagents_list",
    {
      sessionId: created.sessionId,
    },
  );
  const sessList: SessionListResult = await port.sendCommand("req-sess-list", "session_list", {
    includeArchived: false,
  });
  const sessArchived: SessionArchivedResult = await port.sendCommand(
    "req-sess-arch",
    "session_archive",
    {
      sessionId: created.sessionId,
      archived: true,
    },
  );
  const sessDeleted: SessionDeletedResult = await port.sendCommand(
    "req-sess-del",
    "session_delete_hard",
    {
      sessionId: created.sessionId,
    },
  );
  const extList: ExternalSessionsListResult = await port.sendCommand(
    "req-ext-list",
    "external_sessions_list",
    {
      workspacePath: "/repo",
      harnessId: "codex",
      cursor: "cur-1",
    },
  );
  const extPreview: ExternalSessionPreviewResult = await port.sendCommand(
    "req-ext-prev",
    "external_session_preview",
    {
      workspacePath: "/repo",
      harnessId: "codex",
      nativeSessionId: "nat-1",
    },
  );
  const extPreviewTruncated: boolean = extPreview.truncated;
  void extPreviewTruncated;
  const extPrompt: ExternalSessionPromptResult = await port.sendCommand(
    "req-ext-prompt",
    "external_session_prompt",
    {
      workspacePath: "/repo",
      harnessId: "codex",
      nativeSessionId: "nat-1",
      title: null,
      text: "continue",
      attachmentBlobIds: [],
    },
  );
  const backupCreated: HostBackupCreatedResult = await port.sendCommand(
    "req-backup",
    "host_backup_create",
    {
      outputPath: "/tmp/node.aurigabak",
    },
  );
  const devList: DeviceListResult = await port.sendCommand("req-dev-list", "device_list", {});
  const devApproved = await port.sendCommand(
    "req-dev-approve",
    "device_approve",
    {
      deviceId: "dev-phone",
      role: "client",
      publicKeyB64: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEAAAA",
    },
  );
  const devRevoked: DeviceRevokeResult = await port.sendCommand(
    "req-dev-revoke",
    "device_revoke",
    {
      deviceId: "dev-phone",
    },
  );
  // 正向匹配（PROT-017）：远程网关热插拔与待审配对请求 6 类强类型指令。
  const remoteStatus: RemoteGatewayStatusResult = await port.sendCommand(
    "req-remote-status",
    "remote_status",
    {},
  );
  const remoteEnabledDefault: RemoteGatewayStatusResult = await port.sendCommand(
    "req-remote-enable-def",
    "remote_enable",
    {},
  );
  const remoteEnabledCustom: RemoteGatewayStatusResult = await port.sendCommand(
    "req-remote-enable-custom",
    "remote_enable",
    {
      listenAddr: "127.0.0.1:8443",
      tlsCertPemPath: "/etc/auriga/cert.pem",
      tlsKeyPemPath: "/etc/auriga/key.pem",
    },
  );
  const remoteDisabled: RemoteGatewayStatusResult = await port.sendCommand(
    "req-remote-disable",
    "remote_disable",
    {},
  );
  const pairingCode: RemotePairingCodeResult = await port.sendCommand(
    "req-remote-pair-code",
    "remote_pairing_code",
    {
      advertiseUrl: "https://127.0.0.1:8443",
      ttlSeconds: 300,
    },
  );
  const pendingList: PairingRequestsListResult = await port.sendCommand(
    "req-pair-list",
    "pairing_requests_list",
    {},
  );
  const decidedPair: PairingRequestDecidedResult = await port.sendCommand(
    "req-pair-decide",
    "pairing_request_decide",
    {
      requestId: "preq_01",
      approve: true,
    },
  );
  // IVW-004 / P-01 设备授权回执只确认目标、实际角色和授权代际。
  if (decidedPair.approvedDevice) {
    const approved: DeviceApprovedResult = decidedPair.approvedDevice;
    const generation: number = approved.authGeneration;
    void generation;
    // @ts-expect-error 指纹来自待审和信任设备快照。
    void approved.publicKeyFingerprint;
    // @ts-expect-error 撤销状态只来自信任设备快照。
    void approved.revoked;
    // @ts-expect-error 授权代际不可作为字符串传递。
    const invalidGrant: DeviceApprovedResult = { ...approved, authGeneration: "1" };
    void invalidGrant;
  }
  // 正向匹配（PROT-023）：推送目标注册/注销、摘要明文与脱敏绑定摘要扩展类型。
  const ptRegistered: PushTargetRegisteredResult = await port.sendCommand(
    "req-pt-reg",
    "push_target_register",
    {
      notifierDeviceId: "notifier-1",
      hpkePublicKeyB64: "BAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    },
  );
  const ptUnregistered: PushTargetUnregisteredResult = await port.sendCommand(
    "req-pt-unreg",
    "push_target_unregister",
    {},
  );
  const hpkeFeat: "attention_digest_hpke_v1" = FEATURE_ATTENTION_DIGEST_HPKE_V1;
  const bindingFeat: "push_target_binding_v1" = FEATURE_PUSH_TARGET_BINDING_V1;
  const digestPlaintext: AttentionDigestPlaintext = {
    schemaVersion: 1,
    pendingApprovalCount: 1,
    failedRunCount: 0,
    pendingApprovalIds: ["appr-1"],
    sessionIds: ["sess-1"],
    generatedAtMs: 1_796_400_500_000,
  };
  const digestEnvelope: AttentionDigestEnvelope = {
    pushTargetId: ptRegistered.pushTargetId,
    notificationId: "notif-1",
    revision: 1,
    urgency: "alert",
    ciphertext: "AAAA",
  };
  const configuredFlag: boolean | null | undefined = devList.devices[0]!.pushTargetConfigured;
  const notifierBindingId: string | null | undefined = devList.devices[0]!.pushBindingNotifierId;
  const boundCount: number | null | undefined = devList.devices[0]!.boundPushTargetCount;
  void ptUnregistered;
  void hpkeFeat;
  void bindingFeat;
  void digestPlaintext;
  void digestEnvelope;
  void configuredFlag;
  void notifierBindingId;
  void boundCount;
  const tlsModeWire: RemoteTlsProvisioningModeWire | null | undefined = remoteStatus.tlsMode;
  const firstPending: PendingPairingRequestSummary | undefined = pendingList.requests[0];
  const pendingStatusWire: PairingRequestStatusWire | undefined = firstPending?.status;
  const remoteListenAddr: string | null | undefined = hostStatus.remoteListenAddr;
  const remoteSpkiFp: string | null | undefined = hostStatus.remoteTlsSpkiFingerprint;
  const doctorSummary: HostDoctorSummary = await port.sendCommand("req-doctor", "host_doctor", {});
  const keyProt: KeyProtectionLevel = hostStatus.keyProtection;
  const tamperedCount: number = hostStatus.trustTamperedCount;
  const docDegraded: boolean = doctorSummary.keyDegraded;
  const harnessList: HarnessConfigListResult = await port.sendCommand(
    "req-hcfg-list",
    "harness_config_list",
    {},
  );
  const harnessUpdated: HarnessRuntimeConfigItem = await port.sendCommand(
    "req-hcfg-upd",
    "harness_config_update",
    {
      harnessId: "agy",
      enabled: true,
      customProgram: "/opt/google/agy",
      defaultPermissionMode: "ask",
    },
  );
  const firstUpdatedDefaultPerm: string | null | undefined =
    harnessUpdated.defaultPermissionMode;
  void firstUpdatedDefaultPerm;
  const docHarnesses: ReadonlyArray<HarnessDoctorEntry> = doctorSummary.harnesses;
  const firstDocBinaryPath: string | null | undefined = docHarnesses[0]?.binaryPath;
  const firstRuntimeDetected: string | null | undefined = harnessUpdated.detectedProgram;
  const riskCategory: ContractErrorCategory = "harness_tos_restricted";
  void harnessList;
  void harnessUpdated;
  void docHarnesses;
  void firstDocBinaryPath;
  void firstRuntimeDetected;
  void riskCategory;
  const firstEntry: SubagentIndexEntry | undefined = subagentsList.subagents[0];
  const entryStatus: SubagentStatus | undefined = firstEntry?.status;
  const firstHistItem: TimelineHistoryItem | undefined = histPageMinimal.items[0];
  const histDelegation: SubagentDelegationPayload | null | undefined = firstHistItem?.delegation;
  const histCompactedAt: number | null | undefined = firstHistItem?.compactedAtMs;
  const histRawBytes: number | null | undefined = firstHistItem?.payloadRawBytes;
  const storageStats: StorageStatsResult = await port.sendCommand(
    "req-storage-stats",
    "storage_stats",
    {},
  );
  const storageCompactDef: StorageCompactColdResult = await port.sendCommand(
    "req-storage-compact-def",
    "storage_compact_cold",
    {},
  );
  const storageCompactAged: StorageCompactColdResult = await port.sendCommand(
    "req-storage-compact-aged",
    "storage_compact_cold",
    {
      archivedMinAgeDays: 30,
      subagentMinAgeDays: 7,
    },
  );
  const firstNativeDir: NativeHarnessStorageRef | undefined = storageStats.nativeHarnessDirs[0];
  const nativeDisplayPath: string | null | undefined = firstNativeDir?.displayPath;
  const firstWarning: StorageSoftWarning | undefined = storageStats.softWarnings[0];
  const warningKind: StorageSoftWarningKind = firstWarning?.kind ?? "unknown";
  const watermarkSeq: number = histPageFull.persistedWatermarkSeq;
  const isFirstSessArchived: boolean | undefined = sessList.sessions[0]?.archived;
  const snapLogLevel: HostLogLevel = hostStatus.effectiveLogLevel;
  const snapLogElevated: boolean = hostStatus.logLevelElevated;
  const docLogLevel: HostLogLevel = doctorSummary.effectiveLogLevel;
  const docLogElevated: boolean = doctorSummary.logLevelElevated;
  void snapLogLevel;
  void snapLogElevated;
  void docLogLevel;
  void docLogElevated;
  void hostStatus;
  void histCompactedAt;
  void histRawBytes;
  void storageCompactDef;
  void storageCompactAged;
  void nativeDisplayPath;
  void warningKind;
  void canceled;
  void decided;
  void decidedCancelled;
  void blobReleased;
  void sessArchived;
  void sessDeleted;
  void extList;
  void extPreview;
  void extPrompt;
  void backupCreated;
  void isFirstSessArchived;
  void devList;
  void devApproved;
  void devRevoked;
  void remoteStatus;
  void remoteEnabledDefault;
  void remoteEnabledCustom;
  void remoteDisabled;
  void pairingCode;
  void pendingList;
  void decidedPair;
  void tlsModeWire;
  void pendingStatusWire;
  void remoteListenAddr;
  void remoteSpkiFp;
  void keyProt;
  void tamperedCount;
  void docDegraded;
  void entryStatus;
  void histDelegation;
  void watermarkSeq;

  // 正向匹配：subscribeWatch 按 KnownWatchTopic 推导对应 WatchState 快照类型。
  const stopHostWatch = port.subscribeWatch("host_status", (frame) => {
    const rev: number = frame.revision;
    const snap: HostStatusSnapshot = frame.state;
    void rev;
    void snap;
  });
  const stopPairedDevicesWatch = port.subscribeWatch("paired_devices", (frame) => {
    const devs: ReadonlyArray<PairedDeviceSummary> = frame.state;
    const fp: string | null | undefined = devs[0]?.publicKeyFingerprint;
    void fp;
  });
  const stopSessionsWatch = port.subscribeWatch("sessions_summary", (frame) => {
    const items: ReadonlyArray<SessionSummary> = frame.state;
    const queued: number | undefined = items[0]?.queuedInputs;
    const archFlag: boolean | undefined = items[0]?.archived;
    void queued;
    void archFlag;
  });
  const stopTimeline = port.subscribeStream<TimelineDelta>(created.sessionId, {
    onFrame: (frame) => {
      const card: ApprovalCardPayload | null | undefined = frame.delta.approvalCard;
      const options: ReadonlyArray<PermissionOptionWire> | undefined = card?.options;
      const rawOptionId: string | undefined = options?.[0]?.optionIdRawJson;
      const deltaSubId: string | null | undefined = frame.delta.subagentSessionId;
      const cardSubId: string | null | undefined = card?.subagentSessionId;
      const delegationTitle: string | undefined = frame.delta.delegation?.title;
      void rawOptionId;
      void deltaSubId;
      void cardSubId;
      void delegationTitle;
    },
  });
  stopHostWatch();
  stopPairedDevicesWatch();
  stopSessionsWatch();
  stopTimeline();

  // 负向断言 1：sendCommand 不匹配参数载荷必须在编译期报错。
  // @ts-expect-error session_prompt 不能接收 host_status 的空参数载荷
  await port.sendCommand("req-bad-payload", "session_prompt", {});

  // 负向断言 2：sendCommand 返回类型与 action 不匹配必须在编译期报错。
  // @ts-expect-error host_status 响应为 HostStatusSnapshot，不能赋值给 SessionCreatedResult
  const wrongRes: SessionCreatedResult = await port.sendCommand("req-bad-res", "host_status", {});
  void wrongRes;

  // 负向断言 2b：HostLogLevel 仅接受闭合枚举字符串。
  // @ts-expect-error 严禁将任意原始 RUST_LOG 字符串赋值给 HostLogLevel
  const badLogLevel: HostLogLevel = "auriga_node=debug,sk-secret";
  void badLogLevel;

  // 负向断言 3：subscribeWatch 严禁传入未知降级值 "unknown"。
  // @ts-expect-error KnownWatchTopic 已排除 "unknown"
  port.subscribeWatch("unknown", () => {});

  // 负向断言 4：subscribeWatch 回调状态快照与订阅主题不匹配必须在编译期报错。
  port.subscribeWatch("host_status", (frame) => {
    // @ts-expect-error host_status 的状态为 HostStatusSnapshot 而非 SessionSummary[]
    const wrongState: Array<SessionSummary> = frame.state;
    void wrongState;
  });

  // 负向断言 5：approval_decide 的 selected 裁决缺少 optionId 或 blob_lease_release 返回类型误配必须在编译期报错。
  await port.sendCommand("req-bad-decide", "approval_decide", {
    sessionId: created.sessionId,
    approvalId: "appr-bad",
    // @ts-expect-error outcome 为 "selected" 时必须提供 optionId
    decision: { outcome: "selected" },
  });
  // @ts-expect-error blob_lease_release 响应为 EmptyCommandAck，不能赋值给 ApprovalDecidedResult
  const wrongLeaseRes: ApprovalDecidedResult = await port.sendCommand(
    "req-bad-lease-res",
    "blob_lease_release",
    { blobId: "deadbeef0123456789abcdef" },
  );
  void wrongLeaseRes;

  // 负向断言 6：session_history_page 传入未知字段或响应类型误配必须在编译期报错。
  await port.sendCommand("req-bad-hist", "session_history_page", {
    sessionId: created.sessionId,
    // @ts-expect-error session_history_page 不存在 unknownParam 字段
    unknownParam: 123,
  });
  // @ts-expect-error session_subagents_list 响应为 SessionSubagentsListResult，不能赋值给 SessionHistoryPageResult
  const wrongSubRes: SessionHistoryPageResult = await port.sendCommand(
    "req-bad-sub-res",
    "session_subagents_list",
    { sessionId: created.sessionId },
  );
  void wrongSubRes;

  // 负向断言 7：新增 M2-3 指令参数类型与响应类型错配必须在编译期报错。
  await port.sendCommand("req-bad-archive", "session_archive", {
    sessionId: created.sessionId,
    // @ts-expect-error session_archive 必须提供 boolean archived，不能传字符串
    archived: "true",
  });
  // @ts-expect-error host_backup_create 响应为 HostBackupCreatedResult，不能赋值给 SessionDeletedResult
  const wrongBackupRes: SessionDeletedResult = await port.sendCommand(
    "req-bad-backup-res",
    "host_backup_create",
    { outputPath: "/tmp/out.bak" },
  );
  void wrongBackupRes;

  // 负向断言 8（PROT-015）：设备管理指令与 paired_devices Watch 类型错配必须在编译期报错。
  // @ts-expect-error device_approve 必须提供 publicKeyB64
  await port.sendCommand("req-bad-approve", "device_approve", {
    deviceId: "dev-1",
    role: "client",
  });
  // @ts-expect-error device_revoke 响应为 DeviceRevokeResult，不能赋值给 DeviceListResult
  const wrongDevRes: DeviceListResult = await port.sendCommand("req-bad-revoke-res", "device_revoke", {
    deviceId: "dev-1",
  });
  void wrongDevRes;
  port.subscribeWatch("paired_devices", (frame) => {
    // @ts-expect-error paired_devices 的状态为 PairedDeviceSummary[] 而非 SessionSummary[]
    const wrongDevicesState: ReadonlyArray<SessionSummary> = frame.state;
    void wrongDevicesState;
  });

  // 负向断言 9（PROT-017）：远程网关与配对审批指令参数及返回类型错配必须在编译期报错。
  // @ts-expect-error remote_pairing_code 响应为 RemotePairingCodeResult，不能赋值给 RemoteGatewayStatusResult
  const wrongRemotePairRes: RemoteGatewayStatusResult = await port.sendCommand(
    "req-bad-remote-pair-res",
    "remote_pairing_code",
    {},
  );
  void wrongRemotePairRes;
  await port.sendCommand("req-bad-pair-decide", "pairing_request_decide", {
    requestId: "preq_01",
    // @ts-expect-error pairing_request_decide 的 approve 必须为 boolean
    approve: "yes",
  });

  // 负向断言 10（PROT-023）：推送目标绑定指令缺少公钥、企图传入 clientDeviceId 或响应类型错配。
  // @ts-expect-error push_target_register 必须提供 hpkePublicKeyB64
  await port.sendCommand("req-bad-pt-missing-key", "push_target_register", {
    notifierDeviceId: "notifier-1",
  });
  await port.sendCommand("req-bad-pt-extra-client", "push_target_register", {
    notifierDeviceId: "notifier-1",
    hpkePublicKeyB64: "BAAAA",
    // @ts-expect-error push_target_register 不允许由客户端声明 clientDeviceId
    clientDeviceId: "other-device",
  });
  // @ts-expect-error push_target_unregister 响应为 PushTargetUnregisteredResult，不能赋值给 PushTargetRegisteredResult
  const wrongPtRes: PushTargetRegisteredResult = await port.sendCommand(
    "req-bad-pt-unreg-res",
    "push_target_unregister",
    {},
  );
  void wrongPtRes;

  // 负向断言 11（PROT-018）：storage_stats 与 storage_compact_cold 参数及返回类型错配必须在编译期报错。
  await port.sendCommand("req-bad-storage-compact", "storage_compact_cold", {
    // @ts-expect-error storage_compact_cold 的 archivedMinAgeDays 必须为 number | null | undefined
    archivedMinAgeDays: "bad",
  });
  // @ts-expect-error storage_stats 响应为 StorageStatsResult，不能赋值给 StorageCompactColdResult
  const wrongStorageRes: StorageCompactColdResult = await port.sendCommand(
    "req-bad-storage-res",
    "storage_stats",
    {},
  );
  void wrongStorageRes;

  // 负向断言 12（PROT-038）：已物理清退的 session_prewarm、host_concurrency_update 与 harness_circuit_reset 必须在编译期报错。
  // @ts-expect-error PROT-038：session_prewarm 已从协议契约物理移除
  await port.sendCommand("req-bad-prewarm-removed", "session_prewarm", {
    sessionId: created.sessionId,
  });
  // @ts-expect-error PROT-038：host_concurrency_update 已从协议契约物理移除
  await port.sendCommand("req-bad-conc-removed", "host_concurrency_update", {
    globalMaxConcurrentProcesses: 8,
  });
  // @ts-expect-error PROT-038：harness_circuit_reset 已从协议契约物理移除
  await port.sendCommand("req-bad-circuit-reset-removed", "harness_circuit_reset", {
    harnessId: "agy",
  });

  // 负向断言 13（PROT-038）：Harness 配置与诊断精简后，废弃字段访问或传参必须在编译期报错。
  await port.sendCommand("req-bad-hcfg-max-conc", "harness_config_update", {
    harnessId: "agy",
    enabled: true,
    // @ts-expect-error PROT-038：HarnessConfigUpdateParams 不再存在 maxConcurrentProcesses 字段
    maxConcurrentProcesses: 2,
  });
  // @ts-expect-error PROT-038：HarnessDoctorEntry 不再存在 circuitState 字段
  const removedDoctorCircuit: unknown = docHarnesses[0]?.circuitState;
  // @ts-expect-error PROT-038：HarnessDoctorEntry 不再存在 guardrailNotice 字段
  const removedDoctorNotice: unknown = docHarnesses[0]?.guardrailNotice;
  // @ts-expect-error PROT-038：HarnessRuntimeConfigItem 不再存在 deploymentAdvisory 字段
  const removedRuntimeAdvisory: unknown = harnessUpdated.deploymentAdvisory;
  // @ts-expect-error PROT-038：诊断结果也不再携带 deploymentAdvisory
  const removedDoctorAdvisory: unknown = docHarnesses[0]?.deploymentAdvisory;
  // @ts-expect-error PROT-038：公共包不再导出熔断器状态
  type RemovedCircuit = import("@auriga/contract-client").HarnessCircuitStateWire;
  // @ts-expect-error PROT-038：公共包不再导出全局进程数默认值
  type RemovedMax = typeof import("@auriga/contract-client").DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES;
  const removedExports: [RemovedCircuit?, RemovedMax?] = [];
  void removedExports;
  void removedDoctorAdvisory;
  void removedDoctorCircuit;
  void removedDoctorNotice;
  void removedRuntimeAdvisory;

  const minimalUpd: HarnessRuntimeConfigItem = await port.sendCommand(
    "req-ok-hcfg-upd-opt",
    "harness_config_update",
    {
      harnessId: "agy",
      enabled: true,
    },
  );
  void minimalUpd;
  // @ts-expect-error harness_config_update 必须提供 boolean enabled
  await port.sendCommand("req-bad-hcfg-upd", "harness_config_update", {
    harnessId: "agy",
  });
  // @ts-expect-error harness_config_list 响应为 HarnessConfigListResult，不能赋值给 HarnessRuntimeConfigItem
  const wrongHarnessCfgRes: HarnessRuntimeConfigItem = await port.sendCommand(
    "req-bad-hcfg-list-res",
    "harness_config_list",
    {},
  );
  void wrongHarnessCfgRes;

  // 正反双向断言 14（PROT-025）：UserPromptStatus 开放枚举与 TimelineDelta/TimelineHistoryItem.promptStatus。
  const validPromptStatus: UserPromptStatus = "cancelled_queued";
  const unknownPromptStatus: UserPromptStatus = "unknown";
  const validPromptDelta: TimelineDelta = {
    itemKey: "user-1",
    kind: "user_prompt",
    turnIndex: 1,
    isComplete: true,
    textDelta: "queued-prompt",
    subagentSessionId: null,
    promptStatus: validPromptStatus,
  };
  const validPromptHistory: TimelineHistoryItem = {
    stamp: {
      generation: "gen-1" as TimelineHistoryItem["stamp"]["generation"],
      eventSeq: 1,
      anchorSeq: 1,
    },
    turnIndex: 1,
    itemKey: "user-1",
    kind: "user_prompt",
    mergeMode: "replace",
    isComplete: true,
    text: "queued-prompt",
    subagentSessionId: null,
    promptStatus: unknownPromptStatus,
  };
  void validPromptDelta;
  void validPromptHistory;
  // @ts-expect-error UserPromptStatus 不允许未知任意字符串字面量
  const invalidPromptStatus: UserPromptStatus = "dropped_silently";
  void invalidPromptStatus;

  // 正向与负向断言 15（PROT-028）：Codex 原生超集控制面强类型契约验证。
  // @ts-expect-error 创建回执不承载动态能力
  void created.capabilities;
  const current = (await port.sendCommand("read-current", "session_list", { includeArchived: false })).sessions[0]!;
  const track: DriverTrackWire = current.capabilities.driverTrack;
  const caps: HarnessCapabilities = current.capabilities;
  void track;
  void caps;

  await port.sendCommand("req-prompt-effort", "session_prompt", {
    sessionId: created.sessionId,
    text: "按高强度推理检查边界",
    attachmentBlobIds: [],
    effort: "high",
  });
  const steered: SessionSteeredResult = await port.sendCommand("req-steer", "session_steer", {
    sessionId: created.sessionId,
    text: "请聚焦鉴权路径",
    attachmentBlobIds: [],
  });
  const forked: SessionForkedResult = await port.sendCommand("req-fork", "session_fork", {
    sessionId: created.sessionId,
  });
  const reverted: SessionRevertedResult = await port.sendCommand("req-revert", "session_revert", {
    sessionId: created.sessionId,
    beforeTurnIndex: 1,
  });
  const reviewTarget: ReviewTargetWire = { type: "baseBranch", branch: "main" };
  const reviewed: SessionReviewStartedResult = await port.sendCommand("req-review", "session_review", {
    sessionId: created.sessionId,
    target: reviewTarget,
  });
  void steered;
  void forked;
  void reverted;
  void reviewed;

  const diffKind: FileDiffChangeKind = "update";
  const diffEntry: FileDiffEntry = {
    path: "src/lib.rs",
    kind: diffKind,
    movePath: null,
    byteLen: 128,
    preview: "+pub fn ok() {}",
    truncated: false,
    diffBlobId: null,
  };
  const diffPayload: FileDiffPayload = {
    itemId: "diff-1",
    files: [diffEntry],
    totalRawBytes: 128,
  };
  const usageBreakdown: TokenUsageBreakdownWire = {
    inputTokens: 100,
    cachedInputTokens: 20,
    cacheWriteInputTokens: 10,
    outputTokens: 30,
    reasoningOutputTokens: 5,
    totalTokens: 130,
  };
  const turnUsage: TurnUsagePayload = {
    last: usageBreakdown,
    total: usageBreakdown,
    modelContextWindow: 200000,
  };
  const diffDelta: TimelineDelta = {
    itemKey: "t0:diff-1",
    kind: "file_diff",
    turnIndex: 0,
    isComplete: true,
    textDelta: null,
    fileDiff: diffPayload,
    turnUsage: null,
  };
  const usageHist: TimelineHistoryItem = {
    stamp: {
      generation: created.generation,
      eventSeq: 1,
      anchorSeq: 1,
    },
    turnIndex: 0,
    itemKey: "t0:usage",
    kind: "turn_usage",
    mergeMode: "replace",
    isComplete: true,
    text: "",
    fileDiff: null,
    turnUsage,
  };
  void diffDelta;
  void usageHist;

  // @ts-expect-error PROT-028：session_steer 必须提供 attachmentBlobIds 数组
  await port.sendCommand("req-bad-steer", "session_steer", {
    sessionId: created.sessionId,
    text: "missing attachments",
  });
  await port.sendCommand("req-bad-revert-turn", "session_revert", {
    sessionId: created.sessionId,
    // @ts-expect-error PROT-028：session_revert 的 beforeTurnIndex 必须为 number
    beforeTurnIndex: "0",
  });
  // @ts-expect-error PROT-028：session_fork 响应为 SessionForkedResult，不能赋值给 SessionRevertedResult
  const wrongForkRes: SessionRevertedResult = await port.sendCommand("req-bad-fork-res", "session_fork", {
    sessionId: created.sessionId,
  });
  void wrongForkRes;
  await port.sendCommand("req-bad-review-target", "session_review", {
    sessionId: created.sessionId,
    // @ts-expect-error PROT-028：ReviewTargetWire::BaseBranch 必须提供 branch 字段
    target: { type: "baseBranch" },
  });

  // 正向与负向断言 16（PROT-032 / PROT-038）：C-01 会话重命名、动态模型/权限能力、Worktree 与 2A 角色降级契约。
  const permModeWire: HarnessPermissionModeWire = {
    id: "danger-full-access",
    label: "完全访问",
    description: "免确认执行",
    dangerous: true,
  };
  void permModeWire;

  const hcfgList: HarnessConfigListResult = await port.sendCommand("req-c01-hcfg-list", "harness_config_list", {});
  const listHarnesses: ReadonlyArray<HarnessRuntimeConfigItem> = hcfgList.harnesses;
  void listHarnesses;

  const createdWt: SessionCreatedResult = await port.sendCommand("req-c01-create-wt", "session_create", {
    workspacePath: "/repo",
    harnessId: "codex",
    title: "C01 会话",
    model: "gpt-5.4",
    permissionMode: "workspace-write",
    useWorktree: true,
    baseBranch: "main",
    newBranch: "feat/c01-wt",
  });
  const renamedSummary = await port.sendCommand("req-c01-rename", "session_rename", {
    sessionId: createdWt.sessionId,
    title: null,
  });
  const cfgUpdatedSummary = await port.sendCommand(
    "req-c01-cfg-upd",
    "session_config_update",
    {
      sessionId: createdWt.sessionId,
      model: "o4-mini",
      permissionMode: "read-only",
    },
  );
  const forkedWt: SessionForkedResult = await port.sendCommand("req-c01-fork-wt", "session_fork", {
    sessionId: createdWt.sessionId,
    useWorktree: true,
    baseBranch: "main",
    newBranch: "feat/c01-fork",
  });
  await port.sendCommand("req-c01-arch-wt", "session_archive", {
    sessionId: createdWt.sessionId,
    archived: true,
    cleanupWorktree: true,
  });
  await port.sendCommand("req-c01-del-wt", "session_delete_hard", {
    sessionId: createdWt.sessionId,
    cleanupWorktree: true,
  });
  await port.sendCommand("req-c01-pair-downgrade", "pairing_request_decide", {
    requestId: "preq_01",
    approve: true,
    grantedRole: "notifier",
  });
  // IVW-004 / P-02、P-03 变更目标只按回执标识核对，能力与配置另查摘要。
  const createdAck: SessionCreatedResult = { sessionId: createdWt.sessionId, generation: createdWt.generation };
  const mutations: SessionMutationAck[] = [renamedSummary, cfgUpdatedSummary];
  void createdAck;
  void mutations;
  // @ts-expect-error 创建回执必须带初始时间线代际。
  const noGeneration: SessionCreatedResult = { sessionId: createdWt.sessionId };
  void noGeneration;
  // @ts-expect-error 普通变更只确认字符串标识。
  const invalidTarget: SessionMutationAck = { sessionId: 42 };
  void invalidTarget;
  // @ts-expect-error 更新配置的结果不是实时模型快照。
  void cfgUpdatedSummary.model;
  // @ts-expect-error 更新配置的结果不是能力快照。
  void cfgUpdatedSummary.capabilities;
  // @ts-expect-error 改名回执不携带标题
  void renamedSummary.title;
  // @ts-expect-error 配置回执不携带实时状态
  void cfgUpdatedSummary.idleWarning;
  const sumModel: string | null | undefined = current.model;
  const sumPerm: string | null | undefined = current.permissionMode;
  const sumIsWt: boolean = current.isWorktree;
  const sumWtCleaned: boolean = current.worktreeCleaned;
  void forkedWt;
  void sumModel;
  void sumPerm;
  void sumIsWt;
  void sumWtCleaned;

  // @ts-expect-error PROT-032：session_rename 响应为 SessionMutationAck，不能赋值给 EmptyCommandAck
  const wrongRenameRes: EmptyCommandAck = await port.sendCommand("req-bad-rename-res", "session_rename", {
    sessionId: created.sessionId,
    title: "新标题",
  });
  void wrongRenameRes;

  // @ts-expect-error PROT-032：session_config_update 必须提供 sessionId
  await port.sendCommand("req-bad-cfg-upd-missing", "session_config_update", {
    model: "gpt-5.4",
  });

  await port.sendCommand("req-bad-pair-role", "pairing_request_decide", {
    requestId: "preq_01",
    approve: true,
    // @ts-expect-error PROT-032：grantedRole 必须属于 RemotePeerRole，不能传任意字面量
    grantedRole: "super_admin",
  });

  // PROT-035：C-02 新增常量、任务规划清单、多题提问卡与工作区只读文件树/内联+Blob读取正负向类型断言
  const maxFileBytes: 524288 = WORKSPACE_READ_FILE_MAX_BYTES;
  const inlineFileBytes: 131072 = WORKSPACE_READ_FILE_INLINE_MAX_BYTES;
  void maxFileBytes;
  void inlineFileBytes;

  const checklistStatus: PlanChecklistItemStatus = "in_progress";
  const checklistItem: PlanChecklistItem = {
    id: "step-1",
    text: "冻结 C-02 契约",
    status: checklistStatus,
  };
  const checklistPayload: PlanChecklistPayload = {
    title: "本轮任务清单",
    items: [checklistItem],
  };

  const elicitOption: ElicitationOptionWire = {
    id: "opt-1",
    label: "保持挂起",
    description: "不自动重放副作用",
    recommended: true,
  };
  const elicitQuestion: ElicitationQuestionWire = {
    id: "q-1",
    shortStem: "重连策略",
    prompt: "断线重连后挂起回合如何处理？",
    multiSelect: false,
    options: [elicitOption],
  };
  const elicitAnswer: ElicitationQuestionAnswerWire = {
    questionId: "q-1",
    selectedOptionIds: ["opt-1"],
  };
  const elicitSnapshot: ElicitationAnswerSnapshot = {
    answers: [elicitAnswer],
    customNote: "优先默认安全策略",
  };
  const elicitCard: ElicitationCardPayload = {
    elicitationId: "el-1",
    mode: "form",
    status: "submitted",
    questions: [elicitQuestion],
    allowCustomInput: true,
    subagentSessionId: null,
    submittedAnswer: elicitSnapshot,
  };

  const checklistDelta: TimelineDelta = {
    itemKey: "plan:t1",
    kind: "plan_checklist",
    turnIndex: 1,
    isComplete: true,
    textDelta: null,
    planChecklist: checklistPayload,
  };
  const elicitHistory: TimelineHistoryItem = {
    stamp: {
      generation: created.generation,
      eventSeq: 10,
      anchorSeq: 10,
    },
    turnIndex: 1,
    itemKey: "elicit:el-1",
    kind: "elicitation_card",
    mergeMode: "replace",
    isComplete: true,
    text: "",
    elicitationCard: elicitCard,
  };
  void checklistDelta;
  void elicitHistory;

  const submitDecision: ElicitationDecisionInput = {
    kind: "submit",
    answers: [elicitAnswer],
    customNote: "补充说明",
  };
  const elicitRes: ElicitationRespondedResult = await port.sendCommand(
    "req-c02-elicit-submit",
    "elicitation_respond",
    {
      sessionId: created.sessionId,
      elicitationId: "el-1",
      decision: submitDecision,
    },
  );
  const elicitCancelStatus: ElicitationCardStatus = (
    await port.sendCommand("req-c02-elicit-cancel", "elicitation_respond", {
      sessionId: created.sessionId,
      elicitationId: "el-2",
      decision: { kind: "cancelled" },
    })
  ).status;
  void elicitRes;
  void elicitCancelStatus;

  const changeKind: WorkspaceFileChangeKind = "modified";
  const fileEntry: WorkspaceFileEntryWire = {
    path: "crates/contract/src/lib.rs",
    changeKind,
    additions: 120,
    deletions: 4,
  };
  const filesListRes: WorkspaceFilesListResult = await port.sendCommand(
    "req-c02-ws-list",
    "workspace_files_list",
    {
      sessionId: created.sessionId,
      changedOnly: true,
      pathPrefix: "crates/",
    },
  );
  const readInlineRes: WorkspaceReadFileResult = await port.sendCommand(
    "req-c02-ws-read-inline",
    "workspace_read_file",
    {
      sessionId: created.sessionId,
      path: fileEntry.path,
      includeBase: true,
    },
  );
  const inlineContent: string | null | undefined = readInlineRes.content;
  const blobIdRef: string | null | undefined = readInlineRes.contentBlobId;
  void filesListRes;
  void inlineContent;
  void blobIdRef;

  await port.sendCommand("req-bad-elicit-kind", "elicitation_respond", {
    sessionId: created.sessionId,
    elicitationId: "el-1",
    // @ts-expect-error PROT-035：ElicitationDecisionInput 为闭合枚举，禁止传入未知 kind
    decision: { kind: "future_decision" },
  });

  // @ts-expect-error PROT-035：workspace_read_file 必须提供 path
  await port.sendCommand("req-bad-read-missing-path", "workspace_read_file", {
    sessionId: created.sessionId,
    includeBase: false,
  });

  // @ts-expect-error PROT-035：workspace_read_file 响应为 WorkspaceReadFileResult，不能赋值给 WorkspaceFilesListResult
  const wrongReadRes: WorkspaceFilesListResult = await port.sendCommand(
    "req-bad-read-res",
    "workspace_read_file",
    {
      sessionId: created.sessionId,
      path: "README.md",
      includeBase: false,
    },
  );
  void wrongReadRes;

  const createdDirRes: HostCreateDirectoryResult = await port.sendCommand(
    "req-prot-041-create-dir",
    "host_create_directory",
    {
      parentPath: "~/projects",
      name: "new-app",
    },
  );
  const createdDirPath: string = createdDirRes.path;
  const createdDirName: string = createdDirRes.name;
  const createdDirParent: string = createdDirRes.parentPath;
  void createdDirPath;
  void createdDirName;
  void createdDirParent;

  // @ts-expect-error PROT-041：host_create_directory 必须提供 name
  await port.sendCommand("req-bad-create-dir-missing-name", "host_create_directory", {
    parentPath: "~/projects",
  });

  // @ts-expect-error PROT-041：host_create_directory 响应为 HostCreateDirectoryResult，不能赋值给 EmptyCommandAck
  const wrongCreateDirRes: EmptyCommandAck = await port.sendCommand(
    "req-bad-create-dir-res",
    "host_create_directory",
    {
      parentPath: "~/projects",
      name: "new-app",
    },
  );
  void wrongCreateDirRes;

  // 正向匹配（PROT-042）：TurnIdleWarningPayload 与 SessionSummary.idleWarning
  const idleWarning: TurnIdleWarningPayload = {
    idleSecs: 605,
    triggeredAtMs: 1_796_401_000_000,
  };
  const summaryWithIdle: SessionSummary = {
    sessionId: created.sessionId,
    workspacePath: "/repo",
    harnessId: "codex",
    title: null,
    generation: created.generation,
    isRunning: true,
    pendingApprovals: 0,
    queuedInputs: 0,
    archived: false,
    capabilities: current.capabilities,
    isWorktree: false,
    worktreeCleaned: false,
    idleWarning,
  };
  const idleCheck: TurnIdleWarningPayload | null | undefined = summaryWithIdle.idleWarning;
  void idleCheck;

  // 正向匹配（PROT-043）：harness_reload_env 全量与指定驱动调用
  const reloadAllRes: HarnessReloadEnvResult = await port.sendCommand(
    "req-p3-reload-all",
    "harness_reload_env",
    {},
  );
  const reloadSingleRes: HarnessReloadEnvResult = await port.sendCommand(
    "req-p3-reload-one",
    "harness_reload_env",
    {
      harnessId: "codex",
    },
  );
  const reloadedCount: number = reloadAllRes.reloadedHarnessIds.length;
  void reloadSingleRes;
  void reloadedCount;

  // 正向匹配（PROT-044）：HarnessIntegrationSource、HarnessCatalogEntry、声明式字段与 harness_config_remove
  const declSource: HarnessIntegrationSource = "declarative_acp";
  const catalogItem: HarnessCatalogEntry = {
    harnessId: "claude-acp",
    displayName: "Claude ACP",
    driverTrack: "standard_acp",
    defaultArgs: ["--acp"],
    detectedProgram: "/usr/local/bin/claude-acp",
    installed: true,
    integrated: false,
  };
  const cfgItemDecl: HarnessRuntimeConfigItem = {
    harnessId: "claude-acp",
    enabled: true,
    customProgram: "/usr/local/bin/claude-acp",
    detectedProgram: null,
    defaultPermissionMode: null,
    capabilities: current.capabilities,
    displayName: "Claude ACP",
    customArgs: ["--acp"],
    source: declSource,
    removable: true,
  };
  const cfgUpdatedDecl: HarnessRuntimeConfigItem = await port.sendCommand(
    "req-p3-cfg-upd-decl",
    "harness_config_update",
    {
      harnessId: "claude-acp",
      enabled: true,
      displayName: "Claude ACP",
      customArgs: ["--acp"],
      source: declSource,
    },
  );
  const cfgListDecl: HarnessConfigListResult = await port.sendCommand(
    "req-p3-cfg-list-decl",
    "harness_config_list",
    {},
  );
  const catalogView: ReadonlyArray<HarnessCatalogEntry> | undefined = cfgListDecl.availableCatalog;
  const cfgRemoveRes: HarnessConfigRemoveResult = await port.sendCommand(
    "req-p3-cfg-remove",
    "harness_config_remove",
    {
      harnessId: "claude-acp",
    },
  );
  const permOptionPreserved: PermissionOptionWire = {
    optionId: "allow_once",
    optionIdRawJson: '"allow_once"',
    label: "仅本次允许",
    kind: "allow_once",
    rawJson: '{"optionId":"allow_once","kind":"allow_once"}',
  };
  void catalogItem;
  void cfgItemDecl;
  void cfgUpdatedDecl;
  void catalogView;
  void cfgRemoveRes;
  void permOptionPreserved;

  const badIdleWarning: TurnIdleWarningPayload = {
    // @ts-expect-error PROT-042：TurnIdleWarningPayload.idleSecs 不得为字符串类型
    idleSecs: "600",
    triggeredAtMs: 1_796_401_000_000,
  };
  void badIdleWarning;

  // @ts-expect-error PROT-042：TurnIdleWarningPayload 缺少必填 idleSecs
  const missingIdleSecs: TurnIdleWarningPayload = {
    triggeredAtMs: 1_796_401_000_000,
  };
  void missingIdleSecs;

  // @ts-expect-error PROT-043：harness_reload_env 响应为 HarnessReloadEnvResult，不能赋值给 HarnessConfigRemoveResult
  const wrongReloadRes: HarnessConfigRemoveResult = await port.sendCommand(
    "req-bad-reload-res",
    "harness_reload_env",
    {},
  );
  void wrongReloadRes;

  // @ts-expect-error PROT-044：harness_config_remove 必须提供必填 harnessId
  await port.sendCommand("req-bad-remove-missing-id", "harness_config_remove", {});

  // PROT-045：D10b URL 模式网页授权、elicitation_open_url（46 变体）与 DiagnosticNotice 正负向断言
  const urlMode: ElicitationMode = "url";
  const urlAuthWire: ElicitationUrlAuthWire = {
    scheme: "https",
    displayOrigin: "https://oauth.example.com",
    displayHost: "oauth.example.com",
    displayPath: "/authorize",
    hasQueryParams: true,
    message: "请打开系统浏览器完成网页登录",
    browserOpened: false,
  };
  const openUrlRes: ElicitationOpenUrlResult = await port.sendCommand(
    "req-d10b-open-url",
    "elicitation_open_url",
    {
      sessionId: created.sessionId,
      elicitationId: "el-url-1",
    },
  );
  const urlCompletedDecision: ElicitationDecisionInput = { kind: "url_auth_completed" };
  const urlRespondRes: ElicitationRespondedResult = await port.sendCommand(
    "req-d10b-url-respond",
    "elicitation_respond",
    {
      sessionId: created.sessionId,
      elicitationId: "el-url-1",
      decision: urlCompletedDecision,
    },
  );
  const diagKind: DiagnosticNoticeKind = "unsupported_reverse_request";
  const diagPayload: DiagnosticNoticePayload = {
    noticeId: "diag-1",
    kind: diagKind,
    method: "experimental/futureInteraction",
    summary: "已返回 -32601，未中断会话",
    subagentSessionId: null,
  };
  const urlCardSample: ElicitationCardPayload = {
    elicitationId: "el-url-1",
    mode: urlMode,
    status: "pending",
    allowCustomInput: false,
    subagentSessionId: null,
    submittedAnswer: null,
    questions: [],
    urlAuth: urlAuthWire,
  };
  const diagDeltaSample: TimelineDelta = {
    itemKey: "t1:diag:1",
    kind: "diagnostic_notice",
    turnIndex: 1,
    isComplete: true,
    textDelta: null,
    subagentSessionId: null,
    diagnosticNotice: diagPayload,
  };
  void openUrlRes;
  void urlRespondRes;
  void urlCardSample;
  void diagDeltaSample;

  // @ts-expect-error PROT-045：elicitation_open_url 必须提供 elicitationId
  await port.sendCommand("req-d10b-missing-elicit", "elicitation_open_url", {
    sessionId: created.sessionId,
  });

  const badUrlAuthWire: ElicitationUrlAuthWire = {
    ...urlAuthWire,
    // @ts-expect-error PROT-045：ElicitationUrlAuthWire 禁止暴露任何 rawUrl 原文字段
    rawUrl: "https://oauth.example.com/authorize?code=SECRET",
  };
  void badUrlAuthWire;

  const badUrlCompleted: ElicitationDecisionInput = {
    kind: "url_auth_completed",
    // @ts-expect-error PROT-045：url_auth_completed 不得携带 answers 字段
    answers: [],
  };
  void badUrlCompleted;

  // @ts-expect-error PROT-045：DiagnosticNoticePayload 缺少必填 noticeId
  const badDiagNotice: DiagnosticNoticePayload = {
    kind: "blocked_external_url_auth",
    summary: "拦截危险链接",
  };
  void badDiagNotice;

  // PROT-047：6 项能力边界位、optionDescriptors 与 sessionOptions / turnOptions 正负向类型断言
  const scopeSession: SessionOptionScopeWire = "session";
  const scopeTurn: SessionOptionScopeWire = "turn";
  const scopeUnknown: SessionOptionScopeWire = "unknown";
  const choiceWire: SessionOptionChoiceWire = {
    value: "balanced",
    label: "均衡",
    description: "标准配额",
  };
  const descriptorWire: SessionOptionDescriptorWire = {
    key: "thinking_budget",
    label: "思考预算",
    scope: scopeSession,
    description: "控制推理上限",
    choices: [choiceWire],
    defaultValue: "balanced",
  };
  const richCapabilities: HarnessCapabilities = {
    driverTrack: "standard_acp",
    supportsEffort: false,
    supportedEfforts: [],
    supportsSteer: false,
    supportsFork: false,
    supportsRevert: false,
    supportsReview: false,
    supportsStructuredDiff: false,
    supportsUsageTelemetry: false,
    models: ["m1"],
    defaultModel: "m1",
    permissionModes: [],
    defaultPermissionMode: null,
    supportsInteractiveApproval: true,
    supportsElicitation: true,
    supportsNativeResume: true,
    supportsExternalSessions: true,
    supportsExternalPreview: false,
    supportsImageAttachments: true,
    optionDescriptors: [descriptorWire],
  };
  const imgSupport: boolean = richCapabilities.supportsImageAttachments;
  const optScopeTurn: SessionOptionScopeWire = scopeTurn;
  const optScopeUnknown: SessionOptionScopeWire = scopeUnknown;

  await port.sendCommand("req-opt-create", "session_create", {
    workspacePath: "D:/repo",
    harnessId: "custom-acp",
    title: null,
    sessionOptions: { thinking_budget: "balanced" },
  });
  await port.sendCommand("req-opt-update", "session_config_update", {
    sessionId: created.sessionId,
    sessionOptions: { thinking_budget: "high" },
  });
  await port.sendCommand("req-opt-prompt", "session_prompt", {
    sessionId: created.sessionId,
    text: "你好",
    attachmentBlobIds: [],
    turnOptions: { turn_tag: "fast" },
  });
  await port.sendCommand("req-opt-ext-prompt", "external_session_prompt", {
    workspacePath: "D:/repo",
    harnessId: "custom-acp",
    nativeSessionId: "nat-1",
    attachmentBlobIds: [],
    turnOptions: { turn_tag: "fast" },
  });

  const optSummary: SessionSummary = {
    sessionId: created.sessionId,
    workspacePath: "D:/repo",
    harnessId: "custom-acp",
    title: null,
    generation: created.generation,
    isRunning: false,
    pendingApprovals: 0,
    queuedInputs: 0,
    archived: false,
    capabilities: richCapabilities,
    isWorktree: false,
    worktreeCleaned: false,
    sessionOptions: { thinking_budget: "balanced" },
  };
  const readSummaryOpts: Record<string, string> | undefined = optSummary.sessionOptions;

  // 向后兼容省略新增 sessionOptions / turnOptions
  const legacyCompatSummary: SessionSummary = {
    sessionId: created.sessionId,
    workspacePath: "D:/repo",
    harnessId: "custom-acp",
    title: null,
    generation: created.generation,
    isRunning: false,
    pendingApprovals: 0,
    queuedInputs: 0,
    archived: false,
    capabilities: richCapabilities,
    isWorktree: false,
    worktreeCleaned: false,
  };
  void imgSupport;
  void optScopeTurn;
  void optScopeUnknown;
  void readSummaryOpts;
  void legacyCompatSummary;

  await port.sendCommand("req-opt-null-sess", "session_config_update", {
    sessionId: created.sessionId,
    // @ts-expect-error PROT-047（F-PRE-01）：sessionOptions 禁止传入显式 null
    sessionOptions: null,
  });

  await port.sendCommand("req-opt-null-turn", "session_prompt", {
    sessionId: created.sessionId,
    text: "hello",
    attachmentBlobIds: [],
    // @ts-expect-error PROT-047（F-PRE-01）：turnOptions 禁止传入显式 null
    turnOptions: null,
  });

  await port.sendCommand("req-opt-num-sess", "session_create", {
    workspacePath: "D:/repo",
    harnessId: "custom-acp",
    title: null,
    // @ts-expect-error PROT-047：sessionOptions 值必须为 string，禁止数字/布尔
    sessionOptions: { thinking_budget: 123 },
  });

  await port.sendCommand("req-opt-bool-turn", "session_prompt", {
    sessionId: created.sessionId,
    text: "hello",
    attachmentBlobIds: [],
    // @ts-expect-error PROT-047：turnOptions 值必须为 string，禁止布尔值
    turnOptions: { trace: true },
  });

  const badScopeDescriptor: SessionOptionDescriptorWire = {
    key: "bad",
    label: "坏作用域",
    // @ts-expect-error PROT-047：SessionOptionDescriptorWire.scope 禁止非枚举字符串
    scope: "invalid_scope_value",
    choices: [],
  };
  void badScopeDescriptor;
}

// ROEXT-003
const statusRequest = { nodeId: 'node', extensionId: 'counter', operation: 'status' } as const
const extensionCommands: ExtensionCommand[] = [
  statusRequest,
  { ...statusRequest, operation: 'unknown' },
  { ...statusRequest, operation: 'revoke', kind: 'unknown' },
  // @ts-expect-error 协议兜底值规范化后只能是 unknown
  { ...statusRequest, operation: 'future_operation' },
  { ...statusRequest, kind: null },
  { ...statusRequest, operation: 'grant', kind: 'turn_completed' },
  // @ts-expect-error 未知事件类型不能订阅
  { ...statusRequest, operation: 'grant', kind: 'message_body' },
]
void extensionCommands
const mixedEvents: ExtensionStatus['subscriptions'] = ['turn_completed', 'unknown', 'turn_failed']
const mixedGrants: ExtensionStatus['grants'] = mixedEvents
void mixedGrants

const legacyFiles: WorkspaceFilesListResult = { sessionId: "s", files: [], truncated: false };
const availableFiles: WorkspaceFilesListResult = { ...legacyFiles, changesAvailable: true };
const unavailableFiles: WorkspaceFilesListResult = { ...legacyFiles, changesAvailable: false };
// @ts-expect-error WGIT-005 线上字段仅接受布尔值
const invalidFiles: WorkspaceFilesListResult = { ...legacyFiles, changesAvailable: "false" };
void [availableFiles, unavailableFiles, invalidFiles];
