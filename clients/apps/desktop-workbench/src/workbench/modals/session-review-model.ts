/**
 * Codex 超集 `session_review`（原生内联代码审查）纯逻辑门控与目标负载模型。
 *
 * 严格零 DOM / 零 `@tauri-apps/*` 耦合，供 `SessionReviewModal`、`DesktopWorkbenchApp`
 * 与 Vitest 单元测试共用。
 */

import type {
  HarnessCapabilities,
  ReviewTargetWire,
  SessionSummary,
} from "@auriga/contract-client";

export type ReviewTargetKind = ReviewTargetWire["type"];

export type SessionReviewBlockReason =
  | "no_session"
  | "capability_unsupported"
  | "readonly_scope"
  | "external_preview"
  | "archived"
  | "offline"
  | "turn_busy"
  | "queued_inputs"
  | "pending_gates";

export interface ResolveSessionReviewGateInput {
  readonly session: SessionSummary | null;
  readonly capabilities: HarnessCapabilities | null;
  readonly canWrite: boolean;
  readonly nodeConnected: boolean;
  readonly isExternalPreview: boolean;
  readonly pendingElicitationsCount?: number | undefined;
}

export interface SessionReviewGateState {
  readonly visible: boolean;
  readonly enabled: boolean;
  readonly blockReason: SessionReviewBlockReason | null;
  readonly disabledMessage: string | null;
}

export interface ReviewTargetFormState {
  readonly kind: ReviewTargetKind;
  readonly baseBranch: string;
  readonly commitSha: string;
  readonly commitTitle: string;
  readonly customInstructions: string;
}

export type BuildReviewTargetResult =
  | {
      readonly valid: true;
      readonly target: ReviewTargetWire;
      readonly error: null;
    }
  | {
      readonly valid: false;
      readonly target: null;
      readonly error: string;
    };

export const REVIEW_BASE_BRANCH_PRESETS = ["main", "master", "develop"] as const;

export interface ReviewTargetOptionMeta {
  readonly kind: ReviewTargetKind;
  readonly label: string;
  readonly description: string;
}

export const REVIEW_TARGET_OPTIONS: readonly ReviewTargetOptionMeta[] = [
  {
    kind: "uncommittedChanges",
    label: "未提交变更",
    description: "审查当前工作树全部暂存、未暂存与未跟踪改动",
  },
  {
    kind: "baseBranch",
    label: "对比基准分支",
    description: "对比当前分支相对于指定基准分支的差异",
  },
  {
    kind: "commit",
    label: "指定提交",
    description: "审查指定提交哈希（SHA）引入的代码变更",
  },
  {
    kind: "custom",
    label: "自定义指令",
    description: "按自定义审查提示聚焦安全、性能或边界检查",
  },
] as const;

/**
 * 解析当前会话的代码审查入口可见性与可提交门控状态。
 *
 * - 隐藏（`visible: false`）：无会话、驱动未声明 `supportsReview`、无写权限（如 `remote_notifier`）、
 *   外部只读预览、会话已归档或所属节点离线；
 * - 可见但禁用（`visible: true, enabled: false`）：活跃回合运行中、存在排队输入或待决审批/追问
 *   （与控制面 `SessionActor::handle_review` 互斥条件保持 1:1 对齐）。
 */
export function resolveSessionReviewGate(
  input: ResolveSessionReviewGateInput,
): SessionReviewGateState {
  if (!input.session) {
    return {
      visible: false,
      enabled: false,
      blockReason: "no_session",
      disabledMessage: null,
    };
  }
  if (!input.capabilities?.supportsReview) {
    return {
      visible: false,
      enabled: false,
      blockReason: "capability_unsupported",
      disabledMessage: null,
    };
  }
  if (!input.canWrite) {
    return {
      visible: false,
      enabled: false,
      blockReason: "readonly_scope",
      disabledMessage: null,
    };
  }
  if (input.isExternalPreview) {
    return {
      visible: false,
      enabled: false,
      blockReason: "external_preview",
      disabledMessage: null,
    };
  }
  if (input.session.archived) {
    return {
      visible: false,
      enabled: false,
      blockReason: "archived",
      disabledMessage: null,
    };
  }
  if (!input.nodeConnected) {
    return {
      visible: false,
      enabled: false,
      blockReason: "offline",
      disabledMessage: null,
    };
  }

  if (input.session.isRunning) {
    return {
      visible: true,
      enabled: false,
      blockReason: "turn_busy",
      disabledMessage: "当前回合运行中，请等待本轮结束后再启动代码审查。",
    };
  }
  if ((input.session.queuedInputs ?? 0) > 0) {
    return {
      visible: true,
      enabled: false,
      blockReason: "queued_inputs",
      disabledMessage: "当前存在排队待发送消息，请等待队列清空后再启动代码审查。",
    };
  }
  if (
    (input.session.pendingApprovals ?? 0) > 0 ||
    (input.pendingElicitationsCount ?? 0) > 0
  ) {
    return {
      visible: true,
      enabled: false,
      blockReason: "pending_gates",
      disabledMessage: "存在待决审批或追问交互，请先完成裁决后再启动代码审查。",
    };
  }

  return {
    visible: true,
    enabled: true,
    blockReason: null,
    disabledMessage: null,
  };
}

/** 构造并校验 `ReviewTargetWire` 请求载荷（空值按控制面规则在前端即刻拦截）。 */
export function buildReviewTargetPayload(
  form: ReviewTargetFormState,
): BuildReviewTargetResult {
  switch (form.kind) {
    case "uncommittedChanges":
      return {
        valid: true,
        target: { type: "uncommittedChanges" },
        error: null,
      };
    case "baseBranch": {
      const branch = form.baseBranch.trim();
      if (!branch) {
        return {
          valid: false,
          target: null,
          error: "请输入对比基准分支名称（例如 main）",
        };
      }
      return {
        valid: true,
        target: { type: "baseBranch", branch },
        error: null,
      };
    }
    case "commit": {
      const sha = form.commitSha.trim();
      if (!sha) {
        return {
          valid: false,
          target: null,
          error: "请输入待审查的提交哈希（SHA）",
        };
      }
      const cleanTitle = form.commitTitle.trim();
      const target: ReviewTargetWire = cleanTitle
        ? { type: "commit", sha, title: cleanTitle }
        : { type: "commit", sha };
      return {
        valid: true,
        target,
        error: null,
      };
    }
    case "custom": {
      const instructions = form.customInstructions.trim();
      if (!instructions) {
        return {
          valid: false,
          target: null,
          error: "请输入自定义代码审查指令说明",
        };
      }
      return {
        valid: true,
        target: { type: "custom", instructions },
        error: null,
      };
    }
  }
}

/** 生成审查目标中文短名称。 */
export function formatReviewTargetLabel(kind: ReviewTargetKind): string {
  const matched = REVIEW_TARGET_OPTIONS.find((item) => item.kind === kind);
  return matched ? matched.label : kind;
}

/** 生成审查目标只读摘要文本（`custom` 指令过长时自动截断）。 */
export function buildReviewTargetSummary(target: ReviewTargetWire): string {
  switch (target.type) {
    case "uncommittedChanges":
      return "未提交变更（工作树暂存、未暂存与未跟踪改动）";
    case "baseBranch":
      return `对比基准分支：${target.branch}`;
    case "commit":
      return target.title?.trim()
        ? `指定提交：${target.sha}（${target.title.trim()}）`
        : `指定提交：${target.sha}`;
    case "custom": {
      const text = target.instructions.trim();
      const snippet = text.length > 48 ? `${text.slice(0, 48)}…` : text;
      return `自定义指令：${snippet}`;
    }
  }
}
