/**
 * 新建项目会话受控弹窗（基于 `@kobalte/core/dialog` + `switch` + `select`）：
 * - 支持手动输入（含 `~/` 前缀展开）与本机/远程统一的受控目录浏览弹窗；
 * - 仅展示并允许选择具备会话写入权限的环境节点，严格拦截只读哨兵节点；
 * - 支持独立 Git Worktree 隔离开关与基线分支选择；
 * - 离线节点强拦截提交并提供「前往环境设置」快捷跳转回调。
 */

import type {
  HarnessCapabilities,
  HarnessPermissionModeWire,
  HarnessRuntimeConfigItem,
  HostCreateDirectoryResult,
  HostListDirectoriesResult,
} from "@auriga/contract-client";
import { Dialog } from "@kobalte/core/dialog";
import { Select } from "@kobalte/core/select";
import { Switch } from "@kobalte/core/switch";
import { For, Show, createEffect, createMemo, createSignal, on, untrack } from "solid-js";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import { resolveEffectivePermissionModeForHarness } from "../settings/settings-helpers.js";
import { formatCanonicalHarnessName } from "../sidebar/sidebar-model.js";
import { canWriteSessions, type WorkbenchNodeEntry } from "../workbench-store.js";
import { DirectoryBrowserModal } from "./DirectoryBrowserModal.js";
import {
  collectKnownWorkspacesForNode,
  filterWritableNewSessionNodes,
  resolveCapabilitiesForNodeHarness,
  resolveConfiguredDefaultPermissionModeForNodeHarness,
  resolveInitialSessionModel,
  resolveNodeHarnessOptions,
  resolvePreferredNewSessionNodeId,
  resolveSubmittedSessionModel,
  resolveSubmittedSessionPermissionMode,
  resolveWorkspacePathOnNodeSwitch,
} from "./session-modals-model.js";

export interface NewSessionSubmitParams {
  readonly nodeId: string;
  readonly workspacePath: string;
  readonly harnessId: string;
  readonly title: string | null;
  readonly model?: string | null | undefined;
  readonly permissionMode?: string | null | undefined;
  readonly useWorktree: boolean;
  readonly baseBranch: string | null;
  readonly newBranch: string | null;
}

export interface NewSessionModalProps {
  readonly open: boolean;
  readonly nodeOrder: readonly string[];
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly initialNodeId?: string | null | undefined;
  readonly initialWorkspacePath?: string | null | undefined;
  readonly recentWorkspacesByNode?: Readonly<Record<string, readonly string[]>> | undefined;
  readonly harnessConfigsByNode?:
    | Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>>
    | undefined;
  readonly localNodeId?: string | null | undefined;
  readonly busy?: boolean | undefined;
  readonly submitError?: string | null | undefined;
  readonly onClearSubmitError?: (() => void) | undefined;
  readonly onClose: () => void;
  readonly onOpenEnvironmentSettings: (nodeId: string) => void;
  readonly onListDirectories?:
    | ((nodeId: string, path: string | null) => Promise<HostListDirectoriesResult>)
    | undefined;
  readonly onCreateDirectory?:
    | ((nodeId: string, parentPath: string, name: string) => Promise<HostCreateDirectoryResult>)
    | undefined;
  readonly onRefreshNodeHarnessConfigs?: ((nodeId: string) => void) | undefined;
  readonly onOpenHarnessSettings?: (() => void) | undefined;
  readonly onSubmit: (params: NewSessionSubmitParams) => void | Promise<void>;
}

const BASE_BRANCH_OPTIONS = ["main", "develop", "master"] as const;

export function NewSessionModal(props: NewSessionModalProps) {
  const [selectedNodeId, setSelectedNodeId] = createSignal("");
  const [workspacePath, setWorkspacePath] = createSignal("");
  const [harnessId, setHarnessId] = createSignal("");
  const [title, setTitle] = createSignal("");
  const [selectedModel, setSelectedModel] = createSignal<string | null>(null);
  const [modelTouched, setModelTouched] = createSignal(false);
  const [selectedPermissionMode, setSelectedPermissionMode] = createSignal<string | null>(null);
  const [permissionTouched, setPermissionTouched] = createSignal(false);
  const [useWorktree, setUseWorktree] = createSignal(false);
  const [baseBranch, setBaseBranch] = createSignal("main");
  const [newBranch, setNewBranch] = createSignal("");
  const [validationError, setValidationError] = createSignal<string | null>(null);
  const [dirBrowserOpen, setDirBrowserOpen] = createSignal(false);
  const [initialContext, setInitialContext] = createSignal<{
    readonly nodeId: string;
    readonly path: string | null;
  }>({ nodeId: "", path: null });

  const clearErrors = () => {
    setValidationError(null);
    props.onClearSubmitError?.();
  };

  const activeError = createMemo(() => validationError() ?? props.submitError ?? null);

  const writableNodes = createMemo(() =>
    filterWritableNewSessionNodes(props.nodeOrder, props.nodesById),
  );

  createEffect(
    on(
      () =>
        [
          props.open,
          props.initialNodeId ?? null,
          props.initialWorkspacePath ?? null,
        ] as const,
      ([open, initialNodeId, initialWorkspacePath]) => {
        if (!open) {
          return;
        }
        untrack(() => {
          const nodes = writableNodes();
          const preferredNode = resolvePreferredNewSessionNodeId(nodes, initialNodeId);
          setSelectedNodeId(preferredNode);

          const node = preferredNode ? props.nodesById[preferredNode] : undefined;
          const knownPaths = collectKnownWorkspacesForNode(
            node?.sessions ?? [],
            preferredNode ? (props.recentWorkspacesByNode?.[preferredNode] ?? []) : [],
          );
          setWorkspacePath(initialWorkspacePath?.trim() || knownPaths[0] || "");
          setInitialContext({
            nodeId: preferredNode,
            path: initialWorkspacePath?.trim() || null,
          });
          const harnessResolution = resolveNodeHarnessOptions(
            preferredNode,
            node,
            props.harnessConfigsByNode,
          );
          setHarnessId(harnessResolution.defaultHarnessId ?? "");
          setTitle("");
          setUseWorktree(false);
          setBaseBranch("main");
          setNewBranch("");
          clearErrors();
          setDirBrowserOpen(false);
        });
      },
    ),
  );

  useEscapeHandler(() =>
    props.open && !props.busy && !dirBrowserOpen()
      ? {
          id: "modal-new-session",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  const selectedNode = createMemo<WorkbenchNodeEntry | null>(
    () => props.nodesById[selectedNodeId()] ?? null,
  );

  const nodeHarnessResolution = createMemo(() =>
    resolveNodeHarnessOptions(
      selectedNodeId(),
      selectedNode(),
      props.harnessConfigsByNode,
      harnessId(),
    ),
  );

  const enabledHarnessOptions = createMemo(() => nodeHarnessResolution().options);

  const allHarnessesDisabled = createMemo(() => nodeHarnessResolution().allDisabled);

  const hasEnabledHarness = createMemo(() => {
    const current = harnessId();
    const options = enabledHarnessOptions();
    return options.length > 0 && options.some((opt) => opt.harnessId === current);
  });

  createEffect(
    on(
      () => [props.open, selectedNodeId(), enabledHarnessOptions()] as const,
      ([open, , options]) => {
        if (!open) {
          return;
        }
        untrack(() => {
          const cur = harnessId();
          if (!options.some((opt) => opt.harnessId === cur)) {
            setHarnessId(nodeHarnessResolution().defaultHarnessId ?? "");
          }
        });
      },
    ),
  );

  const currentCapabilities = createMemo<HarnessCapabilities | null>(() => {
    const hid = harnessId();
    if (!hid) {
      return null;
    }
    return resolveCapabilitiesForNodeHarness(
      selectedNodeId(),
      hid,
      selectedNode(),
      props.harnessConfigsByNode,
    );
  });

  const configuredDefaultPermissionMode = createMemo<string | null>(() => {
    const hid = harnessId();
    if (!hid) {
      return null;
    }
    return resolveConfiguredDefaultPermissionModeForNodeHarness(
      selectedNodeId(),
      hid,
      props.harnessConfigsByNode,
    );
  });

  const availableModels = createMemo<readonly string[]>(() => currentCapabilities()?.models ?? []);

  const availablePermissionModes = createMemo<readonly HarnessPermissionModeWire[]>(
    () => currentCapabilities()?.permissionModes ?? [],
  );

  const selectedPermissionOption = createMemo<HarnessPermissionModeWire | null>(() => {
    const modeId = selectedPermissionMode();
    if (!modeId) return null;
    return availablePermissionModes().find((m) => m.id === modeId) ?? null;
  });

  createEffect(
    on(
      () => [props.open, selectedNodeId(), harnessId()] as const,
      ([open]) => {
        if (!open) {
          return;
        }
        untrack(() => {
          setModelTouched(false);
          setPermissionTouched(false);
          const caps = currentCapabilities();
          setSelectedModel(resolveInitialSessionModel(caps));
          setSelectedPermissionMode(
            resolveEffectivePermissionModeForHarness(configuredDefaultPermissionMode(), caps),
          );
        });
      },
    ),
  );

  const isNodeOnline = createMemo(() => selectedNode()?.connected === true);
  const isNodeWritable = createMemo(() => {
    const node = selectedNode();
    return Boolean(node && canWriteSessions(node.grantedScope));
  });

  createEffect(
    on(
      () => [props.open, selectedNodeId(), isNodeOnline(), isNodeWritable()] as const,
      ([open, nid, online, writable]) => {
        if (open && nid && online && writable) {
          props.onRefreshNodeHarnessConfigs?.(nid);
        }
      },
    ),
  );

  createEffect(
    on(
      () => [props.open, configuredDefaultPermissionMode(), currentCapabilities()] as const,
      ([open, configuredDefaultPerm, caps]) => {
        if (!open) {
          return;
        }
        untrack(() => {
          const models = caps?.models ?? [];
          const curModel = selectedModel();
          if (!modelTouched() || !curModel || !models.includes(curModel)) {
            setModelTouched(false);
            setSelectedModel(resolveInitialSessionModel(caps));
          }

          const modes = caps?.permissionModes ?? [];
          const curMode = selectedPermissionMode();
          if (!permissionTouched() || !curMode || !modes.some((m) => m.id === curMode)) {
            setPermissionTouched(false);
            setSelectedPermissionMode(
              resolveEffectivePermissionModeForHarness(configuredDefaultPerm, caps),
            );
          }
        });
      },
    ),
  );

  const handleSelectNode = (nextNodeId: string) => {
    const nextNode = nextNodeId ? props.nodesById[nextNodeId] : undefined;
    if (!nextNode || !canWriteSessions(nextNode.grantedScope)) {
      return;
    }
    const prevNodeId = selectedNodeId();
    if (nextNodeId === prevNodeId) {
      clearErrors();
      return;
    }
    const prevNode = prevNodeId ? props.nodesById[prevNodeId] : undefined;
    const prevKnownPaths = collectKnownWorkspacesForNode(
      prevNode?.sessions ?? [],
      prevNodeId ? (props.recentWorkspacesByNode?.[prevNodeId] ?? []) : [],
    );
    const nextKnownPaths = collectKnownWorkspacesForNode(
      nextNode.sessions ?? [],
      nextNodeId ? (props.recentWorkspacesByNode?.[nextNodeId] ?? []) : [],
    );
    const initCtx = initialContext();
    const nextPath = resolveWorkspacePathOnNodeSwitch({
      currentPath: workspacePath(),
      previousNodeKnownPaths: prevKnownPaths,
      previousNodeInitialPath: initCtx.nodeId === prevNodeId ? initCtx.path : null,
      nextNodeKnownPaths: nextKnownPaths,
    });
    setSelectedNodeId(nextNodeId);
    setWorkspacePath(nextPath);
    setDirBrowserOpen(false);
    clearErrors();
  };

  const handleSubmit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (props.busy) {
      return;
    }
    const node = selectedNode();
    if (!node || !canWriteSessions(node.grantedScope)) {
      setValidationError("当前所选环境节点无会话写入权限，无法创建会话");
      return;
    }
    if (!node.connected) {
      setValidationError("当前所选环境节点未在线，请先重连或前往环境设置");
      return;
    }
    if (!hasEnabledHarness()) {
      setValidationError("当前所选节点暂无已启用的 Harness 驱动，请先在 Harness 设置中启用");
      return;
    }
    const dir = workspacePath().trim();
    if (!dir) {
      setValidationError("请填写或浏览选择目标工作区路径");
      return;
    }
    clearErrors();
    const trimmedTitle = title().trim();
    const trimmedNewBranch = newBranch().trim();
    try {
      await props.onSubmit({
        nodeId: node.nodeId,
        workspacePath: dir,
        harnessId: harnessId(),
        title: trimmedTitle.length > 0 ? trimmedTitle : null,
        model: resolveSubmittedSessionModel({
          availableModels: availableModels(),
          defaultModel: currentCapabilities()?.defaultModel ?? null,
          selectedModel: selectedModel(),
          userModifiedModel: modelTouched(),
        }),
        permissionMode: resolveSubmittedSessionPermissionMode({
          availablePermissionModes: availablePermissionModes(),
          driverDefaultPermissionMode: currentCapabilities()?.defaultPermissionMode ?? null,
          configuredDefaultPermissionMode: configuredDefaultPermissionMode(),
          selectedPermissionMode: selectedPermissionMode(),
          userModifiedPermissionMode: permissionTouched(),
        }),
        useWorktree: useWorktree(),
        baseBranch: useWorktree() ? baseBranch() : null,
        newBranch: useWorktree() && trimmedNewBranch.length > 0 ? trimmedNewBranch : null,
      });
    } catch (err) {
      setValidationError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <>
      <Dialog
        open={props.open}
        onOpenChange={(nextOpen) => {
          if (!nextOpen && !props.busy && !dirBrowserOpen()) {
            props.onClose();
          }
        }}
      >
      <Dialog.Portal>
        <Dialog.Overlay class="aw-modal-overlay" />
        <div class="aw-modal-positioner">
          <Dialog.Content
            class="aw-modal-content"
            data-testid="modal-new-session"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name="folder-git-2" size={16} />
                <Dialog.Title class="aw-modal-title">新建项目会话</Dialog.Title>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="modal-new-session-close"
                aria-label="关闭新建会话弹窗"
                disabled={props.busy}
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <form onSubmit={(e) => void handleSubmit(e)}>
              <div class="aw-modal-body scroll-region">
                <div class="aw-modal-hint" data-testid="new-session-recovery">
                  若工具不支持恢复，临时会话只能在原上下文有效时续聊。空闲回收或进程退出后需新建，历史仍可查看。
                </div>
                <div class="aw-modal-field">
                  <label class="aw-modal-label" for="new-session-title-input">
                    会话标题（可选）
                  </label>
                  <input
                    id="new-session-title-input"
                    type="text"
                    class="aw-modal-input"
                    data-testid="new-session-title-input"
                    value={title()}
                    placeholder="例如：重构侧栏工作区树…"
                    disabled={props.busy}
                    onInput={(e) => setTitle(e.currentTarget.value)}
                  />
                </div>

                <div class="aw-modal-field">
                  <span class="aw-modal-label">选择运行环境节点</span>
                  <Show
                    when={writableNodes().length > 0}
                    fallback={
                      <div
                        class="aw-modal-alert is-danger"
                        data-testid="new-session-readonly-alert"
                      >
                        <div class="aw-modal-alert-main">
                          <Icon name="alert-triangle" size={14} />
                          <span>
                            当前暂无具备会话写入权限的环境节点，无法创建会话。
                          </span>
                        </div>
                      </div>
                    }
                  >
                    <div class="aw-modal-chips">
                      <For each={writableNodes()}>
                        {(node) => {
                          const isActive = () => selectedNodeId() === node.nodeId;
                          return (
                            <button
                              type="button"
                              class={isActive() ? "aw-modal-chip is-active" : "aw-modal-chip"}
                              data-testid={`new-session-node-${node.nodeId}`}
                              onClick={() => handleSelectNode(node.nodeId)}
                            >
                              <span
                                class={
                                  !node.connected
                                    ? "aw-status-dot is-offline"
                                    : node.kind === "remote"
                                      ? "aw-status-dot is-remote"
                                      : "aw-status-dot is-online"
                                }
                              />
                              <span class="aw-modal-chip-text">{node.label}</span>
                              <span class="aw-modal-hint">
                                {node.connected ? "在线" : "离线"}
                              </span>
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </Show>

                  <Show when={Boolean(selectedNode()) && !isNodeWritable()}>
                    <div
                      class="aw-modal-alert is-danger"
                      data-testid="new-session-readonly-alert"
                    >
                      <div class="aw-modal-alert-main">
                        <Icon name="alert-triangle" size={14} />
                        <span>
                          当前所选环境节点无会话写入权限，无法创建会话。
                        </span>
                      </div>
                    </div>
                  </Show>

                  <Show when={Boolean(selectedNode()) && isNodeWritable() && !isNodeOnline()}>
                    <div
                      class="aw-modal-alert is-danger"
                      data-testid="new-session-offline-alert"
                    >
                      <div class="aw-modal-alert-main">
                        <Icon name="wifi-off" size={14} />
                        <span>
                          当前所选环境节点未在线，禁止创建会话；请先重连或调整环境配置。
                        </span>
                      </div>
                      <button
                        type="button"
                        class="aw-modal-inline-action"
                        data-testid="new-session-open-env-settings"
                        onClick={() => {
                          const targetId = selectedNodeId();
                          props.onClose();
                          props.onOpenEnvironmentSettings(targetId);
                        }}
                      >
                        前往环境设置
                      </button>
                    </div>
                  </Show>
                </div>

                <div class="aw-modal-field">
                  <div class="aw-modal-label-row">
                    <label class="aw-modal-label" for="new-session-dir-input">
                      项目工作区路径
                    </label>
                    <span class="aw-modal-hint">支持浏览宿主机目录或手动输入（支持 ~/）</span>
                  </div>
                  <div class="aw-modal-input-row">
                    <input
                      id="new-session-dir-input"
                      type="text"
                      class="aw-modal-input is-mono"
                      data-testid="new-session-dir-input"
                      value={workspacePath()}
                      placeholder="输入目标宿主机目录，例如 ~/projects/Auriga"
                      disabled={props.busy}
                      onInput={(e) => {
                        setWorkspacePath(e.currentTarget.value);
                        clearErrors();
                      }}
                    />
                    <button
                      type="button"
                      class="aw-modal-btn aw-modal-browse-btn"
                      data-testid="new-session-browse-dir-btn"
                      disabled={
                        Boolean(props.busy) ||
                        !isNodeWritable() ||
                        !isNodeOnline() ||
                        !props.onListDirectories
                      }
                      onClick={() => setDirBrowserOpen(true)}
                    >
                      <Icon name="folder-open" size={13} />
                      <span>浏览文件夹</span>
                    </button>
                  </div>
                </div>

                <div class="aw-modal-switch-box">
                  <div class="aw-modal-switch-row">
                    <span class="aw-modal-label">启用独立 Git Worktree 隔离</span>
                    <Switch
                      class="aw-kobalte-switch"
                      checked={useWorktree()}
                      onChange={(checked) => {
                        setUseWorktree(checked);
                        clearErrors();
                      }}
                    >
                      <Switch.Input data-testid="new-session-worktree-input" />
                      <Switch.Control
                        class="aw-kobalte-switch-control"
                        data-testid="new-session-worktree-switch"
                      >
                        <Switch.Thumb class="aw-kobalte-switch-thumb" />
                      </Switch.Control>
                    </Switch>
                  </div>

                  <Show when={useWorktree()}>
                    <div class="aw-modal-grid-2">
                      <div class="aw-modal-field">
                        <span class="aw-modal-label">基线分支</span>
                        <Select<string>
                          multiple={false}
                          options={[...BASE_BRANCH_OPTIONS]}
                          value={baseBranch()}
                          onChange={(next) => {
                            if (next) {
                              setBaseBranch(next);
                              clearErrors();
                            }
                          }}
                          itemComponent={(itemProps) => (
                            <Select.Item
                              item={itemProps.item}
                              class="aw-scope-select-item"
                            >
                              <Select.ItemLabel
                                data-testid={`new-session-base-option-${itemProps.item.rawValue}`}
                              >
                                {itemProps.item.rawValue}
                              </Select.ItemLabel>
                              <Select.ItemIndicator>
                                <Icon name="check" size={12} />
                              </Select.ItemIndicator>
                            </Select.Item>
                          )}
                        >
                          <Select.Trigger
                            class="aw-scope-select-trigger"
                            data-testid="new-session-base-branch-trigger"
                            aria-label="选择基线分支"
                          >
                            <Select.Value<string>>
                              {(sel) => sel.selectedOption()}
                            </Select.Value>
                            <Select.Icon>
                              <Icon name="chevron-down" size={13} />
                            </Select.Icon>
                          </Select.Trigger>
                          <Select.Portal>
                            <Select.Content
                              class="aw-scope-select-content"
                              data-testid="new-session-base-branch-content"
                            >
                              <Select.Listbox class="aw-scope-select-listbox" />
                            </Select.Content>
                          </Select.Portal>
                        </Select>
                      </div>

                      <div class="aw-modal-field">
                        <label class="aw-modal-label" for="new-session-branch-input">
                          新分支名（可选）
                        </label>
                        <input
                          id="new-session-branch-input"
                          type="text"
                          class="aw-modal-input is-mono"
                          data-testid="new-session-branch-input"
                          value={newBranch()}
                          placeholder="feat/auto-worktree"
                          onInput={(e) => {
                            setNewBranch(e.currentTarget.value);
                            clearErrors();
                          }}
                        />
                      </div>
                    </div>
                  </Show>
                </div>

                <div class="aw-modal-field">
                  <span class="aw-modal-label">选择 Harness 驱动</span>
                  <Show
                    when={!allHarnessesDisabled()}
                    fallback={
                      <div
                        class="aw-modal-alert is-warn"
                        data-testid="new-session-no-harness-alert"
                      >
                        <div class="aw-modal-alert-main">
                          <Icon name="alert-triangle" size={14} />
                          <span>
                            当前所选节点已禁用全部 Harness 驱动，无法创建会话；请先前往 Harness 设置启用至少一个驱动。
                          </span>
                        </div>
                        <Show
                          when={
                            Boolean(props.onOpenHarnessSettings) &&
                            (!props.localNodeId || selectedNodeId() === props.localNodeId)
                          }
                        >
                          <button
                            type="button"
                            class="aw-modal-inline-action"
                            data-testid="new-session-open-harness-settings"
                            onClick={() => {
                              props.onClose();
                              props.onOpenHarnessSettings?.();
                            }}
                          >
                            前往 Harness 设置
                          </button>
                        </Show>
                      </div>
                    }
                  >
                    <div class="aw-modal-chips">
                      <For each={enabledHarnessOptions()}>
                        {(opt) => {
                          const isSelected = () => harnessId() === opt.harnessId;
                          return (
                            <button
                              type="button"
                              class={isSelected() ? "aw-modal-chip is-active" : "aw-modal-chip"}
                              data-testid={`new-session-harness-${opt.harnessId}`}
                              onClick={() => {
                                setHarnessId(opt.harnessId);
                                clearErrors();
                              }}
                            >
                              <DriverIcon providerId={opt.harnessId} size={13} />
                              <span>
                                {opt.displayName?.trim() || formatCanonicalHarnessName(opt.harnessId)}
                              </span>
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </Show>
                </div>

                <Show when={availableModels().length > 0}>
                  <div class="aw-modal-field" data-testid="new-session-model-field">
                    <span class="aw-modal-label">模型（可选）</span>
                    <Select<string>
                      multiple={false}
                      options={[...availableModels()]}
                      value={selectedModel()}
                      disabled={Boolean(props.busy)}
                      onChange={(next) => {
                        if (next !== null) {
                          setSelectedModel(next);
                          setModelTouched(true);
                          clearErrors();
                        }
                      }}
                      itemComponent={(itemProps) => (
                        <Select.Item item={itemProps.item} class="aw-scope-select-item">
                          <Select.ItemLabel
                            data-testid={`new-session-model-option-${itemProps.item.rawValue}`}
                          >
                            {itemProps.item.rawValue}
                          </Select.ItemLabel>
                          <Select.ItemIndicator>
                            <Icon name="check" size={12} />
                          </Select.ItemIndicator>
                        </Select.Item>
                      )}
                    >
                      <Select.Trigger
                        class="aw-scope-select-trigger"
                        data-testid="new-session-model-trigger"
                        aria-label="选择模型"
                      >
                        <Select.Value<string>>
                          {(sel) => sel.selectedOption() ?? availableModels()[0] ?? ""}
                        </Select.Value>
                        <Select.Icon>
                          <Icon name="chevron-down" size={13} />
                        </Select.Icon>
                      </Select.Trigger>
                      <Select.Portal>
                        <Select.Content
                          class="aw-scope-select-content"
                          data-testid="new-session-model-content"
                        >
                          <Select.Listbox class="aw-scope-select-listbox" />
                        </Select.Content>
                      </Select.Portal>
                    </Select>
                  </div>
                </Show>

                <Show when={availablePermissionModes().length > 0}>
                  <div class="aw-modal-field" data-testid="new-session-permission-field">
                    <span class="aw-modal-label">权限模式</span>
                    <Select<HarnessPermissionModeWire>
                      multiple={false}
                      options={[...availablePermissionModes()]}
                      optionValue="id"
                      optionTextValue="label"
                      value={selectedPermissionOption()}
                      disabled={Boolean(props.busy)}
                      onChange={(next) => {
                        if (next !== null) {
                          setSelectedPermissionMode(next.id);
                          setPermissionTouched(true);
                          clearErrors();
                        }
                      }}
                      itemComponent={(itemProps) => (
                        <Select.Item item={itemProps.item} class="aw-scope-select-item">
                          <Select.ItemLabel
                            data-testid={`new-session-permission-option-${itemProps.item.rawValue.id}`}
                          >
                            <span>{itemProps.item.rawValue.label}</span>
                            <Show when={itemProps.item.rawValue.dangerous}>
                              <span>（高危）</span>
                            </Show>
                          </Select.ItemLabel>
                          <Select.ItemIndicator>
                            <Icon name="check" size={12} />
                          </Select.ItemIndicator>
                        </Select.Item>
                      )}
                    >
                      <Select.Trigger
                        class="aw-scope-select-trigger"
                        data-testid="new-session-permission-trigger"
                        aria-label="选择权限模式"
                      >
                        <Select.Value<HarnessPermissionModeWire>>
                          {(sel) => sel.selectedOption()?.label ?? "请选择权限模式"}
                        </Select.Value>
                        <Select.Icon>
                          <Icon name="chevron-down" size={13} />
                        </Select.Icon>
                      </Select.Trigger>
                      <Select.Portal>
                        <Select.Content
                          class="aw-scope-select-content"
                          data-testid="new-session-permission-content"
                        >
                          <Select.Listbox class="aw-scope-select-listbox" />
                        </Select.Content>
                      </Select.Portal>
                    </Select>
                  </div>
                </Show>

                <Show when={activeError()}>
                  {(msg) => (
                    <div class="aw-modal-alert is-danger" data-testid="new-session-error">
                      <div class="aw-modal-alert-main">
                        <Icon name="alert-triangle" size={14} />
                        <span>{msg()}</span>
                      </div>
                    </div>
                  )}
                </Show>
              </div>

              <div class="aw-modal-footer">
                <button
                  type="button"
                  class="aw-modal-btn"
                  data-testid="new-session-cancel"
                  disabled={props.busy}
                  onClick={() => props.onClose()}
                >
                  取消
                </button>
                <button
                  type="submit"
                  class="aw-modal-btn is-primary"
                  data-testid="new-session-submit"
                  disabled={
                    props.busy ||
                    !isNodeWritable() ||
                    !isNodeOnline() ||
                    !hasEnabledHarness()
                  }
                >
                  <Icon
                    name={
                      !isNodeWritable()
                        ? "alert-triangle"
                        : isNodeOnline()
                          ? "plus"
                          : "wifi-off"
                    }
                    size={13}
                  />
                  <span>
                    {!isNodeWritable()
                      ? "无写入权限，无法创建"
                      : !isNodeOnline()
                        ? "节点离线，无法创建"
                        : !hasEnabledHarness()
                          ? "无可用驱动，无法创建"
                          : props.busy
                            ? "创建中…"
                            : "创建项目会话"}
                  </span>
                </button>
              </div>
            </form>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>

    <Show when={props.onListDirectories && selectedNode()}>
      {(node) => (
        <DirectoryBrowserModal
          open={props.open && dirBrowserOpen()}
          nodeLabel={node().label}
          nodeKind={node().kind}
          initialPath={workspacePath().trim() || null}
          onListDirectories={(targetPath) => {
            const listFn = props.onListDirectories;
            if (!listFn) {
              return Promise.reject(new Error("当前环境未装配目录浏览能力"));
            }
            return listFn(node().nodeId, targetPath);
          }}
          onCreateDirectory={
            props.onCreateDirectory
              ? (parentPath, name) => {
                  const createFn = props.onCreateDirectory;
                  if (!createFn) {
                    return Promise.reject(new Error("当前环境未装配目录创建能力"));
                  }
                  return createFn(node().nodeId, parentPath, name);
                }
              : undefined
          }
          onSelectDirectory={(pickedPath) => {
            setWorkspacePath(pickedPath);
            clearErrors();
          }}
          onClose={() => setDirBrowserOpen(false)}
        />
      )}
    </Show>
  </>
  );
}
