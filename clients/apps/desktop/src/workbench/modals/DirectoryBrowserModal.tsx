/**
 * 受控宿主机目录浏览弹窗（本机与远程节点统一使用 `host_list_directories`）：
 * - 支持盘符/根目录入口、用户主目录快捷按钮、返回上级与面包屑导航；
 * - 仅枚举直接子目录并展示 `.git` 仓库标记，绝不读取任何文件内容；
 * - 接入全局 LIFO `Escape` 焦点栈与防竞态请求序号丢弃。
 */

import type {
  HostCreateDirectoryResult,
  HostDirectoryEntryWire,
  HostListDirectoriesResult,
} from "@auriga/contract-client";
import { Dialog } from "@kobalte/core/dialog";
import { For, Show, createEffect, createMemo, createSignal, on, untrack } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  buildDirectoryBreadcrumbs,
  filterDirectoryEntries,
  normalizeCreateDirectoryErrorMessage,
  normalizeDirectoryErrorMessage,
  validateNewDirectoryName,
} from "./directory-browser-model.js";

export interface DirectoryBrowserModalProps {
  readonly open: boolean;
  readonly nodeLabel: string;
  readonly nodeKind: "local" | "remote";
  readonly initialPath?: string | null | undefined;
  readonly onListDirectories: (path: string | null) => Promise<HostListDirectoriesResult>;
  readonly onCreateDirectory?:
    | ((parentPath: string, name: string) => Promise<HostCreateDirectoryResult>)
    | undefined;
  readonly onSelectDirectory: (path: string) => void;
  readonly onClose: () => void;
}

export function DirectoryBrowserModal(props: DirectoryBrowserModalProps) {
  const [loading, setLoading] = createSignal(false);
  const [creating, setCreating] = createSignal(false);
  const [createOpen, setCreateOpen] = createSignal(false);
  const [newDirName, setNewDirName] = createSignal("");
  const [createError, setCreateError] = createSignal<string | null>(null);
  const [createdDir, setCreatedDir] = createSignal<HostCreateDirectoryResult | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [fallbackNotice, setFallbackNotice] = createSignal<string | null>(null);
  const [snapshot, setSnapshot] = createSignal<HostListDirectoriesResult | null>(null);
  const [filterText, setFilterText] = createSignal("");

  let requestSeq = 0;
  let createInputEl: HTMLInputElement | undefined;
  let newFolderBtnEl: HTMLButtonElement | undefined;

  const closeCreateBar = (restoreFocus = false) => {
    setCreateOpen(false);
    setCreateError(null);
    if (restoreFocus) {
      queueMicrotask(() => {
        newFolderBtnEl?.focus();
      });
    }
  };

  const resetCreateUi = () => {
    setCreateOpen(false);
    setNewDirName("");
    setCreateError(null);
    setCreatedDir(null);
  };

  useEscapeHandler(() =>
    props.open && createOpen()
      ? {
          id: "modal-directory-browser-create",
          tier: "modal_substate",
          onEscape: () => {
            if (!creating()) {
              closeCreateBar(true);
            }
          },
        }
      : null,
  );

  useEscapeHandler(() =>
    props.open
      ? {
          id: "modal-directory-browser",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  const loadPath = async (
    targetPath: string | null,
    allowInitialFallback = false,
    preserveCreateFeedback = false,
  ) => {
    const seq = ++requestSeq;
    setLoading(true);
    setErrorMsg(null);
    if (!preserveCreateFeedback) {
      setCreateOpen(false);
      setCreateError(null);
      setCreatedDir(null);
    }
    if (!allowInitialFallback) {
      setFallbackNotice(null);
    }
    try {
      const res = await props.onListDirectories(targetPath);
      if (seq !== requestSeq || !props.open) {
        return;
      }
      setSnapshot(res);
      setFilterText("");
    } catch (err) {
      if (seq !== requestSeq || !props.open) {
        return;
      }
      if (allowInitialFallback && targetPath && targetPath.trim().length > 0) {
        setFallbackNotice("原填写路径不可访问，已定位至宿主机默认目录");
        try {
          const fallbackRes = await props.onListDirectories(null);
          if (seq !== requestSeq || !props.open) {
            return;
          }
          setSnapshot(fallbackRes);
          setFilterText("");
          return;
        } catch (fallbackErr) {
          if (seq !== requestSeq || !props.open) {
            return;
          }
          setErrorMsg(normalizeDirectoryErrorMessage(fallbackErr));
          return;
        }
      }
      setErrorMsg(normalizeDirectoryErrorMessage(err));
    } finally {
      if (seq === requestSeq) {
        setLoading(false);
      }
    }
  };

  createEffect(
    on(
      () => [props.open, props.initialPath ?? null] as const,
      ([open, initialPath]) => {
        if (!open) {
          requestSeq += 1;
          setCreating(false);
          resetCreateUi();
          return;
        }
        untrack(() => {
          setSnapshot(null);
          setErrorMsg(null);
          setFallbackNotice(null);
          setFilterText("");
          setCreating(false);
          resetCreateUi();
          const trimmed = initialPath?.trim() || null;
          void loadPath(trimmed, trimmed !== null);
        });
      },
    ),
  );

  const handleOpenCreateBar = () => {
    if (!props.onCreateDirectory || loading() || creating() || !snapshot()?.currentPath) {
      return;
    }
    setCreateError(null);
    setCreatedDir(null);
    setNewDirName("");
    setCreateOpen(true);
    queueMicrotask(() => {
      createInputEl?.focus();
    });
  };

  const handleSubmitCreate = async (e?: SubmitEvent) => {
    e?.preventDefault();
    if (creating() || loading()) {
      return;
    }
    const createFn = props.onCreateDirectory;
    const parentPath = snapshot()?.currentPath;
    if (!createFn || !parentPath) {
      return;
    }
    const candidateName = newDirName();
    const validationErr = validateNewDirectoryName(candidateName);
    if (validationErr) {
      setCreateError(validationErr);
      return;
    }
    setCreating(true);
    setCreateError(null);
    try {
      const created = await createFn(parentPath, candidateName);
      if (!props.open || snapshot()?.currentPath !== parentPath) {
        return;
      }
      closeCreateBar(true);
      setNewDirName("");
      setCreatedDir(created);
      await loadPath(parentPath, false, true);
    } catch (err) {
      if (!props.open || snapshot()?.currentPath !== parentPath) {
        return;
      }
      setCreateError(normalizeCreateDirectoryErrorMessage(err));
    } finally {
      setCreating(false);
    }
  };

  const breadcrumbs = createMemo(() => {
    const current = snapshot()?.currentPath ?? "";
    return buildDirectoryBreadcrumbs(current);
  });

  const filteredEntries = createMemo<readonly HostDirectoryEntryWire[]>(() => {
    const entries = snapshot()?.entries ?? [];
    return filterDirectoryEntries(entries, filterText());
  });

  const handleConfirmCurrent = () => {
    const current = snapshot()?.currentPath;
    if (!current) {
      return;
    }
    props.onSelectDirectory(current);
    props.onClose();
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) {
          props.onClose();
        }
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay class="aw-modal-overlay aw-dir-browser-overlay" />
        <div class="aw-modal-positioner aw-dir-browser-positioner">
          <Dialog.Content
            class="aw-modal-content aw-dir-browser-content"
            data-testid="modal-directory-browser"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name="folder-open" size={16} />
                <Dialog.Title class="aw-modal-title">浏览宿主机目录</Dialog.Title>
                <span class="aw-modal-badge" data-testid="dir-browser-node-badge">
                  <Icon name={props.nodeKind === "remote" ? "server" : "laptop"} size={11} />
                  <span>{props.nodeLabel}</span>
                </span>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="dir-browser-close"
                aria-label="关闭目录浏览弹窗"
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <div class="aw-dir-browser-toolbar">
              <div class="aw-dir-browser-actions">
                <button
                  type="button"
                  class="aw-modal-chip"
                  data-testid="dir-browser-up-btn"
                  disabled={loading() || !snapshot()?.parentPath}
                  onClick={() => {
                    const parent = snapshot()?.parentPath;
                    if (parent) {
                      void loadPath(parent);
                    }
                  }}
                >
                  <Icon name="arrow-up" size={12} />
                  <span>上级目录</span>
                </button>

                <Show when={snapshot()?.homePath}>
                  {(home) => (
                    <button
                      type="button"
                      class={
                        snapshot()?.currentPath === home()
                          ? "aw-modal-chip is-active"
                          : "aw-modal-chip"
                      }
                      data-testid="dir-browser-home-btn"
                      disabled={loading()}
                      onClick={() => void loadPath(home())}
                    >
                      <Icon name="laptop" size={12} />
                      <span>主目录</span>
                    </button>
                  )}
                </Show>

                <For each={snapshot()?.roots ?? []}>
                  {(rootPath, idx) => (
                    <button
                      type="button"
                      class={
                        snapshot()?.currentPath === rootPath
                          ? "aw-modal-chip is-mono is-active"
                          : "aw-modal-chip is-mono"
                      }
                      data-testid={`dir-browser-root-${idx()}`}
                      disabled={loading()}
                      onClick={() => void loadPath(rootPath)}
                    >
                      <span>{rootPath}</span>
                    </button>
                  )}
                </For>

                <button
                  type="button"
                  class="aw-modal-chip"
                  data-testid="dir-browser-refresh-btn"
                  disabled={loading() || creating()}
                  aria-label="刷新当前目录"
                  onClick={() => void loadPath(snapshot()?.currentPath ?? null)}
                >
                  <Icon name="refresh-cw" size={12} spin={loading()} />
                  <span>刷新</span>
                </button>

                <Show when={props.onCreateDirectory}>
                  <button
                    ref={(el) => {
                      newFolderBtnEl = el;
                    }}
                    type="button"
                    class={createOpen() ? "aw-modal-chip is-active" : "aw-modal-chip"}
                    data-testid="dir-browser-new-folder-btn"
                    disabled={loading() || creating() || !snapshot()?.currentPath}
                    onClick={() => {
                      if (createOpen()) {
                        closeCreateBar(true);
                      } else {
                        handleOpenCreateBar();
                      }
                    }}
                  >
                    <Icon name="folder-plus" size={12} />
                    <span>新建文件夹</span>
                  </button>
                </Show>
              </div>

              <Show when={createOpen()}>
                <form
                  class="aw-dir-browser-create-bar"
                  data-testid="dir-browser-create-bar"
                  onSubmit={(e) => void handleSubmitCreate(e)}
                >
                  <div class="aw-dir-browser-create-row">
                    <input
                      ref={(el) => {
                        createInputEl = el;
                      }}
                      type="text"
                      class="aw-dir-browser-create-input"
                      data-testid="dir-browser-create-input"
                      value={newDirName()}
                      placeholder="输入新文件夹名称（仅创建单层目录）…"
                      disabled={creating()}
                      onInput={(e) => {
                        setNewDirName(e.currentTarget.value);
                        if (createError()) {
                          setCreateError(null);
                        }
                      }}
                    />
                    <button
                      type="submit"
                      class="aw-modal-btn is-primary aw-dir-browser-create-btn"
                      data-testid="dir-browser-create-submit"
                      disabled={creating() || loading()}
                    >
                      <span>{creating() ? "创建中…" : "创建"}</span>
                    </button>
                    <button
                      type="button"
                      class="aw-modal-btn aw-dir-browser-create-btn"
                      data-testid="dir-browser-create-cancel"
                      disabled={creating()}
                      onClick={() => {
                        closeCreateBar(true);
                      }}
                    >
                      <span>取消</span>
                    </button>
                  </div>
                  <Show when={createError()}>
                    {(msg) => (
                      <div
                        class="aw-modal-alert is-danger aw-dir-browser-create-error"
                        data-testid="dir-browser-create-error"
                      >
                        <div class="aw-modal-alert-main">
                          <Icon name="alert-triangle" size={13} />
                          <span>{msg()}</span>
                        </div>
                      </div>
                    )}
                  </Show>
                </form>
              </Show>

              <Show when={breadcrumbs().length > 0}>
                <nav
                  class="aw-dir-browser-breadcrumbs"
                  aria-label="目录面包屑导航"
                  data-testid="dir-browser-breadcrumbs"
                >
                  <For each={breadcrumbs()}>
                    {(seg, idx) => (
                      <>
                        <Show when={idx() > 0}>
                          <span class="aw-dir-browser-sep">/</span>
                        </Show>
                        <button
                          type="button"
                          class={
                            idx() === breadcrumbs().length - 1
                              ? "aw-dir-browser-crumb is-current"
                              : "aw-dir-browser-crumb"
                          }
                          data-testid={`dir-browser-crumb-${idx()}`}
                          disabled={loading()}
                          onClick={() => void loadPath(seg.path)}
                        >
                          {seg.label}
                        </button>
                      </>
                    )}
                  </For>
                </nav>
              </Show>

              <div class="aw-dir-browser-filter-wrap">
                <Icon name="search" size={13} />
                <input
                  type="text"
                  class="aw-dir-browser-filter-input"
                  data-testid="dir-browser-filter-input"
                  value={filterText()}
                  placeholder="筛选当前目录下的子文件夹…"
                  disabled={loading()}
                  onInput={(e) => setFilterText(e.currentTarget.value)}
                />
              </div>
            </div>

            <div class="aw-modal-body scroll-region aw-dir-browser-body">
              <Show when={createdDir()}>
                {(created) => (
                  <div
                    class="aw-dir-browser-create-success"
                    data-testid="dir-browser-create-success"
                  >
                    <div class="aw-dir-browser-create-success-main">
                      <Icon name="check" size={14} />
                      <span>已创建文件夹「{created().name}」</span>
                    </div>
                    <div class="aw-dir-browser-create-success-actions">
                      <button
                        type="button"
                        class="aw-modal-inline-action"
                        data-testid="dir-browser-enter-created"
                        disabled={loading() || creating()}
                        onClick={() => void loadPath(created().path)}
                      >
                        进入目录
                      </button>
                      <button
                        type="button"
                        class="aw-modal-inline-action"
                        data-testid="dir-browser-pick-created"
                        disabled={loading() || creating()}
                        onClick={() => {
                          props.onSelectDirectory(created().path);
                          props.onClose();
                        }}
                      >
                        直接选中
                      </button>
                    </div>
                  </div>
                )}
              </Show>

              <Show when={fallbackNotice()}>
                {(notice) => (
                  <div class="aw-modal-alert is-warn" data-testid="dir-browser-fallback-notice">
                    <div class="aw-modal-alert-main">
                      <Icon name="info" size={14} />
                      <span>{notice()}</span>
                    </div>
                  </div>
                )}
              </Show>

              <Show when={errorMsg()}>
                {(msg) => (
                  <div class="aw-modal-alert is-danger" data-testid="dir-browser-error">
                    <div class="aw-modal-alert-main">
                      <Icon name="alert-triangle" size={14} />
                      <span>{msg()}</span>
                    </div>
                    <button
                      type="button"
                      class="aw-modal-inline-action"
                      data-testid="dir-browser-retry-default"
                      onClick={() => void loadPath(null)}
                    >
                      回到默认目录
                    </button>
                  </div>
                )}
              </Show>

              <Show when={snapshot()?.truncated}>
                <div class="aw-modal-alert is-warn" data-testid="dir-browser-truncated">
                  <div class="aw-modal-alert-main">
                    <Icon name="info" size={14} />
                    <span>当前目录子文件夹数量较多，已按安全预算截断展示前批条目。</span>
                  </div>
                </div>
              </Show>

              <Show
                when={!loading() || snapshot() !== null}
                fallback={
                  <div class="aw-dir-browser-empty" data-testid="dir-browser-loading">
                    <Icon name="loader-2" size={16} spin />
                    <span>正在读取宿主机目录…</span>
                  </div>
                }
              >
                <Show
                  when={filteredEntries().length > 0}
                  fallback={
                    <div class="aw-dir-browser-empty" data-testid="dir-browser-empty">
                      <Icon name="folder" size={16} />
                      <span>
                        {filterText().trim()
                          ? "未找到匹配的子文件夹"
                          : "当前目录下没有可浏览的子文件夹"}
                      </span>
                    </div>
                  }
                >
                  <div class="aw-dir-browser-list" data-testid="dir-browser-list">
                    <For each={filteredEntries()}>
                      {(entry, idx) => (
                        <div class="aw-dir-browser-row" data-testid={`dir-browser-row-${idx()}`}>
                          <button
                            type="button"
                            class="aw-dir-browser-row-main"
                            data-testid={`dir-browser-enter-${idx()}`}
                            data-dir-name={entry.name}
                            disabled={loading()}
                            onClick={() => void loadPath(entry.path)}
                          >
                            <Icon
                              name={entry.isGitRepo ? "folder-git-2" : "folder"}
                              size={15}
                            />
                            <span class="aw-dir-browser-row-name">{entry.name}</span>
                            <Show when={entry.isGitRepo}>
                              <span
                                class="aw-dir-browser-git-badge"
                                data-testid={`dir-browser-git-badge-${idx()}`}
                              >
                                Git
                              </span>
                            </Show>
                            <Icon name="chevron-right" size={13} />
                          </button>
                          <button
                            type="button"
                            class="aw-modal-inline-action aw-dir-browser-pick-btn"
                            data-testid={`dir-browser-pick-${idx()}`}
                            disabled={loading()}
                            onClick={() => {
                              props.onSelectDirectory(entry.path);
                              props.onClose();
                            }}
                          >
                            选中
                          </button>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
              </Show>
            </div>

            <div class="aw-modal-footer aw-dir-browser-footer">
              <div
                class="aw-dir-browser-current-preview"
                data-testid="dir-browser-current-path"
                title={snapshot()?.currentPath ?? ""}
              >
                {snapshot()?.currentPath || "未加载目录"}
              </div>
              <div class="aw-dir-browser-footer-btns">
                <button
                  type="button"
                  class="aw-modal-btn"
                  data-testid="dir-browser-cancel"
                  onClick={() => props.onClose()}
                >
                  取消
                </button>
                <button
                  type="button"
                  class="aw-modal-btn is-primary"
                  data-testid="dir-browser-confirm"
                  disabled={loading() || !snapshot()?.currentPath}
                  onClick={handleConfirmCurrent}
                >
                  <Icon name="check" size={13} />
                  <span>选择当前目录</span>
                </button>
              </div>
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
