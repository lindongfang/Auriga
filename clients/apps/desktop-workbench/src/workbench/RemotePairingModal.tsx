/**
 * 添加 / 配对远程节点向导弹窗：
 * - 粘贴 `auriga-pair:v1:...` 配对码后立即前端预检并清空 DOM 输入值，原始令牌仅存闭包内存变量；
 * - 显式展示目标 URL（仅允许 `https://` / `wss://`）、目标 `nodeId` 与 4 字符分段 SPKI 指纹；
 * - 提交 2A 配对请求并轮询审批结果（`pending` -> `approved` / `rejected` / `expired`）。
 */

import { Dialog } from "@kobalte/core/dialog";
import { Show, createEffect, createSignal, onCleanup } from "solid-js";
import type {
  PairingCodePreview,
  PairingPollView,
  RemoteNodeSnapshot,
} from "./platform-port.js";
import {
  formatSpkiGrouped,
  parsePairingCodeClientSide,
} from "./pairing-helpers.js";

export interface RemotePairingModalProps {
  readonly open: boolean;
  readonly onClose: () => void;
  readonly onSubmitPairing: (
    rawCode: string,
    label: string | null,
  ) => Promise<{
    readonly pairingSessionId: string;
    readonly nodeId: string;
    readonly requestId: string;
    readonly status: string;
    readonly expiresAtMs: number;
  }>;
  readonly onPollPairing: (pairingSessionId: string) => Promise<PairingPollView>;
  readonly onPairingApproved: (node: RemoteNodeSnapshot) => void;
}

export function RemotePairingModal(props: RemotePairingModalProps) {
  // 原始 `auriga-pair:v1:...` 仅驻留内存信号，绝不写回输入框 value、属性或日志文本。
  const [stashedRawCode, setStashedRawCode] = createSignal<string | null>(null);
  const [pasteInputValue, setPasteInputValue] = createSignal("");
  const [labelInput, setLabelInput] = createSignal("");
  const [preview, setPreview] = createSignal<PairingCodePreview | null>(null);
  const [validationError, setValidationError] = createSignal<string | null>(null);

  const [submitting, setSubmitting] = createSignal(false);
  const [activeSessionId, setActiveSessionId] = createSignal<string | null>(null);
  const [activeRequestId, setActiveRequestId] = createSignal<string | null>(null);
  const [pollStatus, setPollStatus] = createSignal<string | null>(null);
  const [pollError, setPollError] = createSignal<string | null>(null);

  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let pollingInFlight = false;

  const stopPolling = () => {
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
    pollingInFlight = false;
  };

  const resetFormState = () => {
    stopPolling();
    setStashedRawCode(null);
    setPasteInputValue("");
    setLabelInput("");
    setPreview(null);
    setValidationError(null);
    setSubmitting(false);
    setActiveSessionId(null);
    setActiveRequestId(null);
    setPollStatus(null);
    setPollError(null);
  };

  createEffect(() => {
    if (!props.open) {
      resetFormState();
    }
  });

  onCleanup(() => {
    stopPolling();
  });

  const handlePasteOrInput = (inputEl: HTMLInputElement) => {
    const rawValue = inputEl.value;
    if (!rawValue.trim()) {
      setPasteInputValue("");
      setStashedRawCode(null);
      setPreview(null);
      setValidationError(null);
      inputEl.value = "";
      return;
    }

    const parsed = parsePairingCodeClientSide(rawValue);
    if (!parsed.ok) {
      setStashedRawCode(null);
      setPreview(null);
      setValidationError(parsed.message);
      // 即便部分畸形串含前缀也同步擦除输入框值，防止秘密片段残留 DOM。
      if (rawValue.includes("auriga-pair:v1:")) {
        setPasteInputValue("");
        inputEl.value = "";
      } else {
        setPasteInputValue(rawValue);
      }
      return;
    }

    // 校验通过后立即擦除 DOM input value，仅把脱敏摘要放入界面、原文暂存在内存中。
    setStashedRawCode(rawValue.trim());
    setPasteInputValue("");
    inputEl.value = "";
    setValidationError(null);
    setPollError(null);
    setPreview({
      nodeId: parsed.preview.nodeId,
      url: parsed.preview.url,
      spkiSha256: parsed.preview.spkiSha256,
      spkiGroupedFingerprint: parsed.preview.spkiGroupedFingerprint,
      expiresAtMs: parsed.preview.expiresAtMs,
    });
  };

  const executePollOnce = async (sessionId: string) => {
    if (pollingInFlight) return;
    pollingInFlight = true;
    try {
      const res = await props.onPollPairing(sessionId);
      setPollStatus(res.status);
      if (res.status === "approved") {
        stopPolling();
        if (res.node) {
          props.onPairingApproved(res.node);
        }
        props.onClose();
      } else if (res.status === "rejected") {
        stopPolling();
        setPollError("远端宿主机拒绝了本次配对申请，请核对设备指纹后重新生成配对码。");
      } else if (res.status === "expired") {
        stopPolling();
        setPollError("配对审批窗口已过期，请在目标宿主机重新签发短期配对码。");
      }
    } catch (err) {
      stopPolling();
      setPollError(err instanceof Error ? err.message : String(err));
    } finally {
      pollingInFlight = false;
    }
  };

  const handleSubmit = async () => {
    const raw = stashedRawCode();
    if (!raw) {
      const fallbackCheck = parsePairingCodeClientSide(pasteInputValue());
      setValidationError(fallbackCheck.ok ? null : fallbackCheck.message);
      return;
    }
    if (submitting()) return;
    setSubmitting(true);
    setPollError(null);
    try {
      const cleanLabel = labelInput().trim();
      const submitted = await props.onSubmitPairing(raw, cleanLabel || null);
      // 提交成功后立即释放暂存配对码，降低内存停留时间。
      setStashedRawCode(null);
      setActiveSessionId(submitted.pairingSessionId);
      setActiveRequestId(submitted.requestId);
      setPollStatus(submitted.status);
      pollTimer = setInterval(() => {
        const sid = activeSessionId();
        if (sid) {
          void executePollOnce(sid);
        }
      }, 1500);
      await executePollOnce(submitted.pairingSessionId);
    } catch (err) {
      setValidationError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog open={props.open} modal={true} onOpenChange={(next) => !next && props.onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay class="kobalte-dialog-overlay" />
        <div class="kobalte-dialog-positioner">
          <Dialog.Content
            class="kobalte-dialog-content wb-pairing-dialog"
            data-testid="remote-pairing-modal"
          >
            <Dialog.Title class="kobalte-dialog-title">添加 / 配对远程节点</Dialog.Title>
            <Dialog.Description class="kobalte-dialog-description">
              粘贴目标节点签发的短期配对码。所有通信强制走 Direct TLS 1.3 + SPKI 公钥固定，配对令牌不会落入界面元素。
            </Dialog.Description>

            <div class="wb-pairing-form">
              <label class="wb-field-label" for="wb-pairing-code-input">
                短期配对码
              </label>
              <input
                id="wb-pairing-code-input"
                type="password"
                autocomplete="off"
                class="desktop-input"
                data-testid="pairing-code-input"
                placeholder={
                  preview()
                    ? "已解析配对码并隐藏临时令牌（重新粘贴可覆盖）"
                    : "在此粘贴远端节点签发的短期配对码"
                }
                value={pasteInputValue()}
                disabled={activeSessionId() !== null}
                onInput={(e) => handlePasteOrInput(e.currentTarget)}
              />

              <label class="wb-field-label" for="wb-pairing-label-input">
                节点显示名称（可选）
              </label>
              <input
                id="wb-pairing-label-input"
                type="text"
                class="desktop-input"
                data-testid="pairing-label-input"
                placeholder="例如：实验室 GPU 工作站"
                value={labelInput()}
                disabled={activeSessionId() !== null}
                onInput={(e) => setLabelInput(e.currentTarget.value)}
              />

              <Show when={validationError()}>
                {(err) => (
                  <div class="tl-error-note" data-testid="pairing-validation-error">
                    {err()}
                  </div>
                )}
              </Show>

              <Show when={preview()}>
                {(p) => (
                  <div class="wb-pairing-preview" data-testid="pairing-preview-box">
                    <div class="ops-kv-row">
                      <span>目标节点 ID</span>
                      <strong class="selectable-content ext-path-text">{p().nodeId}</strong>
                    </div>
                    <div class="ops-kv-row">
                      <span>目标访问地址</span>
                      <strong class="selectable-content ext-path-text" data-testid="pairing-preview-url">
                        {p().url}
                      </strong>
                    </div>
                    <div class="ops-kv-row">
                      <span>服务端 SPKI 指纹</span>
                      <code class="selectable-content ext-path-text" data-testid="pairing-preview-spki">
                        {p().spkiGroupedFingerprint || formatSpkiGrouped(p().spkiSha256)}
                      </code>
                    </div>
                  </div>
                )}
              </Show>

              <Show when={activeSessionId()}>
                <div class="wb-pairing-poll-box" data-testid="pairing-poll-status">
                  <div>
                    <strong>审批状态：</strong>
                    <span data-testid="pairing-poll-state-badge">{pollStatus() ?? "pending"}</span>
                    <Show when={activeRequestId()}>
                      {(reqId) => <span class="tl-meta-muted"> · 请求 {reqId()}</span>}
                    </Show>
                  </div>
                  <div class="tl-meta-muted">
                    请在目标节点本机终端或桌面运维面板核对设备指纹并确认批准。
                  </div>
                  <Show when={pollStatus() === "pending"}>
                    <button
                      type="button"
                      class="desktop-button tl-btn-compact"
                      data-testid="pairing-poll-now-btn"
                      onClick={() => {
                        const sid = activeSessionId();
                        if (sid) void executePollOnce(sid);
                      }}
                    >
                      立即刷新状态
                    </button>
                  </Show>
                </div>
              </Show>

              <Show when={pollError()}>
                {(err) => (
                  <div class="tl-error-note" data-testid="pairing-poll-error">
                    {err()}
                  </div>
                )}
              </Show>
            </div>

            <div class="kobalte-dialog-actions">
              <button
                type="button"
                class="desktop-button"
                data-testid="pairing-modal-cancel-btn"
                onClick={() => {
                  resetFormState();
                  props.onClose();
                }}
              >
                关闭
              </button>
              <Show when={activeSessionId() === null}>
                <button
                  type="button"
                  class="desktop-button desktop-button-primary"
                  data-testid="pairing-submit-btn"
                  disabled={submitting()}
                  onClick={() => void handleSubmit()}
                >
                  {submitting() ? "提交配对请求中…" : "提交配对请求"}
                </button>
              </Show>
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
