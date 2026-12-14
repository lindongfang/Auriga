import { ContractCommandError } from "@auriga/contract-client";
import { createStore } from "solid-js/store";

export function recoveryNotice(supported: boolean | undefined): string {
  return supported === true
    ? "工具声明支持原生恢复"
    : "恢复能力未知。若仅支持临时会话，回收或退出后需新建。";
}

const uncertain = "发送结果尚未确认，请先核对历史再决定是否重试。";

export function promptFailure(error: unknown): string {
  if (!(error instanceof ContractCommandError) || !error.publicMessage) return uncertain;
  return error.category === "internal_unavailable"
    ? error.publicMessage + " 若发送结果不明，请先核对历史再决定是否重试。"
    : error.publicMessage;
}

interface PromptState {
  pending: number;
  error: string | null;
}

export function createPromptFeedback(
  draftAt: (key: string) => object | undefined,
  consume: (key: string) => void,
) {
  const [state, setState] = createStore<Record<string, PromptState | undefined>>({});
  let sequence = 0;

  function begin(key: string, fromComposer: boolean) {
    if (state[key]?.pending) return;
    const draft = draftAt(key);
    const pending = ++sequence;
    setState(key, { pending, error: null });
    return (error?: string) => {
      if (state[key]?.pending !== pending) return;
      if (!error && fromComposer && draft && draftAt(key) === draft) consume(key);
      setState(key, error ? { pending: 0, error } : undefined);
    };
  }

  function disconnect(nodeId: string, clear = false) {
    for (const key of Object.keys(state)) {
      if (!key.startsWith(nodeId + "::")) continue;
      if (clear) setState(key, undefined);
      else if (state[key]?.pending) setState(key, { pending: 0, error: uncertain });
    }
  }

  return { state, begin, disconnect, clear: (key: string) => setState(key, undefined) };
}
