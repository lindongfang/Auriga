export function messageTime(ms: number | null) {
  if (ms == null || !Number.isSafeInteger(ms)) return "";
  const date = new Date(ms);
  if (!Number.isFinite(date.getTime())) return "";
  const two = (n: number) => String(n).padStart(2, "0");
  const clock = two(date.getHours()) + ":" + two(date.getMinutes());
  const now = new Date();
  if (date.getFullYear() === now.getFullYear() && date.getMonth() === now.getMonth() && date.getDate() === now.getDate()) {
    return clock;
  }
  return two(date.getMonth() + 1) + "-" + two(date.getDate()) + " " + clock;
}

export function editable(item: {
  kind: string; turnIndex: number; promptStatus: string | null; subagentSessionId: string | null;
}) {
  return item.kind === "user_prompt" && item.subagentSessionId == null && item.promptStatus == null &&
    Number.isSafeInteger(item.turnIndex) && item.turnIndex >= 0;
}
