import { shallowReactive } from "vue";
import type { Confirmation, Device, Gateway, Request } from "../shared/gateway";

export function gatewayState() {
  return shallowReactive({
    gateway: null as Gateway | null, devices: [] as Device[], pending: [] as Request[],
    confirm: null as Confirmation | null, seconds: 0, notice: "", result: "", busy: false,
    submitting: false, failed: false, polling: false,
  });
}
