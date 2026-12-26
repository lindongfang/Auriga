import type { draft } from "../models/draft";
import { prepareOptions, scopedOptions, type OptionScope, type OptionValues, type NativeOption } from "../shared/native-options";

// 只保存明确操作，绝不从当前值或默认值生成待发选项。选择时的声明与提交时各核对一次。
export function nativeSettings(state: ReturnType<typeof draft>) {
  const sources = new Map<OptionScope, readonly NativeOption[]>();
  function pick(scope: OptionScope, values: OptionValues) {
    if (state.locked) return;
    const entries = Object.entries(values);
    if (!entries.length) return clear(scope);
    const previous = scope === "session" ? state.sessionOptions : state.turnOptions;
    // 新选择才采用当前声明。修改另一项不能替旧选择确认已变化的声明。
    const keep = new Set(entries.filter(([key, value]) => Object.hasOwn(previous, key) && previous[key] === value)
      .map(([key]) => key));
    sources.set(scope, [
      ...(sources.get(scope) ?? []).filter(item => keep.has(item.key)),
      ...scopedOptions(state.row.options?.descriptors, scope)
        .filter(item => !keep.has(item.key) && Object.hasOwn(values, item.key)),
    ]);
    if (scope === "session") state.sessionOptions = values;
    else state.turnOptions = values;
  }
  function clear(scope: OptionScope) {
    sources.delete(scope);
    if (scope === "session") state.sessionOptions = {};
    else state.turnOptions = {};
  }
  function reset() {
    if (!sources.size) return;
    clear("session");
    clear("turn");
    state.notice = "会话已变化，请重新选择扩展选项。";
  }
  function prepare(scope: OptionScope) {
    const values = scope === "session" ? state.sessionOptions : state.turnOptions;
    const current = state.row.options?.descriptors ?? [];
    return prepareOptions(sources.get(scope) ?? current, scope, values, scope === "turn", current);
  }
  return { pick, clear, prepare, reset, get pending() { return !!sources.size; } };
}
