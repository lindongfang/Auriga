/**
 * SolidJS `EscapeStack` 上下文与声明式挂接钩子，供工作台及后续 F-03..F-07 浮层/弹窗复用。
 */

import {
  createContext,
  createEffect,
  onCleanup,
  untrack,
  useContext,
  type JSX,
} from "solid-js";
import {
  createEscapeStack,
  type EscapeEntry,
  type EscapeStackController,
} from "./escape-stack.js";

const EscapeStackContext = createContext<EscapeStackController | null>(null);

export interface EscapeStackProviderProps {
  readonly stack?: EscapeStackController | undefined;
  readonly children: JSX.Element;
}

/** 在工作台壳层根节点注入全局 `Escape` 焦点栈上下文。 */
export function EscapeStackProvider(props: EscapeStackProviderProps) {
  const controller = untrack(() => props.stack) ?? createEscapeStack();
  return (
    <EscapeStackContext.Provider value={controller}>
      {props.children}
    </EscapeStackContext.Provider>
  );
}

/** 读取当前上下文中的 `EscapeStackController`；若未挂载 Provider 则返回 `null`。 */
export function useOptionalEscapeStack(): EscapeStackController | null {
  return useContext(EscapeStackContext);
}

/** 读取必须存在的 `EscapeStackController`，未挂载 Provider 时抛出明确错误。 */
export function useEscapeStack(): EscapeStackController {
  const ctx = useContext(EscapeStackContext);
  if (!ctx) {
    throw new Error("useEscapeStack() 必须在 <EscapeStackProvider> 作用域内调用");
  }
  return ctx;
}

/**
 * 声明式向全局焦点栈注册一条 `Escape` 拦截项：
 * 当 `entryAccessor()` 返回非空对象时自动入栈，返回 `null` 或组件卸载时自动出栈。
 */
export function useEscapeHandler(entryAccessor: () => EscapeEntry | null): void {
  const stack = useOptionalEscapeStack();
  createEffect(() => {
    if (!stack) {
      return;
    }
    const entry = entryAccessor();
    if (!entry) {
      return;
    }
    const unregister = stack.push(entry);
    onCleanup(() => {
      unregister();
    });
  });
}
