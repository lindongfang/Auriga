/**
 * 壳层响应式布局上下文：向左侧栏等子插槽共享视口断点与外置 Activity Bar 挂载状态。
 */

import { createContext, useContext } from "solid-js";

export interface ShellLayoutContextValue {
  readonly isNarrow: () => boolean;
  readonly hasExternalActivityBar: () => boolean;
}

const DEFAULT_SHELL_LAYOUT: ShellLayoutContextValue = {
  isNarrow: () => false,
  hasExternalActivityBar: () => false,
};

export const ShellLayoutContext = createContext<ShellLayoutContextValue>(DEFAULT_SHELL_LAYOUT);

/** 读取壳层当前视口与活动栏挂载态（未包裹于 `WorkbenchShell` 时返回默认值）。 */
export function useShellLayout(): ShellLayoutContextValue {
  return useContext(ShellLayoutContext);
}
