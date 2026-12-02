/**
 * 强类型 `SessionTransportPort` 正反双向编译期类型契约检查（PROT-007）。
 *
 * 仅在 `tsc --noEmit -p tests/tsconfig.json` 下检查，不会构建进应用生产产物 `dist/`。
 */

import type {
  EmptyCommandAck,
  HostStatusSnapshot,
  SessionCreatedResult,
  SessionSummary,
  SessionTransportPort,
} from "@auriga/contract-client";

export async function verifyStrongCommandAndWatchTypes(
  port: SessionTransportPort,
): Promise<void> {
  // 正向匹配：sendCommand 参数与返回类型精确受 action 约束。
  const hostStatus: HostStatusSnapshot = await port.sendCommand("req-status", "host_status", {});
  const created: SessionCreatedResult = await port.sendCommand("req-create", "session_create", {
    workspacePath: "/repo",
    harnessId: "codex",
    title: null,
  });
  const canceled: EmptyCommandAck = await port.sendCommand("req-cancel", "session_cancel", {
    sessionId: created.sessionId,
  });
  void hostStatus;
  void canceled;

  // 正向匹配：subscribeWatch 按 KnownWatchTopic 推导对应 WatchState 快照类型。
  const stopHostWatch = port.subscribeWatch("host_status", (frame) => {
    const rev: number = frame.revision;
    const snap: HostStatusSnapshot = frame.state;
    void rev;
    void snap;
  });
  const stopSessionsWatch = port.subscribeWatch("sessions_summary", (frame) => {
    const items: ReadonlyArray<SessionSummary> = frame.state;
    void items;
  });
  stopHostWatch();
  stopSessionsWatch();

  // 负向断言 1：sendCommand 不匹配参数载荷必须在编译期报错。
  // @ts-expect-error session_prompt 不能接收 host_status 的空参数载荷
  await port.sendCommand("req-bad-payload", "session_prompt", {});

  // 负向断言 2：sendCommand 返回类型与 action 不匹配必须在编译期报错。
  // @ts-expect-error host_status 响应为 HostStatusSnapshot，不能赋值给 SessionCreatedResult
  const wrongRes: SessionCreatedResult = await port.sendCommand("req-bad-res", "host_status", {});
  void wrongRes;

  // 负向断言 3：subscribeWatch 严禁传入未知降级值 "unknown"。
  // @ts-expect-error KnownWatchTopic 已排除 "unknown"
  port.subscribeWatch("unknown", () => {});

  // 负向断言 4：subscribeWatch 回调状态快照与订阅主题不匹配必须在编译期报错。
  port.subscribeWatch("host_status", (frame) => {
    // @ts-expect-error host_status 的状态为 HostStatusSnapshot 而非 SessionSummary[]
    const wrongState: Array<SessionSummary> = frame.state;
    void wrongState;
  });
}
