import type { JsonValue } from "../../protocol/jws";
import {
  parseSessionControlSnapshot,
  type SessionControlSnapshot,
} from "./control";
import {
  closed,
  oneOf,
  requireBoolean,
  requireBoundedSourceText,
  requireNullable,
  requireSessionId,
  responseResult,
} from "./primitives";
import type { SourceLaunchSelectionInput } from "./source-and-capacity";

export type ImportLoadState = "loaded_replayable" | "loaded_resume_only";

export type ImportSyncOutcome =
  | "snapshot_resynced"
  | "snapshot_preserved_with_gap"
  | "cache_uninitialized";

export type ConcurrencyAdvisory =
  | "occupancy_detection_available"
  | "no_occupancy_detection";

export interface SessionImportCommandPayload {
  readonly selection: SourceLaunchSelectionInput;
  readonly nativeSessionId: string;
  readonly takeControl?: boolean;
}

export interface SessionImportResult {
  readonly targetId: string;
  readonly rootTargetId: string;
  readonly sourceId: string;
  readonly nativeSessionId: string;
  readonly isChild: boolean;
  readonly parentTargetId: string | null;
  readonly loadState: ImportLoadState;
  readonly syncOutcome: ImportSyncOutcome;
  readonly historyGap: boolean;
  readonly concurrencyAdvisory: ConcurrencyAdvisory;
  readonly singleflightJoined: boolean;
  readonly control: SessionControlSnapshot;
}

const requireLoadState = oneOf("loaded_replayable", "loaded_resume_only");
const requireSyncOutcome = oneOf(
  "snapshot_resynced",
  "snapshot_preserved_with_gap",
  "cache_uninitialized",
);
const requireConcurrencyAdvisory = oneOf(
  "occupancy_detection_available",
  "no_occupancy_detection",
);

export function parseSessionImportResult(value: JsonValue): SessionImportResult {
  return responseResult(() =>
    closed(value, {
      targetId: requireSessionId,
      rootTargetId: requireSessionId,
      sourceId: requireSessionId,
      nativeSessionId: requireBoundedSourceText(true),
      isChild: requireBoolean,
      parentTargetId: requireNullable(requireSessionId),
      loadState: requireLoadState,
      syncOutcome: requireSyncOutcome,
      historyGap: requireBoolean,
      concurrencyAdvisory: requireConcurrencyAdvisory,
      singleflightJoined: requireBoolean,
      control: (input) => parseSessionControlSnapshot(input ?? null),
    }),
  );
}
