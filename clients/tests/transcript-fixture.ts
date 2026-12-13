import type { HistoryDetailParams, TimelineHistoryItem, TimelineGenerationToken } from "@auriga/contract-client";
import type { MockHostTestHandle } from "../apps/desktop-workbench/src/workbench/mock-transport.js";

export type Scope = "main" | "child";

export function original(scope: Scope) {
  const bytes = new Uint8Array(2 * 1024 * 1024).fill(scope === "main" ? 65 : 66);
  bytes.set(new TextEncoder().encode("海"), 65535);
  bytes.set(new TextEncoder().encode("middle-" + scope), 1024 * 1024);
  return new TextDecoder().decode(bytes);
}

// 同一个受控宿主经页面与 Vitest 两条真实帧通道复用。正文只在宿主闭包内保留。
export function install(host?: MockHostTestHandle) {
  const driver = host ?? window.__aurigaMockHost!;
  const encoder = new TextEncoder();
  const originals = new Map<string, Uint8Array>();
  const items: TimelineHistoryItem[] = [];
  const pending: Array<(error: boolean) => void> = [];
  const delivered: string[] = [];
  const calls: Array<HistoryDetailParams & { size: number; next: number | null }> = [];
  let pause = false;
  const info = (scope: Scope) => ({
    anchor: scope === "main" ? 201 : 202, subagentSessionId: scope === "main" ? null : "sub-sec-1",
  });
  const versions = {main: "201-201-0",child:"202-202-0"};
  for (const scope of ["main","child"] as const) {
    const {anchor, subagentSessionId} = info(scope);
    const bytes = new Uint8Array(2097152).fill(scope === "main" ? 65 : 66);
    bytes.set(encoder.encode("海"), 65535);
    bytes.set(encoder.encode("middle-" + scope), 1048576);
    originals.set(versions[scope], bytes);
    for (const short of [false,true]) {
      const seq = anchor + (short ? 2 : 0);
      items.push({
        stamp: { generation: "gen-alpha-1" as TimelineGenerationToken, eventSeq: seq, anchorSeq: seq },
        itemKey: (short ? "short-" : "long-") + scope, turnIndex: 3,
        kind: "assistant_message", isComplete: short, mergeMode: "replace", subagentSessionId,
        text: short ? "short" : new TextDecoder().decode(bytes.slice(0,4096)),
        details: short ? [] : [{field:"message", revision:versions[scope],status:"available",rawBytes:bytes.length}],
      });
    }
  }
  driver.setHistoryFixture({
    items,boundary:204,
    delivered(fail) { delivered.push(fail ? 'error' : 'success'); },
    async read(params) {
      const bytes = originals.get(params.revision);
      if (!bytes) throw Error("unknown revision");
      const part = bytes.subarray(params.offset, params.offset + 65536);
      const end = params.offset + part.length;
      const next = end < bytes.length ? end : null;
      calls.push({...params,size:part.length,next});
      if (pause) {
        pause = false;
        const fail = await new Promise<boolean>(resolve => pending.push(resolve));
        if (fail) throw Error("fixture");
      }
      let text = "";
      for (let i = 0; i < part.length; i += 4096) text += String.fromCharCode(...part.subarray(i,i+4096));
      return { dataBase64:btoa(text), status:"complete", ...(next === null ? {} : { nextOffset:next }) };
    },
  });
  const controls = {
    hold() { pause = true; },
    resumeLatest() { pending.pop()!(false); },
    release(fail: boolean) {
      const cb = pending.shift();
      if (!cb) throw Error("no pending delivery");
      cb(fail);
    },
    stats() { return { calls, delivered, pending:pending.length }; },
    emit(scope: Scope, index: number, mode: "append" | "replace" | "short" = "append") {
      const { anchor, subagentSessionId } = info(scope);
      const short = mode === "short";
      const textDelta = mode === "replace" ? "replacement" : "-" + scope + "-part-" + index;
      const seq = driver.emitHistoryDelta({
        itemKey:(short ? "short-" : "long-") + scope, kind:"assistant_message", turnIndex:3,
        isComplete: mode !== "append", textDelta, subagentSessionId,
      }, mode === "replace" ? "replace" : "append", anchor + (short ? 2 : 0));
      if (short) return "";
      const old = originals.get(versions[scope])!;
      const addition = encoder.encode(textDelta);
      const combined = new Uint8Array(old.length + addition.length);
      combined.set(old);
      combined.set(addition, old.length);
      versions[scope] = [anchor,seq,0].join("-");
      originals.set(versions[scope],combined);
      return versions[scope];
    },
  };
  if (!host) window.longReply = controls;
  return controls;
}

declare global {
  interface Window {
    longReply: {
      hold(): void;
      resumeLatest(): void;
      release(fail: boolean): void;
      stats(): {calls: Array<HistoryDetailParams & {size:number;next:number|null}>; delivered:string[]; pending:number};
      emit(scope: Scope, index:number, mode?: "append" | "replace" | "short"): string;
    };
  }
}

// 校验实际到达宿主的读取路径与原始字节位置，回看已缓存段不应产生额外请求。
export function verifyReads(
  stats: ReturnType<Window["longReply"]["stats"]>, scope: Scope, revision: string, expected: string,
) {
  const calls = stats.calls.filter(c => c.revision === revision);
  const expectedBytes = new TextEncoder().encode(expected).length;
  let offset = 0;
  for (const [i, call] of calls.entries()) {
    if (call.sessionId !== "sess-alpha" || call.generation !== "gen-alpha-1" ||
        (call.subagentSessionId ?? null) !== (scope === "child" ? "sub-sec-1" : null) ||
        call.field !== "message" || call.itemKey !== "long-" + scope ||
        call.offset !== offset || call.size !== Math.min(65536, expectedBytes - offset)) {
      throw Error("错误的详情请求，段号 " + i);
    }
    offset += call.size;
    if (call.next !== (offset === expectedBytes ? null : offset)) throw Error("续读位置错误");
  }
  if (calls.length < 32 || offset !== expectedBytes) throw Error("详情未读完");
}

export function verifyBody(actual: string, expected: string, scope: Scope) {
  const bytes = new TextEncoder().encode(actual);
  const wanted = new TextEncoder().encode(expected);
  if (bytes.length !== wanted.length || bytes.some((byte,i) => byte !== wanted[i])) throw Error("正文逐字节不相等");
  for (const marker of ["middle-" + scope, "海", ...[1,2,3].map(n => "-" + scope + "-part-" + n)]) {
    if (expected.includes(marker) && actual.split(marker).length !== 2) throw Error("标记缺失或重复");
  }
}
