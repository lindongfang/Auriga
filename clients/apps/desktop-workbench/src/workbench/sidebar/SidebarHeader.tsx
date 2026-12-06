/**
 * 左侧栏顶部筛选头：
 * - 基于 `@kobalte/core/select` 的环境节点范围选择器（严禁原生 `<select>`）；
 * - 可展开本地过滤框（支持局部 Escape 与全局 `inline_edit` 焦点栈收起）；
 * - 一键折叠/展开全部目录与顶部「新建」按钮；
 * - 五胶囊状态筛选栏（全部 / 待介入 / 运行 / 已完成 / 已归档）。
 */

import { Select } from "@kobalte/core/select";
import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler, useOptionalEscapeStack } from "../layout/escape-context.js";
import { ESCAPE_PASS_THROUGH } from "../layout/escape-stack.js";
import type {
  SidebarNodeScope,
  SidebarStatusFilter,
  WorkbenchNodeEntry,
} from "../workbench-store.js";
import type { SidebarStatusCounts } from "./sidebar-model.js";

interface NodeScopeOption {
  readonly value: SidebarNodeScope;
  readonly label: string;
  readonly statusKind: "all" | "local_online" | "remote_online" | "offline" | "empty";
  readonly badgeText: string;
}

export interface SidebarHeaderProps {
  readonly nodeOrder: readonly string[];
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly nodeScope: SidebarNodeScope;
  readonly statusFilter: SidebarStatusFilter;
  readonly searchQuery: string;
  readonly counts: SidebarStatusCounts;
  readonly allDirectoriesCollapsed: boolean;
  readonly canCreateSession: boolean;
  readonly onSelectNodeScope: (scope: SidebarNodeScope) => void;
  readonly onSelectStatusFilter: (filter: SidebarStatusFilter) => void;
  readonly onSearchQueryChange: (query: string) => void;
  readonly onToggleCollapseAllDirectories: () => void;
  readonly onRequestNewSession: () => void;
}

export function SidebarHeader(props: SidebarHeaderProps) {
  const [searchExpanded, setSearchExpanded] = createSignal(false);
  let searchInputRef: HTMLInputElement | undefined;
  const escapeStack = useOptionalEscapeStack();

  const isSearchVisible = createMemo(
    () => searchExpanded() || props.searchQuery.trim().length > 0,
  );

  // 注册为 modal_substate（高于窄视口左栏抽屉的 modal 优先级 3）：
  // 存在业务弹窗时放行，无业务弹窗（含窄视口抽屉内）时优先收起过滤框而不误关整张抽屉
  useEscapeHandler(() =>
    isSearchVisible()
      ? {
          id: "sidebar-local-filter",
          tier: "modal_substate",
          onEscape: () => {
            const hasBusinessModal =
              escapeStack
                ?.snapshot()
                .some(
                  (entry) =>
                    entry.active &&
                    entry.tier === "modal" &&
                    entry.id !== "workbench-shell:mobile-sidebar",
                ) ?? false;
            if (hasBusinessModal) {
              return ESCAPE_PASS_THROUGH;
            }
            props.onSearchQueryChange("");
            setSearchExpanded(false);
            return undefined;
          },
        }
      : null,
  );

  createEffect(() => {
    if (searchExpanded() && searchInputRef) {
      queueMicrotask(() => {
        searchInputRef?.focus();
      });
    }
  });

  const orderedNodes = createMemo(() => {
    const out: WorkbenchNodeEntry[] = [];
    for (const nid of props.nodeOrder) {
      const entry = props.nodesById[nid];
      if (entry) {
        out.push(entry);
      }
    }
    return out;
  });

  const scopeOptions = createMemo<NodeScopeOption[]>(() => {
    const list = orderedNodes();
    const onlineCount = list.filter((n) => n.connected).length;
    const offlineCount = list.length - onlineCount;
    const allLabel =
      list.length === 0
        ? "未连接环境节点"
        : offlineCount > 0
          ? `全部环境 (${onlineCount} 在线 · ${offlineCount} 异常)`
          : `全部环境 (${onlineCount} 在线)`;

    const options: NodeScopeOption[] = [
      {
        value: "all",
        label: allLabel,
        statusKind:
          list.length === 0 ? "empty" : offlineCount > 0 && onlineCount === 0 ? "offline" : "all",
        badgeText: `${list.length} 台`,
      },
    ];

    for (const node of list) {
      options.push({
        value: node.nodeId,
        label: node.label,
        statusKind: !node.connected
          ? "offline"
          : node.kind === "remote"
            ? "remote_online"
            : "local_online",
        badgeText: node.connected ? (node.kind === "remote" ? "远程" : "本机") : "断连",
      });
    }
    return options;
  });

  const selectedScopeOption = createMemo<NodeScopeOption>(
    () =>
      scopeOptions().find((opt) => opt.value === props.nodeScope) ??
      scopeOptions()[0]!,
  );

  const filterTabs = createMemo(() => [
    {
      id: "all" as const,
      label: `全部 ${props.counts.all}`,
      dotClass: "",
    },
    {
      id: "blocked" as const,
      label: `待介入 ${props.counts.blocked}`,
      dotClass: props.counts.approval > 0 ? "is-approval" : "is-question",
    },
    {
      id: "running" as const,
      label: `运行 ${props.counts.running}`,
      dotClass: "is-running",
    },
    {
      id: "done" as const,
      label: `已完成 ${props.counts.done}`,
      dotClass: "is-done",
    },
    {
      id: "archived" as const,
      label: props.counts.archived > 0 ? `已归档 ${props.counts.archived}` : "已归档",
      dotClass: "",
    },
  ]);

  const dotClassForOption = (kind: NodeScopeOption["statusKind"]): string => {
    switch (kind) {
      case "local_online":
      case "all":
        return "aw-status-dot is-online";
      case "remote_online":
        return "aw-status-dot is-remote";
      case "offline":
        return "aw-status-dot is-offline";
      case "empty":
        return "aw-status-dot is-muted";
    }
  };

  return (
    <div class="aw-sidebar-header">
      <div class="aw-sidebar-toolbar">
        <div class="aw-scope-select-wrap">
          <Select<NodeScopeOption>
            multiple={false}
            options={scopeOptions()}
            optionValue="value"
            optionTextValue="label"
            value={selectedScopeOption()}
            onChange={(next) => {
              if (next) {
                props.onSelectNodeScope(next.value);
              }
            }}
            itemComponent={(itemProps) => (
              <Select.Item
                item={itemProps.item}
                class="aw-scope-select-item"
              >
                <span
                  class="aw-scope-item-main"
                  data-testid={`sidebar-scope-option-${itemProps.item.rawValue.value}`}
                >
                  <span class={dotClassForOption(itemProps.item.rawValue.statusKind)} />
                  <Select.ItemLabel class="aw-scope-item-label">
                    {itemProps.item.rawValue.label}
                  </Select.ItemLabel>
                </span>
                <span class="aw-scope-item-meta">
                  <span>{itemProps.item.rawValue.badgeText}</span>
                  <Select.ItemIndicator>
                    <Icon name="check" size={12} />
                  </Select.ItemIndicator>
                </span>
              </Select.Item>
            )}
          >
            <Select.Trigger
              class="aw-scope-select-trigger"
              data-testid="sidebar-node-scope-trigger"
              aria-label="选择环境节点范围"
            >
              <span class="aw-scope-select-value">
                <span class={dotClassForOption(selectedScopeOption().statusKind)} />
                <Select.Value<NodeScopeOption>>
                  {(sel) => sel.selectedOption()?.label ?? ""}
                </Select.Value>
              </span>
              <Select.Icon>
                <Icon name="chevron-down" size={13} />
              </Select.Icon>
            </Select.Trigger>
            <Select.Portal>
              <Select.Content
                class="aw-scope-select-content"
                data-testid="sidebar-node-scope-content"
              >
                <Select.Listbox class="aw-scope-select-listbox" />
              </Select.Content>
            </Select.Portal>
          </Select>
        </div>

        <button
          type="button"
          class={isSearchVisible() ? "aw-sidebar-icon-btn is-active" : "aw-sidebar-icon-btn"}
          data-testid="sidebar-toggle-search"
          title="本地过滤会话"
          aria-label="本地过滤会话"
          aria-pressed={isSearchVisible()}
          onClick={() => {
            if (isSearchVisible()) {
              props.onSearchQueryChange("");
              setSearchExpanded(false);
            } else {
              setSearchExpanded(true);
            }
          }}
        >
          <Icon name="search" size={14} />
        </button>

        <button
          type="button"
          class="aw-sidebar-icon-btn"
          data-testid="sidebar-toggle-collapse-all"
          title={props.allDirectoriesCollapsed ? "一键展开全部目录" : "一键折叠全部目录"}
          aria-label={props.allDirectoriesCollapsed ? "一键展开全部目录" : "一键折叠全部目录"}
          onClick={() => props.onToggleCollapseAllDirectories()}
        >
          <Icon
            name={props.allDirectoriesCollapsed ? "chevrons-up-down" : "chevrons-down-up"}
            size={14}
          />
        </button>

        <button
          type="button"
          class="aw-sidebar-new-btn"
          data-testid="sidebar-header-new-session"
          disabled={!props.canCreateSession}
          title={props.canCreateSession ? "新建项目会话" : "当前权限仅只读"}
          onClick={() => props.onRequestNewSession()}
        >
          <Icon name="plus" size={13} />
          <span>新建</span>
        </button>
      </div>

      <Show when={isSearchVisible()}>
        <div class="aw-sidebar-search-wrap" data-testid="sidebar-search-wrap">
          <span class="aw-sidebar-search-icon">
            <Icon name="filter" size={13} />
          </span>
          <input
            ref={(el) => {
              searchInputRef = el;
            }}
            type="text"
            class="aw-sidebar-search-input"
            data-testid="sidebar-search-input"
            placeholder="过滤会话、项目目录或分支…"
            value={props.searchQuery}
            onInput={(e) => props.onSearchQueryChange(e.currentTarget.value)}
          />
          <button
            type="button"
            class="aw-sidebar-search-clear"
            data-testid="sidebar-clear-search"
            title="清空并关闭过滤"
            aria-label="清空并关闭过滤"
            onClick={() => {
              props.onSearchQueryChange("");
              setSearchExpanded(false);
            }}
          >
            <Icon name="x" size={12} />
          </button>
        </div>
      </Show>

      <div
        class="aw-sidebar-filters scroll-region"
        role="tablist"
        aria-label="会话状态筛选"
        data-testid="sidebar-status-filters"
      >
        <For each={filterTabs()}>
          {(tab) => {
            const isActive = () => props.statusFilter === tab.id;
            return (
              <button
                type="button"
                role="tab"
                aria-selected={isActive()}
                class={isActive() ? "aw-filter-pill is-active" : "aw-filter-pill"}
                data-testid={`sidebar-filter-${tab.id}`}
                onClick={() => props.onSelectStatusFilter(tab.id)}
              >
                <Show when={tab.dotClass}>
                  {(dot) => <span class={`aw-status-dot ${dot()}`} />}
                </Show>
                <span>{tab.label}</span>
              </button>
            );
          }}
        </For>
      </div>
    </div>
  );
}
