/**
 * 失败关闭远程配对抽屉：
 * - 严格验证 `auriga-pair:v1:`、`https:/wss:` 无参数端点与 64 位十六进制 SPKI 指纹；
 * - 粘贴或输入配对码后立即擦除密码框 DOM 值（`inputEl.value = ""`），零明文或令牌滞留 DOM；
 * - 仅将脱敏预览渲染到页面。
 */

import { Show, createSignal } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  hasPairingCodePrefix,
  parseFailClosedPairingCode,
  type FailClosedPairingPreview,
} from "./settings-helpers.js";

export interface PairingDrawerProps {
  readonly open: boolean;
  readonly busy: boolean;
  readonly errorMessage: string | null;
  readonly onClose: () => void;
  readonly onSubmitPairing: (rawPairingCode: string, label: string | null) => Promise<void>;
}

export function PairingDrawer(props: PairingDrawerProps) {
  const [stagedRawCode, setStagedRawCode] = createSignal<string | null>(null);
  const [preview, setPreview] = createSignal<FailClosedPairingPreview | null>(null);
  const [localError, setLocalError] = createSignal<string | null>(null);
  const [labelInput, setLabelInput] = createSignal("");

  const resetLocalState = () => {
    setStagedRawCode(null);
    setPreview(null);
    setLocalError(null);
    setLabelInput("");
  };

  const handleClose = () => {
    if (props.busy) {
      return;
    }
    resetLocalState();
    props.onClose();
  };

  useEscapeHandler(() =>
    props.open
      ? {
          id: "settings-pairing-drawer",
          tier: "modal_substate",
          onEscape: handleClose,
        }
      : null,
  );

  const inspectAndScrubInput = (raw: string, el: HTMLInputElement, fromPaste: boolean) => {
    const trimmed = raw.trim();
    if (!trimmed) {
      return;
    }
    const result = parseFailClosedPairingCode(trimmed);
    const shouldEraseDom = result.ok || hasPairingCodePrefix(trimmed) || fromPaste;

    if (shouldEraseDom) {
      // 立即擦除密码框 DOM 值，防止敏感配对码滞留 DOM 节点
      el.value = "";
    }

    if (result.ok) {
      setStagedRawCode(trimmed);
      setPreview(result.preview);
      setLocalError(null);
    } else {
      setStagedRawCode(null);
      setPreview(null);
      setLocalError(result.message);
    }
  };

  const handlePaste = (e: ClipboardEvent & { currentTarget: HTMLInputElement }) => {
    const pasted = e.clipboardData?.getData("text") ?? "";
    if (pasted) {
      e.preventDefault();
      inspectAndScrubInput(pasted, e.currentTarget, true);
      return;
    }
    const target = e.currentTarget;
    queueMicrotask(() => {
      inspectAndScrubInput(target.value, target, true);
    });
  };

  const handleInput = (e: InputEvent & { currentTarget: HTMLInputElement }) => {
    inspectAndScrubInput(e.currentTarget.value, e.currentTarget, false);
  };

  const handleSubmit = async () => {
    const code = stagedRawCode();
    if (!code || !preview() || props.busy) {
      setLocalError("请先输入或粘贴合法的 auriga-pair:v1: 配对码");
      return;
    }
    const cleanLabel = labelInput().trim() || null;
    await props.onSubmitPairing(code, cleanLabel);
    setStagedRawCode(null);
    setPreview(null);
    setLabelInput("");
  };

  return (
    <Show when={props.open}>
      <div
        class="aw-settings-card-sub"
        data-testid="settings-pairing-drawer"
      >
        <div class="aw-settings-row">
          <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
            <Icon name="lock" size={14} />
            <strong class="aw-settings-card-title">配对接入远程节点（失败关闭）</strong>
          </div>
          <button
            type="button"
            class="aw-settings-btn"
            data-testid="pairing-drawer-close"
            disabled={props.busy}
            onClick={handleClose}
          >
            关闭
          </button>
        </div>

        <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
          <span>粘贴远端宿主签发的短期配对码（解析后将立即擦除输入框 DOM 值）</span>
          <input
            type="password"
            autocomplete="off"
            spellcheck={false}
            placeholder="auriga-pair:v1:..."
            class="aw-settings-input aw-settings-input-mono"
            data-testid="pairing-code-input"
            onPaste={handlePaste}
            onInput={handleInput}
          />
        </label>

        <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
          <span>可选节点显示名称</span>
          <input
            type="text"
            placeholder="例如：生产 GPU 节点"
            class="aw-settings-input"
            data-testid="pairing-label-input"
            value={labelInput()}
            onInput={(e) => setLabelInput(e.currentTarget.value)}
          />
        </label>

        <Show when={localError() ?? props.errorMessage}>
          {(err) => (
            <div
              class="aw-settings-alert"
              data-tone="danger"
              data-testid="pairing-error"
            >
              {err()}
            </div>
          )}
        </Show>

        <Show when={preview()}>
          {(info) => (
            <div
              class="aw-settings-alert"
              data-tone="ok"
              data-testid="pairing-preview-card"
            >
              <div>
                <strong>目标节点：</strong>
                <span class="aw-mono-code">{info().nodeId}</span>
              </div>
              <div>
                <strong>加密端点：</strong>
                <span class="aw-mono-code">{info().url}</span>
              </div>
              <div>
                <strong>SPKI SHA-256 指纹：</strong>
                <span class="aw-mono-code">{info().spkiGroupedFingerprint}</span>
              </div>
            </div>
          )}
        </Show>

        <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
          <button
            type="button"
            class="aw-settings-btn"
            disabled={props.busy}
            onClick={handleClose}
          >
            取消
          </button>
          <button
            type="button"
            class="aw-settings-btn aw-settings-btn-primary"
            data-testid="pairing-submit-btn"
            disabled={props.busy || !preview()}
            onClick={() => void handleSubmit()}
          >
            {props.busy ? "配对验证中..." : "提交 2A 配对请求"}
          </button>
        </div>
      </div>
    </Show>
  );
}
