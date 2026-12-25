import { computed, onScopeDispose, ref, watch, type Ref } from "vue";
import type { Message, Timeline } from "../../models";
import {
  computeStepDurations, formatStepDuration, sumStepDurations, syncLiveStepTimings, type StepTimingRecord,
} from "../../shared/timing";

/** 主、子阅读器分别观察自己的窗口，同一索引换代也要清空旧时刻。 */
export function useStepDurations(rows: Readonly<Ref<readonly Message[]>>, index: () => Timeline["index"]) {
  const records = new Map<string, StepTimingRecord>();
  const now = ref(Date.now());
  let source = index();
  let generation = source.generation;
  let timer: ReturnType<typeof setInterval> | undefined;
  function stop() {
    if (timer !== undefined) clearInterval(timer);
    timer = undefined;
  }
  watch(rows, items => {
    const current = index();
    if (current !== source || generation !== current.generation) {
      records.clear();
      source = current;
      generation = source.generation;
    }
    now.value = Date.now();
    if (syncLiveStepTimings(items, records, now.value)) {
      timer ??= setInterval(() => { now.value = Date.now(); }, 100);
    } else stop();
  }, { immediate: true });
  onScopeDispose(() => {
    stop();
    records.clear();
  });
  const durations = computed(() => computeStepDurations(rows.value, records, now.value));
  return {
    itemDuration: (key: string) => formatStepDuration(durations.value.get(key)?.ms),
    groupDuration: (keys: readonly string[]) => formatStepDuration(sumStepDurations(keys, durations.value)?.ms),
  };
}
