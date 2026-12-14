/**
 * 左侧栏顶部筛选头：
 * - 基于 `@kobalte/core/select` 的环境节点范围选择器（严禁原生 `<select>`）；
 * - 一键折叠/展开全部目录或状态分组与顶部「新建」按钮；
 * - 窄视口（`<768px`）下整合进左栏抽屉的三视图模式切换条；
 * - 单行 4 项活跃状态筛选栏（全部 / 待介入 / 运行 / 已完成），归档箱模式隐藏并展示标题提示。
 */

import { Select } from "@kobalte/core/select";
import { For, Show, createMemo } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import type {
  ActiveSidebarStatusFilter,
  SidebarNodeScope,
  SidebarStatusFilter,
  WorkbenchNodeEntry,
} from "../workbench-store.js";
import type { SidebarStatusCounts, SidebarViewMode } from "./sidebar-model.js";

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
  readonly viewMode?: SidebarViewMode | undefined;
  readonly showInlineModeSwitcher?: boolean | undefined;
  readonly counts: SidebarStatusCounts;
  readonly allDirectoriesCollapsed: boolean;
  readonly canCreateSession: boolean;
  readonly onSelectNodeScope: (scope: SidebarNodeScope) => void;
  readonly onSelectStatusFilter: (filter: ActiveSidebarStatusFilter) => void;
  readonly onSelectViewMode?: ((mode: SidebarViewMode) => void) | undefined;
  readonly onToggleCollapseAllDirectories: () => void;
  readonly onRequestNewSession: () => void;
}

export function SidebarHeader(props: SidebarHeaderProps) {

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

  const activeViewMode = createMemo<SidebarViewMode>(() => props.viewMode ?? "hierarchy");
  const isArchivedMode = createMemo(
    () => activeViewMode() === "archived" || props.statusFilter === "archived",
  );
  const collapseActionLabel = createMemo(() => {
    if (activeViewMode() === "priority") {
      return props.allDirectoriesCollapsed ? "一键展开状态分组" : "一键折叠状态分组";
    }
    return props.allDirectoriesCollapsed ? "一键展开全部目录" : "一键折叠全部目录";
  });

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
          class="aw-sidebar-icon-btn"
          data-testid="sidebar-toggle-collapse-all"
          title={collapseActionLabel()}
          aria-label={collapseActionLabel()}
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

      <Show when={props.showInlineModeSwitcher && props.onSelectViewMode}>
        {(selectMode) => (
          <div
            class="aw-inline-mode-switcher"
            role="group"
            aria-label="侧栏视图模式"
            data-testid="sidebar-inline-mode-switcher"
          >
            <button
              type="button"
              class={
                activeViewMode() === "hierarchy"
                  ? "aw-inline-mode-btn is-active"
                  : "aw-inline-mode-btn"
              }
              data-testid="activity-bar-mode-hierarchy"
              aria-pressed={activeViewMode() === "hierarchy"}
              onClick={() => selectMode()("hierarchy")}
            >
              <Icon name="folder-tree" size={13} />
              <span>层级</span>
            </button>
            <button
              type="button"
              class={
                activeViewMode() === "priority"
                  ? "aw-inline-mode-btn is-active"
                  : "aw-inline-mode-btn"
              }
              data-testid="activity-bar-mode-priority"
              aria-pressed={activeViewMode() === "priority"}
              onClick={() => selectMode()("priority")}
            >
              <Icon name="activity" size={13} />
              <span>状态</span>
              <Show when={props.counts.blocked > 0}>
                <span
                  class="aw-inline-mode-badge"
                  data-testid="activity-bar-attention-badge"
                >
                  {props.counts.blocked > 99 ? "99+" : props.counts.blocked}
                </span>
              </Show>
            </button>
            <button
              type="button"
              class={
                activeViewMode() === "archived"
                  ? "aw-inline-mode-btn is-active"
                  : "aw-inline-mode-btn"
              }
              data-testid="activity-bar-mode-archived"
              aria-pressed={activeViewMode() === "archived"}
              onClick={() => selectMode()("archived")}
            >
              <Icon name="archive" size={13} />
              <span>归档</span>
            </button>
          </div>
        )}
      </Show>

      <Show
        when={!isArchivedMode()}
        fallback={
          <div class="aw-sidebar-archived-bar" data-testid="sidebar-archived-header">
            <span class="aw-sidebar-archived-title">
              <Icon name="archive" size={13} />
              <span>已归档会话</span>
            </span>
            <span class="aw-sidebar-archived-count" data-testid="sidebar-archived-count">
              {props.counts.archived}
            </span>
          </div>
        }
      >
        <div
          class="aw-sidebar-filters"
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
      </Show>
    </div>
  );
}
