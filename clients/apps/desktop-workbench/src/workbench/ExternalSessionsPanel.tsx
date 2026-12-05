/**
 * 外部原生会话零落库浏览、只读预览、降级提示与一键登记续聊面板。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层与受控渲染（零 `innerHTML`、零原生 `<select>`）。
 */

import { For, Show, createEffect, createSignal } from "solid-js";
import {
  ContractCommandError,
  type ExternalNativeSessionSummary,
  type ExternalPreviewItem,
  type SessionTransportPort,
} from "@auriga/contract-client";
import { ExternalPreviewList } from "../components/ExternalPreviewList.js";
import { SelectField, type SelectFieldOption } from "../components/SelectField.js";
import type { WorkspacePreset } from "./ops-helpers.js";

const HARNESS_OPTIONS: readonly SelectFieldOption[] = [
  { value: "codex", label: "Codex (内置预设)" },
  { value: "pi", label: "Pi (内置预设)" },
  { value: "agy", label: "Antigravity (agy)" },
  { value: "__custom__", label: "自定义 Harness ID…" },
];

export interface ExternalSessionsPanelProps {
  readonly transport: SessionTransportPort | null;
  readonly canWrite: boolean;
  readonly presets: readonly WorkspacePreset[];
  readonly workspacePath: string;
  readonly harnessId: string;
  readonly nextRequestId: () => string;
  readonly onWorkspacePathChange: (path: string) => void;
  readonly onHarnessIdChange: (harnessId: string) => void;
  readonly onRegisteredOpen: (sessionId: string) => Promise<void>;
  readonly onReportBanner: (msg: string | null) => void;
}

export function ExternalSessionsPanel(props: ExternalSessionsPanelProps) {
  const [harnessSelect, setHarnessSelect] = createSignal("codex");
  const [customHarness, setCustomHarness] = createSignal("");
  const [sessions, setSessions] = createSignal<readonly ExternalNativeSessionSummary[]>([]);
  const [nextCursor, setNextCursor] = createSignal<string | null>(null);
  const [loadingList, setLoadingList] = createSignal(false);
  const [unsupportedReason, setUnsupportedReason] = createSignal<string | null>(null);
  const [selectedNativeId, setSelectedNativeId] = createSignal<string | null>(null);
  const [previewItems, setPreviewItems] = createSignal<readonly ExternalPreviewItem[]>([]);
  const [previewTruncated, setPreviewTruncated] = createSignal(false);
  const [loadingPreview, setLoadingPreview] = createSignal(false);
  const [promptText, setPromptText] = createSignal("");
  const [resuming, setResuming] = createSignal(false);

  createEffect(() => {
    const ext = props.harnessId;
    if (ext === "codex" || ext === "pi" || ext === "agy") {
      setHarnessSelect(ext);
    } else if (ext.trim().length > 0) {
      setHarnessSelect("__custom__");
      setCustomHarness(ext);
    }
  });

  const resolvedHarnessId = () =>
    harnessSelect() === "__custom__" ? customHarness().trim() : harnessSelect().trim();

  const handleSelectHarness = (val: string) => {
    setHarnessSelect(val);
    if (val !== "__custom__") {
      props.onHarnessIdChange(val);
    } else if (customHarness().trim()) {
      props.onHarnessIdChange(customHarness().trim());
    }
  };

  const handleFetchList = async (append: boolean) => {
    const t = props.transport;
    const workspacePath = props.workspacePath.trim();
    const harnessId = resolvedHarnessId();
    if (!t) {
      props.onReportBanner("宿主未连接，无法查询外部原生会话");
      return;
    }
    if (!workspacePath || !harnessId) {
      props.onReportBanner("请先填写工作区路径与有效 Harness ID");
      return;
    }

    setLoadingList(true);
    setUnsupportedReason(null);
    props.onReportBanner(null);
    try {
      const cursor = append ? nextCursor() : null;
      const result = await t.sendCommand(props.nextRequestId(), "external_sessions_list", {
        workspacePath,
        harnessId,
        cursor,
      });
      if (append) {
        setSessions((prev) => [...prev, ...result.sessions]);
      } else {
        setSessions(result.sessions);
        setSelectedNativeId(null);
        setPreviewItems([]);
        setPreviewTruncated(false);
      }
      setNextCursor(result.nextCursor ?? null);
    } catch (err) {
      if (err instanceof ContractCommandError && err.category === "capability_unsupported") {
        setUnsupportedReason(err.publicMessage);
        if (!append) {
          setSessions([]);
          setNextCursor(null);
          setSelectedNativeId(null);
          setPreviewItems([]);
          setPreviewTruncated(false);
        }
      } else {
        props.onReportBanner(err instanceof Error ? err.message : String(err));
      }
    } finally {
      setLoadingList(false);
    }
  };

  const handlePreviewSession = async (entry: ExternalNativeSessionSummary) => {
    const t = props.transport;
    if (!t) return;
    setSelectedNativeId(entry.nativeSessionId);
    setLoadingPreview(true);
    setPreviewTruncated(false);
    setUnsupportedReason(null);
    try {
      const res = await t.sendCommand(props.nextRequestId(), "external_session_preview", {
        workspacePath: entry.workspacePath || props.workspacePath.trim(),
        harnessId: entry.harnessId || resolvedHarnessId(),
        nativeSessionId: entry.nativeSessionId,
      });
      setPreviewItems(res.items);
      setPreviewTruncated(Boolean(res.truncated));
    } catch (err) {
      if (err instanceof ContractCommandError && err.category === "capability_unsupported") {
        setUnsupportedReason(err.publicMessage);
        setPreviewItems([]);
        setPreviewTruncated(false);
      } else {
        props.onReportBanner(err instanceof Error ? err.message : String(err));
      }
    } finally {
      setLoadingPreview(false);
    }
  };

  const handleRegisterOrPrompt = async (withPrompt: boolean) => {
    const t = props.transport;
    const nativeId = selectedNativeId();
    if (!t || !nativeId || !props.canWrite || resuming()) {
      return;
    }
    const targetEntry = sessions().find((s) => s.nativeSessionId === nativeId) ?? null;
    const trimmedPrompt = promptText().trim();
    if (withPrompt && !trimmedPrompt) {
      props.onReportBanner("请输入要续聊提交的首条消息内容");
      return;
    }
    setResuming(true);
    props.onReportBanner(null);
    try {
      const res = await t.sendCommand(props.nextRequestId(), "external_session_prompt", {
        workspacePath: targetEntry?.workspacePath || props.workspacePath.trim(),
        harnessId: targetEntry?.harnessId || resolvedHarnessId(),
        nativeSessionId: nativeId,
        title: targetEntry?.title ?? null,
        text: withPrompt ? trimmedPrompt : null,
        attachmentBlobIds: [],
      });
      if (withPrompt) {
        setPromptText("");
      }
      setSessions((prev) =>
        prev.map((s) =>
          s.nativeSessionId === nativeId ? { ...s, registeredSessionId: res.sessionId } : s,
        ),
      );
      await props.onRegisteredOpen(res.sessionId);
    } catch (err) {
      props.onReportBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setResuming(false);
    }
  };

  return (
    <section class="ext-panel" data-testid="external-sessions-panel">
      <div class="ext-toolbar-card">
        <div class="ext-toolbar-row">
          <div class="ext-field-grow">
            <label class="ext-field-label" for="external-workspace-input">
              工作区路径
            </label>
            <input
              id="external-workspace-input"
              type="text"
              class="desktop-input"
              data-testid="external-workspace-input"
              placeholder="输入目标工作区物理路径"
              value={props.workspacePath}
              onInput={(e) => props.onWorkspacePathChange(e.currentTarget.value)}
            />
          </div>

          <div class="ext-field-harness">
            <span class="ext-field-label">Harness</span>
            <SelectField
              testId="external-harness-select"
              ariaLabel="选择外部原生会话 Harness"
              options={HARNESS_OPTIONS}
              value={harnessSelect()}
              onChange={handleSelectHarness}
            />
          </div>

          <Show when={harnessSelect() === "__custom__"}>
            <div class="ext-field-harness">
              <label class="ext-field-label" for="external-custom-harness-input">
                自定义 ID
              </label>
              <input
                id="external-custom-harness-input"
                type="text"
                class="desktop-input"
                data-testid="external-custom-harness-input"
                placeholder="输入 Harness ID"
                value={customHarness()}
                onInput={(e) => {
                  const val = e.currentTarget.value;
                  setCustomHarness(val);
                  props.onHarnessIdChange(val.trim());
                }}
              />
            </div>
          </Show>

          <button
            type="button"
            class="desktop-button desktop-button-primary"
            data-testid="external-list-fetch-btn"
            disabled={loadingList()}
            onClick={() => void handleFetchList(false)}
          >
            {loadingList() ? "查询中…" : "浏览外部会话"}
          </button>
        </div>

        <Show when={props.presets.length > 0}>
          <div class="ext-preset-strip">
            <span class="tl-meta-muted">常用预设：</span>
            <For each={props.presets}>
              {(preset) => (
                <button
                  type="button"
                  class="desktop-button tl-btn-compact"
                  data-testid={`external-preset-${preset.id}`}
                  onClick={() => {
                    props.onWorkspacePathChange(preset.workspacePath);
                    props.onHarnessIdChange(preset.harnessId);
                  }}
                >
                  {preset.label}
                </button>
              )}
            </For>
          </div>
        </Show>

        <Show when={unsupportedReason()}>
          {(reason) => (
            <div class="wb-readonly-banner" data-testid="external-unsupported-notice">
              <span>当前 Harness 不支持外部原生会话能力（已优雅降级）：{reason()}</span>
            </div>
          )}
        </Show>
      </div>

      <div class="ext-split-body">
        <div class="ext-list-pane">
          <div class="ext-pane-header">
            <strong>外部原生会话列表（只读零落库）</strong>
            <span class="tl-meta-muted">{sessions().length} 项</span>
          </div>

          <div class="ext-list-scroll scroll-region" data-testid="external-session-list">
            <Show when={sessions().length === 0 && !loadingList()}>
              <div class="tl-meta-muted">点击“浏览外部会话”列出原生会话历史。</div>
            </Show>

            <For each={sessions()}>
              {(entry) => (
                <button
                  type="button"
                  class={
                    selectedNativeId() === entry.nativeSessionId
                      ? "wb-session-item wb-session-item-active ext-session-btn"
                      : "wb-session-item ext-session-btn"
                  }
                  data-testid={`external-session-item-${entry.nativeSessionId}`}
                  onClick={() => void handlePreviewSession(entry)}
                >
                  <div class="wb-session-title">{entry.title ?? entry.nativeSessionId}</div>
                  <div class="wb-session-meta">
                    <span>{entry.nativeSessionId}</span>
                    <span>{entry.harnessId}</span>
                    <Show when={entry.registeredSessionId}>
                      {(sid) => (
                        <span
                          class="wb-pill wb-pill-run"
                          data-testid={`external-registered-badge-${entry.nativeSessionId}`}
                        >
                          已登记: {sid()}
                        </span>
                      )}
                    </Show>
                  </div>
                  <div class="tl-meta-muted selectable-content ext-path-text">
                    {entry.workspacePath}
                  </div>
                </button>
              )}
            </For>

            <Show when={nextCursor() !== null}>
              <button
                type="button"
                class="desktop-button tl-btn-compact"
                data-testid="external-list-next-btn"
                disabled={loadingList()}
                onClick={() => void handleFetchList(true)}
              >
                {loadingList() ? "加载下一页中…" : "加载下一页"}
              </button>
            </Show>
          </div>
        </div>

        <div class="ext-preview-pane">
          <Show
            when={selectedNativeId()}
            fallback={
              <div class="tl-meta-muted" data-testid="external-preview-placeholder">
                从左侧选择一条外部原生会话以只读预览历史（此阶段不会写入本地 control.db 或 transcript.db）。
              </div>
            }
          >
            {(nativeId) => (
              <div class="ext-preview-wrapper">
                <Show when={!loadingPreview() && previewTruncated()}>
                  <div
                    class="wb-readonly-banner"
                    role="status"
                    data-testid="external-preview-truncated-notice"
                  >
                    <span>预览内容较长已截断，登记续聊后可分页查看完整记录</span>
                  </div>
                </Show>

                <ExternalPreviewList
                  nativeSessionId={nativeId()}
                  items={previewItems()}
                  loading={loadingPreview()}
                />

                <Show when={props.canWrite}>
                  <div class="ext-resume-actions" data-testid="external-write-actions">
                    <button
                      type="button"
                      class="desktop-button"
                      data-testid="external-register-open-btn"
                      disabled={resuming()}
                      onClick={() => void handleRegisterOrPrompt(false)}
                    >
                      {resuming() ? "登记中…" : "登记并打开"}
                    </button>
                    <input
                      type="text"
                      class="desktop-input"
                      data-testid="external-prompt-input"
                      placeholder="输入首条续聊消息并打开会话…"
                      value={promptText()}
                      onInput={(e) => setPromptText(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          void handleRegisterOrPrompt(true);
                        }
                      }}
                    />
                    <button
                      type="button"
                      class="desktop-button desktop-button-primary"
                      data-testid="external-prompt-submit-btn"
                      disabled={resuming()}
                      onClick={() => void handleRegisterOrPrompt(true)}
                    >
                      提交首条消息并打开
                    </button>
                  </div>
                </Show>
              </div>
            )}
          </Show>
        </div>
      </div>
    </section>
  );
}
