export function gateItems() {
  const option = (id: string, recommended = false) => ({ id, label: "答案 " + id, recommended });
  const questions = [
    { id: "one", prompt: "第一个问题", multiSelect: false, options: [option("a", true), option("b")] },
    { id: "two", prompt: "第二个问题", multiSelect: true, options: [option("c"), option("d")] },
  ];
  const form = { elicitationId: "same", mode: "form", status: "pending", questions, allowCustomInput: true };
  const url = { ...form, elicitationId: "web", questions: [], mode: "url", allowCustomInput: false,
    urlAuth: { displayHost: "example.invalid", displayPath: "/authorize", scheme: "https", hasQueryParams: true,
      displayOrigin: "https://example.invalid", browserOpened: false } };
  const approval = { approvalId: "same", toolCallId: "cmd", toolName: "Shell", status: "pending",
    options: ["reject_always", "allow_once", "custom", "allow_always", "reject_once"].map((kind, i) => ({
      kind, optionId: "id " + i, label: ["总是拒绝", "允许", "其他规则", "允许", "本次拒绝"][i],
      rawJson: "{}", optionIdRawJson: JSON.stringify("id " + i),
    })) };
  const item = (key: string, n: number, kind = "elicitation_card", text = "") => ({
    itemKey: key, kind, text, turnIndex: 1, isComplete: true, mergeMode: "replace",
    stamp: { generation: "g", eventSeq: n, anchorSeq: n },
  });
  return [
    { ...item("a", 1, "approval_card", "echo demo"), approvalCard: approval },
    { ...item("b", 2, "approval_card", "diff --git a/test b/test"), approvalCard: { ...approval,
      subagentSessionId: "child", approvalId: "patch", toolName: "Patch", options: approval.options.slice(0, 2) } },
    { ...item("q", 3), elicitationCard: form },
    { ...item("skip", 4), elicitationCard: { ...form, elicitationId: "skip", allowCustomInput: false } },
    { ...item("web", 5, "elicitation_card", "private-marker"), elicitationCard: url },
    { ...item("cancel", 6), elicitationCard: { ...url, elicitationId: "cancel" } },
    { ...item("empty", 7), elicitationCard: { ...form, elicitationId: "empty", questions: [] } },
    { ...item("unknown", 8), elicitationCard: { ...form, elicitationId: "unknown", mode: "unknown" } },
    { ...item("conflict", 9), elicitationCard: { ...form, elicitationId: "conflict", urlAuth: url.urlAuth } },
    { ...item("diag", 10, "diagnostic_notice", "private-marker"), diagnosticNotice: { noticeId: "d",
      kind: "unsupported_reverse_request", summary: "<img onerror=alert(1)>" + "x".repeat(220) } },
  ] as const;
}
