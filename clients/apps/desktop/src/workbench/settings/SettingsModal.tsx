/**
 * F-07 双栏弹窗式设置中心主容器：
 * - 固定标签顺序：「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」；
 * - 按四级 `AccessScope` 自动裁剪可见标签与受限功能；
 * - 宽屏双栏、`<640px` 顶部可横滑标签栏，实色 `--modal-mask` 遮罩，注册 `tier: "modal"` Escape 拦截。
 */

import { For, Show, createEffect, createMemo } from "solid-js";
import type {
  AccessScope,
  HarnessCatalogEntry,
  HarnessReloadEnvResult,
  HarnessRuntimeConfigItem,
  HostBackupCreatedResult,
  HostDoctorSummary,
  PairedDeviceSummary,
  PendingPairingRequestSummary,
  RemoteGatewayStatusResult,
  RemotePairingCodeResult,
  RemotePeerRole,
  StorageCompactColdResult,
  StorageStatsResult,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import type { IconName } from "../../components/ui/icon-paths.js";
import type { CanonicalThemeScheme, DesktopPlatformTag } from "../../styles/theme.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import { AppearanceTab } from "./AppearanceTab.js";
import { DiagnosticsTab } from "./DiagnosticsTab.js";
import { EnvironmentsTab, type SettingsEnvironmentNode } from "./EnvironmentsTab.js";
import { HarnessesTab, type HarnessConfigUpdateInput } from "./HarnessesTab.js";
import { PolicyTab } from "./PolicyTab.js";
import { ShortcutsTab } from "./ShortcutsTab.js";
import {
  SETTINGS_TABS,
  resolveSettingsCapabilities,
  type ChatDisplayDensity,
  type ReadingWidthPx,
  type SettingsTabId,
} from "./settings-helpers.js";

export interface SettingsModalProps {
  readonly open: boolean;
  readonly activeTab: SettingsTabId;
  readonly onChangeTab: (tab: SettingsTabId) => void;
  readonly onClose: () => void;
  readonly grantedScope: AccessScope;
  readonly platform: DesktopPlatformTag;
  readonly nodes: readonly SettingsEnvironmentNode[];
  readonly envBusy: boolean;
  readonly pairingBusy: boolean;
  readonly pairingError: string | null;
  readonly hostIdentityFingerprint: string;
  readonly gatewayStatus: RemoteGatewayStatusResult | null;
  readonly gatewayBusy: boolean;
  readonly gatewayError: string | null;
  readonly pendingPairingRequests: readonly PendingPairingRequestSummary[];
  readonly pairedDevices: readonly PairedDeviceSummary[];
  readonly harnesses: readonly HarnessRuntimeConfigItem[];
  readonly availableCatalog?: readonly HarnessCatalogEntry[] | undefined;
  readonly activeHarnessNodeId?: string | undefined;
  readonly onSelectHarnessNode?: ((nodeId: string) => void) | undefined;
  readonly harnessBusy: boolean;
  readonly reloadEnvBusy?: boolean | undefined;
  readonly reloadEnvResult?: HarnessReloadEnvResult | null | undefined;
  readonly reloadEnvError?: string | null | undefined;
  readonly focusHarnessId?: string | null | undefined;
  readonly defaultWorktree: boolean;
  readonly theme: CanonicalThemeScheme;
  readonly density: ChatDisplayDensity;
  readonly readingWidth?: ReadingWidthPx | undefined;
  readonly activeStorageNodeId: string;
  readonly doctorReport: HostDoctorSummary | null;
  readonly doctorBusy: boolean;
  readonly storageStats: StorageStatsResult | null;
  readonly storageBusy: boolean;
  readonly compactResult: StorageCompactColdResult | null;
  readonly backupBusy: boolean;
  readonly backupResult: HostBackupCreatedResult | null;
  readonly backupError: string | null;
  readonly onReconnectLocalHost: () => Promise<void>;
  readonly onShutdownLocalHost: () => Promise<void>;
  readonly onRemoveRemoteNode: (nodeId: string) => Promise<void>;
  readonly onReconnectRemoteNode?: ((nodeId: string) => Promise<void>) | undefined;
  readonly onSubmitPairing: (rawCode: string, label: string | null) => Promise<void>;
  readonly onEnableGateway: (listenAddr: string) => Promise<void>;
  readonly onDisableGateway: () => Promise<void>;
  readonly onIssuePairingCode: () => Promise<RemotePairingCodeResult | null>;
  readonly onDecidePairingRequest: (
    requestId: string,
    approve: boolean,
    grantedRole: RemotePeerRole,
  ) => Promise<void>;
  readonly onRevokeDevice: (deviceId: string) => Promise<void>;
  readonly onUpdateHarnessConfig: (input: HarnessConfigUpdateInput) => Promise<void>;
  readonly onRemoveHarnessConfig?: ((harnessId: string) => Promise<void>) | undefined;
  readonly onReloadHarnessEnv?: (() => Promise<void>) | undefined;
  readonly onToggleDefaultWorktree: (next: boolean) => void;
  readonly onChangeTheme: (next: CanonicalThemeScheme) => void;
  readonly onChangeDensity: (next: ChatDisplayDensity) => void;
  readonly onChangeReadingWidth?: ((next: ReadingWidthPx) => void) | undefined;
  readonly onSelectStorageNode: (nodeId: string) => void;
  readonly onRunDoctor: () => Promise<void>;
  readonly onRefreshStorage: (nodeId: string) => Promise<void>;
  readonly onCompactStorage: (nodeId: string) => Promise<void>;
  readonly onCreateBackup: (physicalAbsPath: string) => Promise<void>;
}

function getTabIcon(id: SettingsTabId): IconName {
  switch (id) {
    case "environments":
      return "server";
    case "harnesses":
      return "layers";
    case "policy":
      return "shield-check";
    case "appearance":
      return "sparkles";
    case "shortcuts":
      return "terminal";
    case "diagnostics":
      return "stethoscope";
  }
}

export function SettingsModal(props: SettingsModalProps) {
  const caps = createMemo(() => resolveSettingsCapabilities(props.grantedScope));
  const visibleTabMetas = createMemo(() =>
    SETTINGS_TABS.filter((t) => caps().visibleTabs.includes(t.id)),
  );
  const envTabs = createMemo(() =>
    visibleTabMetas().filter((t) => t.group === "环境与驱动"),
  );
  const prefTabs = createMemo(() =>
    visibleTabMetas().filter((t) => t.group === "会话与偏好"),
  );

  const effectiveTab = createMemo<SettingsTabId>(() => {
    const allowed = caps().visibleTabs;
    if (allowed.includes(props.activeTab)) {
      return props.activeTab;
    }
    return allowed[0] ?? "appearance";
  });

  createEffect(() => {
    if (props.open && !caps().visibleTabs.includes(props.activeTab)) {
      props.onChangeTab(effectiveTab());
    }
  });

  useEscapeHandler(() =>
    props.open
      ? {
          id: "settings-modal",
          tier: "modal",
          onEscape: props.onClose,
        }
      : null,
  );

  const onlineNodeCount = createMemo(
    () => props.nodes.filter((n) => n.connected).length,
  );

  return (
    <Show when={props.open}>
      <div
        class="aw-settings-backdrop"
        data-testid="settings-modal-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) {
            props.onClose();
          }
        }}
      >
        <section
          class="aw-settings-modal"
          role="dialog"
          aria-modal="true"
          aria-label="工作台设置中心"
          data-testid="settings-modal"
        >
          <header class="aw-settings-header">
            <div class="aw-settings-title-group">
              <Icon name="settings" size={16} />
              <h2 class="aw-settings-title">工作台设置中心</h2>
              <span class="aw-settings-scope-pill" data-testid="settings-scope-pill">
                {props.grantedScope}
              </span>
            </div>
            <button
              type="button"
              class="aw-settings-btn"
              aria-label="关闭设置中心"
              data-testid="settings-close-btn"
              onClick={() => props.onClose()}
            >
              <Icon name="x" size={14} />
              <span>关闭</span>
            </button>
          </header>

          {/* 窄屏顶部可横滑标签栏 */}
          <div class="aw-settings-mobile-tabs" data-testid="settings-mobile-tabs">
            <For each={visibleTabMetas()}>
              {(tab) => (
                <button
                  type="button"
                  class="aw-settings-mobile-tab"
                  data-active={effectiveTab() === tab.id ? "true" : "false"}
                  data-testid={`settings-mobile-tab-${tab.id}`}
                  onClick={() => props.onChangeTab(tab.id)}
                >
                  {tab.label}
                </button>
              )}
            </For>
          </div>

          <div class="aw-settings-body">
            {/* 桌面左侧双栏导航 */}
            <nav class="aw-settings-nav scroll-region" aria-label="设置分类" data-testid="settings-nav">
              <Show when={envTabs().length > 0}>
                <div class="aw-settings-nav-group">
                  <div class="aw-settings-nav-heading">环境与驱动</div>
                  <For each={envTabs()}>
                    {(tab) => (
                      <button
                        type="button"
                        class="aw-settings-nav-btn"
                        data-active={effectiveTab() === tab.id ? "true" : "false"}
                        data-testid={`settings-nav-${tab.id}`}
                        onClick={() => props.onChangeTab(tab.id)}
                      >
                        <span class="aw-settings-nav-btn-label">
                          <Icon name={getTabIcon(tab.id)} size={14} />
                          <span>{tab.label}</span>
                        </span>
                        <Show when={tab.id === "environments"}>
                          <span class="aw-settings-nav-badge">
                            {onlineNodeCount()}/{props.nodes.length}
                          </span>
                        </Show>
                      </button>
                    )}
                  </For>
                </div>
              </Show>

              <div class="aw-settings-nav-group">
                <div class="aw-settings-nav-heading">会话与偏好</div>
                <For each={prefTabs()}>
                  {(tab) => (
                    <button
                      type="button"
                      class="aw-settings-nav-btn"
                      data-active={effectiveTab() === tab.id ? "true" : "false"}
                      data-testid={`settings-nav-${tab.id}`}
                      onClick={() => props.onChangeTab(tab.id)}
                    >
                      <span class="aw-settings-nav-btn-label">
                        <Icon name={getTabIcon(tab.id)} size={14} />
                        <span>{tab.label}</span>
                      </span>
                    </button>
                  )}
                </For>
              </div>
            </nav>

            {/* 右侧主内容滚动区 */}
            <div class="aw-settings-content">
              <div class="aw-settings-scroll scroll-region" data-testid="settings-scroll-content">
                <Show when={effectiveTab() === "environments"}>
                  <EnvironmentsTab
                    grantedScope={props.grantedScope}
                    nodes={props.nodes}
                    busy={props.envBusy}
                    pairingBusy={props.pairingBusy}
                    pairingError={props.pairingError}
                    hostIdentityFingerprint={props.hostIdentityFingerprint}
                    gatewayStatus={props.gatewayStatus}
                    gatewayBusy={props.gatewayBusy}
                    gatewayError={props.gatewayError}
                    pendingPairingRequests={props.pendingPairingRequests}
                    pairedDevices={props.pairedDevices}
                    onReconnectLocalHost={props.onReconnectLocalHost}
                    onShutdownLocalHost={props.onShutdownLocalHost}
                    onRemoveRemoteNode={props.onRemoveRemoteNode}
                    onReconnectRemoteNode={props.onReconnectRemoteNode}
                    onSubmitPairing={props.onSubmitPairing}
                    onEnableGateway={props.onEnableGateway}
                    onDisableGateway={props.onDisableGateway}
                    onIssuePairingCode={props.onIssuePairingCode}
                    onDecidePairingRequest={props.onDecidePairingRequest}
                    onRevokeDevice={props.onRevokeDevice}
                  />
                </Show>

                <Show when={effectiveTab() === "harnesses" && caps().canManageHarnesses}>
                  <HarnessesTab
                    harnesses={props.harnesses}
                    availableCatalog={props.availableCatalog}
                    grantedScope={props.grantedScope}
                    nodes={props.nodes}
                    activeHarnessNodeId={props.activeHarnessNodeId}
                    onSelectHarnessNode={props.onSelectHarnessNode}
                    busy={props.harnessBusy}
                    reloadEnvBusy={props.reloadEnvBusy}
                    reloadEnvResult={props.reloadEnvResult}
                    reloadEnvError={props.reloadEnvError}
                    focusHarnessId={props.focusHarnessId}
                    onUpdateHarnessConfig={props.onUpdateHarnessConfig}
                    onRemoveHarnessConfig={props.onRemoveHarnessConfig}
                    onReloadHarnessEnv={props.onReloadHarnessEnv}
                  />
                </Show>

                <Show when={effectiveTab() === "policy"}>
                  <PolicyTab
                    defaultWorktree={props.defaultWorktree}
                    onToggleDefaultWorktree={props.onToggleDefaultWorktree}
                  />
                </Show>

                <Show when={effectiveTab() === "appearance"}>
                  <AppearanceTab
                    theme={props.theme}
                    density={props.density}
                    readingWidth={props.readingWidth}
                    onChangeTheme={props.onChangeTheme}
                    onChangeDensity={props.onChangeDensity}
                    onChangeReadingWidth={props.onChangeReadingWidth}
                  />
                </Show>

                <Show when={effectiveTab() === "shortcuts"}>
                  <ShortcutsTab platform={props.platform} />
                </Show>

                <Show when={effectiveTab() === "diagnostics"}>
                  <DiagnosticsTab
                    grantedScope={props.grantedScope}
                    nodes={props.nodes}
                    activeStorageNodeId={props.activeStorageNodeId}
                    onSelectStorageNode={props.onSelectStorageNode}
                    doctorReport={props.doctorReport}
                    doctorBusy={props.doctorBusy}
                    onRunDoctor={props.onRunDoctor}
                    storageStats={props.storageStats}
                    storageBusy={props.storageBusy}
                    compactResult={props.compactResult}
                    onRefreshStorage={props.onRefreshStorage}
                    onCompactStorage={props.onCompactStorage}
                    backupBusy={props.backupBusy}
                    backupResult={props.backupResult}
                    backupError={props.backupError}
                    onCreateBackup={props.onCreateBackup}
                  />
                </Show>
              </div>
            </div>
          </div>
        </section>
      </div>
    </Show>
  );
}
