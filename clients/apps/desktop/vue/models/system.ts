import { shallowReactive } from "vue";

export function operationState<S, C, D, B>() {
  return shallowReactive({
    tab: "通用", busy: false, notice: "", confirmation: false,
    stats: null as S | null, compacted: null as C | null,
    report: null as D | null, backup: null as B | null,
  });
}
