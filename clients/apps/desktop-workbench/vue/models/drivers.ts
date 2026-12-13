import { shallowReactive } from "vue";

export function driverState<T>() {
  return shallowReactive({ list: null as T | null, busy: false, notice: "", removing: "", result: "" });
}
