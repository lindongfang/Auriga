import type { JsonObject, JsonValue } from "../../protocol/jws";
import { parseSessionControlSnapshot, type SessionControlSnapshot } from "./control";
import {
  closed, oneOf, requireBoolean, requireBoundedSourceText,
  requireNullable, requireSessionI64, requireSessionId,
  requireSessionU64, responseResult, SessionProtocolError,
} from "./primitives";

const ENCODER = new TextEncoder();
const MAX_SCOPE_TARGETS = 512;
const MAX_DIGEST_OR_CURSOR_BYTES = 256;
const MAX_AUDIT_LIST_ITEMS = 100;

export type NativeDeleteCapability =
  | "unsupported"
  | "unverified_scope"
  | "verified_fixed_scope";

export type SessionDeletePhase =
  | "accepted"
  | "coordinating"
  | "dispatching"
  | "native_confirmed"
  | "failed_before_dispatch"
  | "dispatch_unknown"
  | "scope_changed_rejected";

export type SnapshotPurgeState =
  | "not_needed"
  | "pending"
  | "completed"
  | "failed_pending_retry";

export type LifecycleMaintenanceScope =
  | "all"
  | "metadata"
  | "uploads"
  | "transcript_cache";

export interface SessionDeleteOperationRecord {
  readonly operationId: string;
  readonly requestId: string;
  readonly actorId: string;
  readonly sourceId: string;
  readonly rootTargetId: string | null;
  readonly rootNativeId: string;
  readonly scopeTargets: readonly string[];
  readonly scopeDigest: string;
  readonly phase: SessionDeletePhase;
  readonly controlEpochChecked: string;
  readonly nativeOutcomeCode: number | null;
  readonly snapshotPurgeState: SnapshotPurgeState;
  readonly auditWarningCode: string | null;
  readonly acceptedAtMs: string;
  readonly dispatchedAtMs: string | null;
  readonly completedAtMs: string | null;
}

export interface SessionDeletePreviewResult {
  readonly targetId: string;
  readonly rootTargetId: string | null;
  readonly sourceId: string;
  readonly rootNativeId: string;
  readonly supported: boolean;
  readonly capability: NativeDeleteCapability;
  readonly reason: string | null;
  readonly scopeTargets: readonly string[];
  readonly scopeDigest: string;
  readonly control: SessionControlSnapshot;
}

export interface SessionDeleteExecuteResult {
  readonly operation: SessionDeleteOperationRecord;
  readonly control: SessionControlSnapshot;
  readonly deduplicated: boolean;
}

export interface SessionDeleteStatusResult {
  readonly found: boolean;
  readonly operation: SessionDeleteOperationRecord | null;
}

export interface SessionDeleteAuditRecord {
  readonly recordId: string;
  readonly operationId: string;
  readonly actorId: string;
  readonly sourceId: string;
  readonly rootTargetId: string | null;
  readonly opaqueTargets: readonly string[];
  readonly scopeDigest: string;
  readonly requestDigest: string;
  readonly stageOutcome: string;
  readonly recordedAtMs: string;
  readonly retainUntilMs: string;
  readonly retentionHold: boolean;
}

export interface SessionDeleteAuditListResult {
  readonly items: readonly SessionDeleteAuditRecord[];
  readonly nextCursor: string | null;
}

export interface LifecycleAuditPruneOutcome {
  readonly removedManagement: string;
  readonly removedApproval: string;
  readonly removedDelete: string;
  readonly remainingTotal: string;
  readonly auditConstrained: boolean;
}

export interface LifecycleMetadataPruneOutcome {
  readonly retiredInputCount: string;
  readonly prunedInputOperations: string;
  readonly retiredDeleteCount: string;
}

export interface LifecycleMaintenanceRunResult {
  readonly pendingPurgesChecked: string;
  readonly pendingPurgesCompleted: string;
  readonly pendingPurgesFailed: string;
  readonly transcriptCachePrunedSessions: string;
  readonly transcriptCacheRemainingBytes: string;
  readonly uploadsReclaimed: string;
  readonly auditPrune: LifecycleAuditPruneOutcome;
  readonly metadataPrune: LifecycleMetadataPruneOutcome;
  readonly auditWarning: string | null;
}

const requireCapability = oneOf("unsupported", "unverified_scope", "verified_fixed_scope");
const requireDeletePhase = oneOf(
  "accepted", "coordinating", "dispatching", "native_confirmed",
  "failed_before_dispatch", "dispatch_unknown", "scope_changed_rejected",
);
const requirePurgeState = oneOf("not_needed", "pending", "completed", "failed_pending_retry");
export const requireMaintenanceScope = oneOf("all", "metadata", "uploads", "transcript_cache");
const requireBoundedText = requireBoundedSourceText(true);

export function requireBoundedToken(value: JsonValue | undefined): string {
  if (typeof value !== "string" || value.includes("\0")) {
    throw new SessionProtocolError("invalid_command");
  }
  const len = ENCODER.encode(value).length;
  if (len === 0 || len > MAX_DIGEST_OR_CURSOR_BYTES) {
    throw new SessionProtocolError("invalid_command");
  }
  return value;
}

export function requireScopeTargets(value: JsonValue | undefined): readonly string[] {
  if (!Array.isArray(value) || value.length === 0 || value.length > MAX_SCOPE_TARGETS) {
    throw new SessionProtocolError("invalid_command");
  }
  return Object.freeze(value.map((entry) => requireBoundedText(entry)));
}

export function requireAuditLimitDecimal(value: JsonValue | undefined): string {
  const decimal = requireSessionU64(value);
  const parsed = BigInt(decimal);
  if (parsed === 0n || parsed > BigInt(MAX_AUDIT_LIST_ITEMS)) {
    throw new SessionProtocolError("invalid_decimal");
  }
  return decimal;
}

export function assertValidDeleteStatusPayload(payload: JsonObject): void {
  if (
    payload.operationId === undefined &&
    payload.requestId === undefined &&
    payload.targetId === undefined
  ) {
    throw new SessionProtocolError("invalid_command");
  }
}

function requireSafeNullableI64Number(value: JsonValue | undefined): number | null {
  if (value === null) return null;
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    throw new SessionProtocolError("invalid_frame");
  }
  return value;
}

function requireStringArray(maxLen: number): (value: JsonValue | undefined) => readonly string[] {
  return (value) => {
    if (!Array.isArray(value) || value.length > maxLen) {
      throw new SessionProtocolError("invalid_frame");
    }
    return Object.freeze(value.map((item) => requireBoundedText(item)));
  };
}

function parseDeleteOperationRecord(value: JsonValue | undefined): SessionDeleteOperationRecord {
  return closed(value, {
    operationId: requireSessionId,
    requestId: requireSessionId,
    actorId: requireSessionId,
    sourceId: requireSessionId,
    rootTargetId: requireNullable(requireSessionId),
    rootNativeId: requireBoundedText,
    scopeTargets: requireScopeTargets,
    scopeDigest: requireBoundedToken,
    phase: requireDeletePhase,
    controlEpochChecked: requireSessionU64,
    nativeOutcomeCode: requireSafeNullableI64Number,
    snapshotPurgeState: requirePurgeState,
    auditWarningCode: requireNullable(requireBoundedToken),
    acceptedAtMs: requireSessionI64,
    dispatchedAtMs: requireNullable(requireSessionI64),
    completedAtMs: requireNullable(requireSessionI64),
  });
}

function parseDeleteAuditRecord(value: JsonValue | undefined): SessionDeleteAuditRecord {
  return closed(value, {
    recordId: requireSessionId,
    operationId: requireSessionId,
    actorId: requireSessionId,
    sourceId: requireSessionId,
    rootTargetId: requireNullable(requireSessionId),
    opaqueTargets: requireStringArray(MAX_SCOPE_TARGETS),
    scopeDigest: requireBoundedToken,
    requestDigest: requireBoundedToken,
    stageOutcome: requireBoundedToken,
    recordedAtMs: requireSessionI64,
    retainUntilMs: requireSessionI64,
    retentionHold: requireBoolean,
  });
}

export function parseSessionDeletePreviewResult(value: JsonValue): SessionDeletePreviewResult {
  return responseResult(() =>
    closed(value, {
      targetId: requireSessionId,
      rootTargetId: requireNullable(requireSessionId),
      sourceId: requireSessionId,
      rootNativeId: requireBoundedText,
      supported: requireBoolean,
      capability: requireCapability,
      reason: requireNullable(requireBoundedText),
      scopeTargets: requireScopeTargets,
      scopeDigest: requireBoundedToken,
      control: (input) => parseSessionControlSnapshot(input ?? null),
    }),
  );
}

export function parseSessionDeleteExecuteResult(value: JsonValue): SessionDeleteExecuteResult {
  return responseResult(() =>
    closed(value, {
      operation: (input) => parseDeleteOperationRecord(input),
      control: (input) => parseSessionControlSnapshot(input ?? null),
      deduplicated: requireBoolean,
    }),
  );
}

export function parseSessionDeleteStatusResult(value: JsonValue): SessionDeleteStatusResult {
  return responseResult(() =>
    closed(value, {
      found: requireBoolean,
      operation: requireNullable(parseDeleteOperationRecord),
    }),
  );
}

export function parseSessionDeleteAuditListResult(value: JsonValue): SessionDeleteAuditListResult {
  return responseResult(() =>
    closed(value, {
      items: (raw) => {
        if (!Array.isArray(raw) || raw.length > MAX_AUDIT_LIST_ITEMS) {
          throw new SessionProtocolError("invalid_frame");
        }
        return Object.freeze(raw.map(parseDeleteAuditRecord));
      },
      nextCursor: requireNullable(requireBoundedToken),
    }),
  );
}

export function parseLifecycleMaintenanceRunResult(value: JsonValue): LifecycleMaintenanceRunResult {
  return responseResult(() =>
    closed(value, {
      pendingPurgesChecked: requireSessionU64,
      pendingPurgesCompleted: requireSessionU64,
      pendingPurgesFailed: requireSessionU64,
      transcriptCachePrunedSessions: requireSessionU64,
      transcriptCacheRemainingBytes: requireSessionU64,
      uploadsReclaimed: requireSessionU64,
      auditPrune: (raw) =>
        closed(raw, {
          removedManagement: requireSessionU64,
          removedApproval: requireSessionU64,
          removedDelete: requireSessionU64,
          remainingTotal: requireSessionU64,
          auditConstrained: requireBoolean,
        }),
      metadataPrune: (raw) =>
        closed(raw, {
          retiredInputCount: requireSessionU64,
          prunedInputOperations: requireSessionU64,
          retiredDeleteCount: requireSessionU64,
        }),
      auditWarning: requireNullable(requireBoundedToken),
    }),
  );
}
