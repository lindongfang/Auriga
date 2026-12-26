import { folders } from "./folders";
import type { DriverNamesTracker } from "./drivers";
import type { TreeRequest } from "../../shared/worktree";
import type { NativeRow } from "../../shared/external";
import { readTextBlob, toolPages } from "../blob";
import { relativeFile } from "../../shared/review";
import { ContractCommandError, MAX_CONTROL_FRAME_BYTES, WORKSPACE_READ_FILE_MAX_BYTES as limit } from "@auriga/contract-client";
import type { OptionValues } from "../../shared/native-options";
import type { Selection, RunOptions } from "../../shared/directory";
import type { DirectoryBridge } from "../desktop";
import type {
  ClientFrame, MultiNodeSessionManager, SessionPromptParams, SessionSummary, TimelineGenerationToken, StreamWithRecoveryOptions,
  PermissionDecisionInput, ElicitationDecisionInput, ReviewTargetWire, HistoryDetailParams,
} from "@auriga/contract-client";

function options(c: SessionSummary["capabilities"], permission?: string | null): RunOptions | undefined {
  if (!c) return;
  return {
    ...(c.optionDescriptors != null && (!Array.isArray(c.optionDescriptors) || c.optionDescriptors.length > 0)
      && { descriptors: c.optionDescriptors }),
    models: c.models ?? [], permissions: c.permissionModes ?? [],
    efforts: c.supportsEffort ? c.supportedEfforts ?? [] : [],
    defaultModel: c.defaultModel || null, defaultPermission: permission || c.defaultPermissionMode || null,
  };
}

type PromptResult = { result: "accepted" | "rejected" | "unknown"; notice?: string };

const promptStartUncertainNotice =
  "提交未完成：系统未能确认驱动启动，Windows 可能拒绝了当前工作目录。正文已保留，请先核对会话记录。不会自动重发或切换到短路径、别名目录或替代目录，附件请重新选择。";

// 这些类别只能判定命令被拒绝，回执没有说明附件是否已经转正。
function rejectionReason(error: unknown) {
  if (!(error instanceof ContractCommandError)) return;
  switch (error.category) {
    case "unauthorized": return "权限不足";
    case "invalid_request": return "请求无效";
    case "capability_unsupported": return "不支持此操作";
    case "harness_auth_required": return "驱动需要认证";
    case "harness_tos_restricted": return "触发服务条款或账号限制";
    case "harness_quota_exhausted": return "已达配额或速率上限";
    default: return;
  }
}

function rejected(error: unknown) {
  return rejectionReason(error) !== undefined;
}

export function sessionApi(manager: MultiNodeSessionManager, nodeId: string, valid: () => boolean,
  localOwner: boolean, stage: DirectoryBridge["stage"], refresh: () => Promise<void>,
  driverNames?: DriverNamesTracker) {
  function id() {
    if (!valid()) throw new Error("连接已变更");
    return crypto.randomUUID();
  }

  async function confirm(run: () => Promise<boolean>) {
    try {
      return await run() && valid() ? "accepted" as const : "unknown" as const;
    } catch (error) {
      return rejected(error) ? "rejected" as const : "unknown" as const;
    }
  }

  async function dispatch(requestId: string, sessionId: string, payload: SessionPromptParams | null): Promise<PromptResult> {
    try {
      if (payload) {
        const ack = await manager.sendCommand(nodeId, requestId, "session_prompt", payload);
        if (ack.sessionId !== sessionId || typeof ack.runId !== "string" || !ack.runId.trim()) return { result: "unknown" };
      } else {
        const ack = await manager.sendCommand(nodeId, requestId, "session_cancel", { sessionId });
        if (ack.accepted !== true) return { result: ack.accepted === false ? "rejected" : "unknown" };
      }
      return { result: valid() ? "accepted" : "unknown" };
    } catch (error) {
      return { result: rejected(error) ? "rejected" : "unknown",
        notice: payload && error instanceof ContractCommandError ? promptNotice(error) : "" };
    }
  }

  return {
    rejected, rejectionReason,
    toolPages: (resource: string, signal: AbortSignal) => toolPages(nodeId, resource, signal),
    refresh, localOwner, valid, folders: folders(manager, nodeId, id, valid),
    async revert(sessionId: string, beforeTurnIndex: number, previous: string) {
      let generation: TimelineGenerationToken | undefined;
      const result = await confirm(async () => {
        const ack = await manager.sendCommand(nodeId, id(), "session_revert", { sessionId, beforeTurnIndex });
        generation = ack.generation;
        return ack.sessionId === sessionId && ack.filesystemUnchanged === true &&
          ack.revertedToTurnIndex === beforeTurnIndex && typeof generation === "string" &&
          !!generation.trim() && generation !== previous;
      });
      return { result, generation };
    },
    async review(sessionId: string, target: ReviewTargetWire) {
      let generation: string | undefined;
      const result = await confirm(async () => {
        const ack = await manager.sendCommand(nodeId, id(), "session_review", { sessionId, target });
        generation = ack.generation;
        return ack.sessionId === sessionId && typeof ack.runId === "string" && !!ack.runId.trim() &&
          typeof generation === "string" && !!generation.trim();
      });
      return { result, generation };
    },
    decide(sessionId: string, approvalId: string, decision: PermissionDecisionInput) {
      return confirm(async () => {
        const ack = await manager.sendCommand(nodeId, id(), "approval_decide", { sessionId, approvalId, decision });
        return ack.sessionId === sessionId && ack.approvalId === approvalId && ack.applied === true;
      });
    },
    respond(sessionId: string, elicitationId: string, decision: ElicitationDecisionInput, web: boolean) {
      return confirm(async () => {
        if ((web || decision.kind === "url_auth_completed") && !localOwner) return false;
        const ack = await manager.sendCommand(nodeId, id(), "elicitation_respond", { sessionId, elicitationId, decision });
        return ack.sessionId === sessionId && ack.elicitationId === elicitationId &&
          ack.status === (decision.kind === "cancelled" ? "cancelled" : "submitted");
      });
    },
    openAuthorization(sessionId: string, elicitationId: string) {
      return confirm(async () => {
        if (!localOwner) return false;
        const ack = await manager.sendCommand(nodeId, id(), "elicitation_open_url", { sessionId, elicitationId });
        return ack.sessionId === sessionId && ack.elicitationId === elicitationId && ack.opened === true;
      });
    },
    async patch(blobId: string, signal: AbortSignal) {
      if (!valid()) throw new Error("连接已变更");
      const text = await readTextBlob(nodeId, blobId, signal, limit * 2);
      if (!valid()) throw new Error("连接已变更");
      return text;
    },
    async readFile(sessionId: string, path: string, signal: AbortSignal) {
      signal.throwIfAborted();
      if (!relativeFile(path)) throw new Error("文件路径无效");
      const r = await manager.sendCommand(nodeId, id(), "workspace_read_file", { sessionId, path, includeBase: true });
      signal.throwIfAborted();
      if (!valid() || r.sessionId !== sessionId || r.path !== path) throw new Error("文件已失效");
      if (r.isBinary) return { warning: "无法预览二进制文件" } as const;
      if (r.exceedsSizeLimit || r.byteLen > limit || (r.baseByteLen ?? 0) > limit) {
        return { warning: "文件超过 512 KiB" } as const;
      }
      async function side(text?: string | null, blobId?: string | null) {
        if (text != null) {
          if (new TextEncoder().encode(text).length > limit) throw new Error("正文超限");
          return text;
        }
        return blobId ? readTextBlob(nodeId, blobId, signal, limit) : null;
      }
      const [content, base] = await Promise.all([side(r.content, r.contentBlobId), side(r.baseContent, r.baseContentBlobId)]);
      if (!valid() || (content == null && base == null)) throw new Error("文件不可用");
      return { content, base };
    },
    async files(sessionId: string, changedOnly = false) {
      const result = await manager.sendCommand(nodeId, id(), "workspace_files_list", { sessionId, changedOnly });
      if (result.sessionId !== sessionId || !valid()) throw new Error("列表已失效");
      return result;
    },
    async upload(file: File) {
      if (!stage || !valid()) throw new Error("上传不可用");
      const bytes = new Uint8Array(await file.arrayBuffer());
      return stage(nodeId, id(), bytes, file.type || "application/octet-stream");
    },
    async release(blobId: string) {
      const result = await manager.sendCommand(nodeId, id(), "blob_lease_release", { blobId });
      if (result.accepted !== true) throw new Error("释放未确认");
    },
    configure(sessionId: string, change: Selection) {
      return confirm(async () => {
        const ack = await manager.sendCommand(nodeId, id(), "session_config_update", { sessionId, ...change });
        return ack.sessionId === sessionId;
      });
    },
    submit(sessionId: string, content: { effort?: string; turnOptions?: OptionValues; text: string; attachmentBlobIds: string[] } | null) {
      return dispatch(id(), sessionId, content ? { sessionId, ...content } : null);
    },
    prepareRevision(sessionId: string, text: string, effort: string) {
      const requestId = id();
      const base: SessionPromptParams = { sessionId, text, attachmentBlobIds: [] };
      // 显式档位可能在回退后失效。两个合法载荷使用同一请求号预检，最终仅发其一。
      const selected = effort ? { ...base, effort } : base;
      const fits = (payload: SessionPromptParams) => {
        const frame: ClientFrame = { type: "command", requestId, command: { action: "session_prompt", payload } };
        return new TextEncoder().encode(JSON.stringify(frame)).length <= MAX_CONTROL_FRAME_BYTES;
      };
      if (!fits(selected) || (selected !== base && !fits(base))) return null;
      let sent = false;
      return (efforts: readonly string[] | undefined) => {
        if (sent || !valid()) throw new Error("原请求已失效");
        sent = true;
        return dispatch(requestId, sessionId, effort && efforts?.includes(effort) ? selected : base);
      };
    },
    follow(sessionId: string, handlers: Pick<StreamWithRecoveryOptions,
      "initialCursor" | "getExpandedSubagentIds" | "onDelta" | "onReset" | "onGap" | "onRecoveryProgress" | "onRecovered" | "onError" | "onClose">) {
      if (!valid()) throw new Error("连接已变更");
      let stopped = false;
      const subscription = manager.subscribeStreamWithRecovery(nodeId, {
        ...handlers, sessionId, maxPages: 3,
        // 节点释放传输时也会关闭流。此时由目录事件保留跟随意图，不当作服务端拒绝。
        onClose(reason) { if (valid() && !stopped) handlers.onClose?.(reason); },
        onError(error) { if (valid() && !stopped) handlers.onError?.(error); },
        createRequestId() {
          if (stopped) throw new Error("订阅已结束");
          return id();
        },
      });
      if (!subscription) throw new Error("连接不可用");
      return {
        stop() { stopped = true; subscription.stop(); },
        initialSend: () => subscription.initialSend(),
      };
    },
    async archived() {
      const result = await manager.sendCommand(nodeId, id(), "session_list", { includeArchived: true });
      return result.sessions.filter(row => row.archived).map(summary);
    },
    async externalList(workspacePath: string, harnessId: string, cursor: string | null) {
      try {
        return await manager.sendCommand(nodeId, id(), "external_sessions_list", { workspacePath, harnessId, cursor });
      } catch (error) {
        if (error instanceof ContractCommandError && error.category === "capability_unsupported") return null;
        throw new Error("读取外部会话失败");
      }
    },
    async preview({ workspacePath, harnessId, nativeSessionId }: NativeRow) {
      try {
        return await manager.sendCommand(nodeId, id(), "external_session_preview", { workspacePath, harnessId, nativeSessionId });
      } catch (error) {
        if (error instanceof ContractCommandError && error.category === "capability_unsupported") return null;
        throw new Error("读取预览失败");
      }
    },
    async adopt({ workspacePath, harnessId, nativeSessionId, title }: NativeRow,
      text: string | null, attachmentBlobIds: string[], effort: string, turnOptions?: OptionValues) {
      try {
        const receipt = await manager.sendCommand(nodeId, id(), "external_session_prompt", {
          workspacePath, harnessId, nativeSessionId, title: title ?? null, text, attachmentBlobIds,
          ...(effort ? { effort } : {}),
          ...(text !== null && turnOptions && Object.keys(turnOptions).length ? { turnOptions } : {}),
        });
        if (typeof receipt?.sessionId !== "string" || !receipt.sessionId.trim() ||
            typeof receipt.generation !== "string" || !receipt.generation.trim() ||
            (text !== null && (typeof receipt.runId !== "string" || !receipt.runId.trim()))) {
          return { result: "unknown" } as const;
        }
        return { result: "accepted", receipt } as const;
      } catch (error) {
        return rejected(error) ? { result: "rejected" } as const : { result: "unknown" } as const;
      }
    },
    async drivers() {
      const ticket = driverNames?.begin();
      const result = await manager.sendCommand(nodeId, id(), "harness_config_list", {});
      if (valid() && ticket !== undefined) driverNames?.commit(ticket, result.harnesses);
      return result.harnesses.filter(h => h.enabled).map(h => ({
        images: !!h.capabilities?.supportsImageAttachments, list: !!h.capabilities?.supportsExternalSessions,
        preview: !!h.capabilities?.supportsExternalPreview, resume: !!h.capabilities?.supportsNativeResume,
        id: h.harnessId, name: h.displayName?.trim() || h.harnessId, options: options(h.capabilities, h.defaultPermissionMode),
      }));
    },
    fork(sessionId: string, tree: TreeRequest) {
      return manager.sendCommand(nodeId, id(), "session_fork", { sessionId, useWorktree: true,
        baseBranch: tree.baseBranch, newBranch: tree.newBranch });
    },
    create(workspacePath: string, harnessId: string, title: string | null, choice: Selection = {}, tree?: TreeRequest) {
      return manager.sendCommand(nodeId, id(), "session_create", { workspacePath, harnessId, title, ...choice,
        ...(tree && { useWorktree: true, baseBranch: tree.baseBranch, newBranch: tree.newBranch }) });
    },
    rename(sessionId: string, title: string) {
      return manager.sendCommand(nodeId, id(), "session_rename", { sessionId, title });
    },
    archive(sessionId: string, archived: boolean, cleanup = false) {
      return manager.sendCommand(nodeId, id(), "session_archive", { sessionId, archived, cleanupWorktree: archived && cleanup });
    },
    remove(sessionId: string, cleanupWorktree = false) {
      return manager.sendCommand(nodeId, id(), "session_delete_hard", { sessionId, cleanupWorktree });
    },
    async historyDetail(params: HistoryDetailParams, signal: AbortSignal) {
      signal.throwIfAborted();
      const result = await manager.sendCommand(nodeId, id(), "history_detail", params);
      signal.throwIfAborted();
      if (!valid()) throw new Error("连接已变更");
      return result;
    },
    history(sessionId: string, generation: TimelineGenerationToken | null, cursorTurn: number | null,
      subagentSessionId: string | null = null, continuation?: string | null) {
      return manager.sendCommand(nodeId, id(), "session_history_page", {
        sessionId, generation, subagentSessionId, turnsPerPage: 10,
        direction: subagentSessionId === null ? "backward_from_latest" : "forward_from_first",
        ...(continuation == null ? { cursorTurn } : { continuation }),
      });
    },
    children(sessionId: string, generation: TimelineGenerationToken | null) {
      return manager.sendCommand(nodeId, id(), "session_subagents_list", {
        sessionId, generation, parentSessionId: null,
      });
    },
  };
}

function promptNotice(error: ContractCommandError) {
  if (error.action === "session_prompt" && error.category === "internal_unavailable" &&
      error.publicMessage === "提交提示词失败") return promptStartUncertainNotice;
  const known = [
    "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。",
    "本次会话恢复失败，请稍后重试原会话。",
    "Harness 凭证未认证 (401)",
    "Harness 触发服务条款或账号限制 (403/ToS)",
    "Harness 触发配额或速率上限 (429)",
    "提交提示词失败",
  ];
  return known.find(text => text === error.publicMessage) ?? "";
}

export function summary({ idleWarning, sessionId, isWorktree, worktreePath, worktreeCleaned, gitBranch, workspacePath, harnessId, title, isRunning, generation, queuedInputs, pendingApprovals, capabilities, model, permissionMode, sessionOptions }: SessionSummary) {
  return { sessionId, isWorktree, worktreePath, worktreeCleaned, gitBranch, workspacePath, harnessId, title, isRunning, generation, queuedInputs, pendingApprovals, model, permissionMode,
    ...(sessionOptions && { sessionOptions }),
    ...(isRunning && idleWarning && { idleSecs: idleWarning.idleSecs }),
    ...(capabilities?.supportsNativeResume === true && { supportsNativeResume: true }),
    ...(capabilities?.supportsRevert === true && { supportsRevert: true }),
    ...(capabilities?.supportsFork === true && { supportsFork: true }),
    ...(capabilities?.supportsReview === true && { supportsReview: true }), options: options(capabilities), images: capabilities?.supportsImageAttachments };
}

export type { NodeApi } from "./nodes";
export type { SystemApi } from "./system";
export type SessionApi = ReturnType<typeof sessionApi>;
