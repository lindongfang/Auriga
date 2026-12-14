/**
 * 全局 LIFO `Escape` 焦点栈控制器（纯 TypeScript，零 DOM 硬耦合）。
 *
 * 剥离优先级严格固定为：
 * 1. `floating_menu`（浮动下拉菜单 / 上下文菜单 / `@` 引用浮层）
 * 2. `modal_substate`（模态框内二级搜索 / 选行 / 二次确认弹窗）
 * 3. `modal`（顶层模态框 / 检查器抽屉 / 窄视口侧栏抽屉）
 * 4. `inline_edit`（行内编辑取消）
 * 若上述四层均无活跃项且当前焦点位于可编辑输入控件，则执行输入失焦；
 * 绝不以 `Escape` 误杀正在后台运行的 AI 会话回合。
 */

/** 焦点栈层级（按剥离优先级从高到低排列）。 */
export type EscapeTier =
  | "floating_menu"
  | "modal_substate"
  | "modal"
  | "inline_edit";

const TIER_PRIORITY: Readonly<Record<EscapeTier, number>> = {
  floating_menu: 1,
  modal_substate: 2,
  modal: 3,
  inline_edit: 4,
};

/** 显式返回此哨兵值时，表示当前拦截器本次不消费 `Escape`，继续向下层候选传递。 */
export const ESCAPE_PASS_THROUGH = Symbol("auriga.escape.pass_through");

/** 栈内单条可响应 `Escape` 的拦截器声明。 */
export interface EscapeEntry {
  readonly id: string;
  readonly tier: EscapeTier;
  /** 动态判断当前是否处于激活态；省略时默认视为激活。 */
  readonly isActive?: (() => boolean) | undefined;
  /**
   * 命中 `Escape` 时的处理回调。
   * 默认消费本次按键并阻止向下层传递（兼容 `() => setOpen(false)` 等返回 `false` 的简写）；
   * 仅当显式返回 `ESCAPE_PASS_THROUGH` 时才继续向下层候选传递。
   */
  readonly onEscape: () => typeof ESCAPE_PASS_THROUGH | unknown;
}

/** 键盘事件目标的最小抽象接口，便于在纯 Node 单测与浏览器中复用。 */
export interface EscapeEventTargetLike {
  readonly tagName?: string | undefined;
  readonly isContentEditable?: boolean | undefined;
  blur?: (() => void) | undefined;
}

/** 键盘事件对象的最小抽象接口（兼容原生 `KeyboardEvent` 与纯 Node 单测桩）。 */
export interface EscapeKeyboardEventLike {
  readonly key: string;
  readonly isComposing?: boolean | undefined;
  readonly defaultPrevented?: boolean | undefined;
  readonly target?: unknown;
  preventDefault?: (() => void) | undefined;
  stopPropagation?: (() => void) | undefined;
  stopImmediatePropagation?: (() => void) | undefined;
}

/** 单次 `Escape` 分发结果，便于单测断言与遥测记录。 */
export type EscapeDispatchResult =
  | {
      readonly handled: true;
      readonly kind: "entry";
      readonly entryId: string;
      readonly tier: EscapeTier;
    }
  | {
      readonly handled: true;
      readonly kind: "blur";
    }
  | {
      readonly handled: false;
      readonly kind: "none";
    };

/** 焦点栈公开快照项（仅调试/断言用途）。 */
export interface EscapeStackSnapshotItem {
  readonly id: string;
  readonly tier: EscapeTier;
  readonly order: number;
  readonly active: boolean;
}

/** 全局 LIFO `Escape` 焦点栈控制器接口。 */
export interface EscapeStackController {
  /** 注册或置顶刷新指定 `id` 的拦截器，返回幂等注销函数。 */
  push: (entry: EscapeEntry) => () => void;
  /** 移除指定 `id` 的拦截器。 */
  remove: (id: string) => void;
  /** 仅针对栈内活跃项执行一次剥离分发（不含输入框失焦兜底）。 */
  dispatch: () => EscapeDispatchResult;
  /** 按 LIFO 顺序关闭指定层级的所有活跃条目，返回实际关闭数量（用于与顶栏模态面板互斥）。 */
  dismissTier: (tier: EscapeTier) => number;
  /** 处理键盘事件：按四层优先级 + 同层 LIFO 剥离，栈空时仅令可编辑控件失焦。 */
  handleKeyDown: (event: EscapeKeyboardEventLike) => EscapeDispatchResult;
  /** 返回按剥离优先序排列的当前栈快照。 */
  snapshot: () => readonly EscapeStackSnapshotItem[];
  /** 清空全部已注册拦截器。 */
  clear: () => void;
}

interface InternalEntry extends EscapeEntry {
  readonly order: number;
}

function resolveBlurTarget(target: unknown): EscapeEventTargetLike | null {
  if (!target || typeof target !== "object") {
    return null;
  }
  const candidate = target as EscapeEventTargetLike;
  if (typeof candidate.blur !== "function") {
    return null;
  }
  const tag = (candidate.tagName ?? "").toUpperCase();
  if (tag === "INPUT" || tag === "TEXTAREA" || Boolean(candidate.isContentEditable)) {
    return candidate;
  }
  return null;
}

/** 创建一个独立的 LIFO `Escape` 焦点栈控制器实例。 */
export function createEscapeStack(): EscapeStackController {
  let seq = 0;
  const entries = new Map<string, InternalEntry>();

  const orderedEntries = (): InternalEntry[] =>
    [...entries.values()].sort((a, b) => {
      const tierDiff = TIER_PRIORITY[a.tier] - TIER_PRIORITY[b.tier];
      if (tierDiff !== 0) {
        return tierDiff;
      }
      // 同层级遵循后进先出（LIFO）
      return b.order - a.order;
    });

  const push = (entry: EscapeEntry): (() => void) => {
    seq += 1;
    const assignedOrder = seq;
    entries.set(entry.id, {
      ...entry,
      order: assignedOrder,
    });
    return () => {
      const current = entries.get(entry.id);
      // 仅移除同一注册代际的条目，防止旧组件延迟 cleanup 误删新注册项
      if (current && current.order === assignedOrder) {
        entries.delete(entry.id);
      }
    };
  };

  const remove = (id: string): void => {
    entries.delete(id);
  };

  const dispatch = (): EscapeDispatchResult => {
    for (const candidate of orderedEntries()) {
      const active = candidate.isActive ? candidate.isActive() : true;
      if (!active) {
        continue;
      }
      const outcome = candidate.onEscape();
      if (outcome === ESCAPE_PASS_THROUGH) {
        continue;
      }
      return {
        handled: true,
        kind: "entry",
        entryId: candidate.id,
        tier: candidate.tier,
      };
    }
    return { handled: false, kind: "none" };
  };

  const dismissTier = (tier: EscapeTier): number => {
    let dismissed = 0;
    const candidates = orderedEntries().filter((entry) => entry.tier === tier);
    for (const candidate of candidates) {
      const active = candidate.isActive ? candidate.isActive() : true;
      if (!active) {
        continue;
      }
      const outcome = candidate.onEscape();
      if (outcome !== ESCAPE_PASS_THROUGH) {
        dismissed += 1;
      }
    }
    return dismissed;
  };

  const handleKeyDown = (event: EscapeKeyboardEventLike): EscapeDispatchResult => {
    if (event.key !== "Escape" || event.isComposing) {
      return { handled: false, kind: "none" };
    }

    const result = dispatch();
    if (result.handled) {
      event.preventDefault?.();
      event.stopPropagation?.();
      event.stopImmediatePropagation?.();
      return result;
    }

    const blurTarget = resolveBlurTarget(event.target);
    if (blurTarget) {
      event.preventDefault?.();
      blurTarget.blur?.();
      return { handled: true, kind: "blur" };
    }

    return { handled: false, kind: "none" };
  };

  const snapshot = (): readonly EscapeStackSnapshotItem[] =>
    orderedEntries().map((item) => ({
      id: item.id,
      tier: item.tier,
      order: item.order,
      active: item.isActive ? item.isActive() : true,
    }));

  const clear = (): void => {
    entries.clear();
  };

  return {
    push,
    remove,
    dispatch,
    dismissTier,
    handleKeyDown,
    snapshot,
    clear,
  };
}
