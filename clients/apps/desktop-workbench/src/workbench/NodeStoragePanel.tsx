/**
 * 多节点存储拆解账单、纯提示性软水位横幅与二次确认冷态瘦身面板。
 *
 * 严格遵守：
 * - `styles -> components -> workbench` 单向分层；
 * - 零 `innerHTML`、零原生 `<select>`；
 * - 对 `remote_notifier` 与未授权连接绝不发起任何存储查询或瘦身请求；
 * - 当外部原生目录 `displayPath === null` 时仅显示脱敏占位文本，绝不拼接宿主机路径。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type {
  AccessScope,
  SessionTransportPort,
  StorageCompactColdResult,
  StorageStatsResult,
} from "@auriga/contract-client";
import { ConfirmDialog } from "../components/ConfirmDialog.js";
import {
  canAccessNodeStorage,
  formatBpsPercent,
  formatBytes,
  formatCompactResultFeedback,
  formatNativePathDisplay,
  formatTranscriptPagesSummary,
  isRedactedNativePath,
  summarizeSoftWarnings,
} from "./storage-helpers.js";

export interface NodeStoragePanelProps {
  readonly nodeId: string;
  readonly nodeKind: "local" | "remote";
  readonly grantedScope: AccessScope | null;
  readonly transport: SessionTransportPort | null;
  readonly nextRequestId: () => string;
  readonly onStatsLoaded?: ((nodeId: string, stats: StorageStatsResult) => void) | undefined;
  readonly onReportBanner?: ((msg: string | null) => void) | undefined;
}

export function NodeStoragePanel(props: NodeStoragePanelProps) {
  const [stats, setStats] = createSignal<StorageStatsResult | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [confirmOpen, setConfirmOpen] = createSignal(false);
  const [compacting, setCompacting] = createSignal(false);
  const [compactFeedback, setCompactFeedback] = createSignal<StorageCompactColdResult | null>(null);

  // 单调递增序列，防止切换节点或快速刷新时旧响应覆盖新节点状态。
  let activeFetchSeq = 0;

  const storageAllowed = createMemo(() => canAccessNodeStorage(props.grantedScope));
  const warningSummary = createMemo(() => {
    const current = stats();
    return current ? summarizeSoftWarnings(current) : null;
  });

  const fetchStats = async (
    targetNodeId: string,
    activeTransport: SessionTransportPort | null,
    scope: AccessScope | null,
  ) => {
    if (!targetNodeId || !activeTransport || !canAccessNodeStorage(scope)) {
      return;
    }
    const seq = ++activeFetchSeq;
    setLoading(true);
    setErrorMsg(null);
    try {
      const res = await activeTransport.sendCommand(props.nextRequestId(), "storage_stats", {});
      if (seq !== activeFetchSeq || props.nodeId !== targetNodeId) {
        return;
      }
      setStats(res);
      props.onStatsLoaded?.(targetNodeId, res);
    } catch (err) {
      if (seq !== activeFetchSeq || props.nodeId !== targetNodeId) {
        return;
      }
      const message = err instanceof Error ? err.message : String(err);
      setErrorMsg(message);
      props.onReportBanner?.(message);
    } finally {
      if (seq === activeFetchSeq) {
        setLoading(false);
      }
    }
  };

  createEffect(() => {
    const nid = props.nodeId;
    const t = props.transport;
    const scope = props.grantedScope;
    // 切换节点或连接重连时重置旧节点账单与上次瘦身提示，避免跨节点误显。
    setStats(null);
    setCompactFeedback(null);
    setErrorMsg(null);
    setConfirmOpen(false);
    if (!nid || !t || !canAccessNodeStorage(scope)) {
      return;
    }
    void fetchStats(nid, t, scope);
  });

  const handleConfirmCompact = async () => {
    const nid = props.nodeId;
    const t = props.transport;
    if (!nid || !t || !storageAllowed() || compacting()) {
      return;
    }
    setCompacting(true);
    setErrorMsg(null);
    props.onReportBanner?.(null);
    try {
      const result = await t.sendCommand(props.nextRequestId(), "storage_compact_cold", {
        archivedMinAgeDays: 0,
        subagentMinAgeDays: 0,
      });
      if (props.nodeId !== nid) {
        return;
      }
      setCompactFeedback(result);
      setConfirmOpen(false);
      await fetchStats(nid, t, props.grantedScope);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setErrorMsg(message);
      props.onReportBanner?.(message);
    } finally {
      setCompacting(false);
    }
  };

  return (
    <Show when={storageAllowed()}>
      <section class="storage-panel-root" data-testid="node-storage-panel">
        <div class="storage-panel-card">
          <div class="storage-panel-header">
            <div class="storage-header-meta">
              <strong>节点存储拆解账单与冷态瘦身</strong>
              <span class="tl-meta-muted selectable-content">
                节点：{props.nodeId} · 类型：{props.nodeKind === "local" ? "本机宿主" : "远程节点"} ·
                权限：{props.grantedScope ?? "unknown"}
              </span>
            </div>
            <div class="storage-header-actions">
              <button
                type="button"
                class="desktop-button tl-btn-compact"
                data-testid="storage-refresh-btn"
                disabled={loading() || compacting() || !props.transport}
                onClick={() => void fetchStats(props.nodeId, props.transport, props.grantedScope)}
              >
                {loading() ? "统计刷新中…" : "刷新账单"}
              </button>
              <button
                type="button"
                class="desktop-button desktop-button-primary tl-btn-compact"
                data-testid="storage-compact-btn"
                disabled={compacting() || !props.transport}
                onClick={() => setConfirmOpen(true)}
              >
                {compacting() ? "瘦身执行中…" : "一键瘦身"}
              </button>
            </div>
          </div>

          <Show when={errorMsg()}>
            {(err) => (
              <div class="tl-error-note" data-testid="storage-error-note">
                {err()}
              </div>
            )}
          </Show>

          <Show when={warningSummary()?.hasWarnings}>
            <div
              class="storage-soft-warning-banner"
              role="status"
              data-testid="storage-soft-warning-banner"
            >
              <strong>
                软水位纯提示预警（{warningSummary()?.count ?? 0} 项，绝不阻塞操作或自动删除主对话）
              </strong>
              <ul class="storage-soft-warning-list">
                <For each={warningSummary()?.items ?? []}>
                  {(item) => (
                    <li data-testid={`storage-soft-warning-item-${item.kind}`}>
                      <span>{item.title}：</span>
                      <span class="selectable-content">{item.detail}</span>
                      <span class="storage-num">
                        {" "}
                        （实际 {item.actualFormatted} / 阈值 {item.thresholdFormatted}）
                      </span>
                    </li>
                  )}
                </For>
              </ul>
            </div>
          </Show>

          <Show when={compactFeedback()}>
            {(fb) => (
              <div
                class="storage-compact-result selectable-content"
                data-testid="storage-compact-result"
              >
                {formatCompactResultFeedback(fb())}
              </div>
            )}
          </Show>

          <Show
            when={stats()}
            fallback={
              <div class="tl-meta-muted" data-testid="storage-loading-hint">
                {loading()
                  ? "正在采集节点存储账单…"
                  : props.transport
                    ? "暂无存储账单快照，可点击“刷新账单”。"
                    : "当前节点未连接，无法拉取存储账单。"}
              </div>
            }
          >
            {(st) => (
              <>
                <div class="storage-summary-grid" data-testid="storage-summary-grid">
                  <div class="storage-stat-tile">
                    <span class="storage-stat-label">Auriga 托管总占用</span>
                    <span class="storage-stat-value" data-testid="storage-managed-total">
                      {formatBytes(st().aurigaManagedTotalBytes)}
                    </span>
                  </div>
                  <div class="storage-stat-tile">
                    <span class="storage-stat-label">所在卷可用空间</span>
                    <span class="storage-stat-value" data-testid="storage-disk-available">
                      {st().diskAvailableBytes !== null
                        ? formatBytes(st().diskAvailableBytes!)
                        : "探测不可用"}
                    </span>
                  </div>
                  <div class="storage-stat-tile">
                    <span class="storage-stat-label">后台自动冷态折叠</span>
                    <span class="storage-stat-value" data-testid="storage-auto-compact-status">
                      {st().autoCompactEnabled ? "已开启" : "默认关闭"}
                    </span>
                  </div>
                </div>

                <div class="storage-breakdown-grid">
                  <div class="storage-section-box" data-testid="storage-db-breakdown">
                    <span class="storage-section-title">数据库与页拆解</span>
                    <dl class="ops-kv-list selectable-content">
                      <div class="ops-kv-row">
                        <dt>control.db</dt>
                        <dd class="storage-num" data-testid="storage-control-db-bytes">
                          {formatBytes(st().controlDbBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>transcript.db</dt>
                        <dd class="storage-num" data-testid="storage-transcript-db-bytes">
                          {formatBytes(st().transcriptDbBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>transcript.db-wal</dt>
                        <dd class="storage-num" data-testid="storage-transcript-wal-bytes">
                          {formatBytes(st().transcriptWalBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>有效数据页 / Freelist 空闲页</dt>
                        <dd class="storage-num" data-testid="storage-transcript-pages-summary">
                          {formatTranscriptPagesSummary(st())}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>子代理逻辑占比</dt>
                        <dd class="storage-num" data-testid="storage-subagent-share">
                          {formatBytes(st().subagentEventsBytes)} (
                          {formatBpsPercent(st().subagentShareBps)} / {st().subagentShareBps} bps)
                        </dd>
                      </div>
                    </dl>
                  </div>

                  <div class="storage-section-box" data-testid="storage-blobs-breakdown">
                    <span class="storage-section-title">
                      blobs/ 四分类占用（共 {formatBytes(st().blobsTotalBytes)}）
                    </span>
                    <dl class="ops-kv-list selectable-content">
                      <div class="ops-kv-row">
                        <dt>持久上行附件</dt>
                        <dd class="storage-num" data-testid="storage-blobs-attachments">
                          {formatBytes(st().blobsAttachmentsBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>提取内联光栅图 (cm-*)</dt>
                        <dd class="storage-num" data-testid="storage-blobs-inline-media">
                          {formatBytes(st().blobsInlineMediaBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>外置 Zstd 正文 (tz-*)</dt>
                        <dd class="storage-num" data-testid="storage-blobs-offloaded-text">
                          {formatBytes(st().blobsOffloadedTextBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>未转正临时附件</dt>
                        <dd class="storage-num" data-testid="storage-blobs-ephemeral">
                          {formatBytes(st().blobsEphemeralBytes)}
                        </dd>
                      </div>
                      <div class="ops-kv-row">
                        <dt>待折叠候选 / 已折叠条目</dt>
                        <dd class="storage-num" data-testid="storage-compaction-counts">
                          {st().eligibleArchivedSessions} 会话 · {st().eligibleSettledSubagents} 子代理 /
                          已折叠 {st().alreadyCompactedItems} 条
                        </dd>
                      </div>
                    </dl>
                  </div>
                </div>

                <div class="storage-section-box" data-testid="storage-native-dirs-section">
                  <span class="storage-section-title">已知外部原生 Harness 目录（只读参考）</span>
                  <Show
                    when={st().nativeHarnessDirs.length > 0}
                    fallback={<div class="tl-meta-muted">未探测到已知外部原生目录。</div>}
                  >
                    <div class="storage-native-list">
                      <For each={st().nativeHarnessDirs}>
                        {(entry) => {
                          const effectiveEntry = () =>
                            props.nodeKind === "remote" ? { ...entry, displayPath: null } : entry;
                          return (
                            <div
                              class="storage-native-item selectable-content"
                              data-testid={`storage-native-dir-${entry.harnessId}`}
                            >
                              <div class="ops-inline-row">
                                <strong>{entry.harnessId}</strong>
                                <span class="storage-num tl-meta-muted">
                                  {formatBytes(entry.byteLen)} · {entry.fileCount} 文件
                                  {entry.truncated ? "（已达扫描上限截断）" : ""}
                                </span>
                              </div>
                              <div
                                class="tl-meta-muted ext-path-text"
                                data-testid={`storage-native-path-${entry.harnessId}`}
                                data-redacted={isRedactedNativePath(effectiveEntry()) ? "true" : "false"}
                              >
                                {formatNativePathDisplay(effectiveEntry())}
                              </div>
                            </div>
                          );
                        }}
                      </For>
                    </div>
                  </Show>
                </div>
              </>
            )}
          </Show>
        </div>

        <ConfirmDialog
          open={confirmOpen()}
          testId="storage-compact-confirm-dialog"
          title="确认执行一键冷态瘦身"
          description="本次瘦身仅折叠已归档会话与已完结子代理过程输出，永久保留全部主对话与图像附件。执行过程原子幂等，不会影响运行中活跃会话。"
          confirmLabel={compacting() ? "冷态瘦身中…" : "确认瘦身"}
          cancelLabel="取消"
          danger={false}
          busy={compacting()}
          onCancel={() => setConfirmOpen(false)}
          onConfirm={() => void handleConfirmCompact()}
        />
      </section>
    </Show>
  );
}
