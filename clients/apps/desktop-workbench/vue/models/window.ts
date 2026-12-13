import { shallowReactive } from "vue";

export function windowState() {
  return shallowReactive({
    guard: "", closing: false, closeError: "", listenerFailed: false,
    connecting: false, connectError: "",
  });
}
