import { describe, expect, it } from "vitest";
import {
  buildToolCardDisplay,
  isSafeClickHref,
  parseContentRange,
  parseContentRangeTotalBytes,
  parseMessageBlocks,
  parseSafeInlineSegments,
  resolveSubagentDriverLabel,
  resolveSubagentStatusPresentation,
  summarizeSubagentLatestText,
} from "../../apps/desktop-workbench/src/components/timeline/helpers.js";

describe("WP3 timeline pure helpers (安全链接降级、消息解析、大输出摘要与 Range 解析)", () => {
  it("将危险协议链接（javascript: / data: / vbscript: / file:）一律降级为纯文本，仅放行 http(s)://", () => {
    expect(isSafeClickHref("https://example.com/docs")).toBe(true);
    expect(isSafeClickHref("http://localhost:3000")).toBe(true);
    expect(isSafeClickHref("javascript:alert(1)")).toBe(false);
    expect(isSafeClickHref("data:text/html,<script>alert(1)</script>")).toBe(false);
    expect(isSafeClickHref("vbscript:msgbox(1)")).toBe(false);
    expect(isSafeClickHref("file:///etc/passwd")).toBe(false);

    const segs = parseSafeInlineSegments(
      "ok [doc](https://example.com) bad [evil](javascript:window.__aurigaXss=4) and data:text/html,<script>1</script>",
    );
    const links = segs.filter((s) => s.kind === "link");
    expect(links).toEqual([
      { kind: "link", label: "doc", href: "https://example.com" },
    ]);
    const texts = segs
      .filter((s) => s.kind === "text")
      .map((s) => s.text)
      .join("");
    expect(texts).toContain("evil (javascript:window.__aurigaXss=4)");
    expect(texts).toContain("data:text/html,<script>1</script>");
  });

  it("正确拆分 fenced 代码块与多段落并构造工具卡展示模型", () => {
    const blocks = parseMessageBlocks(
      [
        "第一段文本",
        "",
        "```ts",
        "const safe = true;",
        "```",
        "",
        "第二段包含 <script>alert(1)</script>",
      ].join("\n"),
    );
    expect(blocks).toHaveLength(3);
    expect(blocks[0]?.kind).toBe("paragraph");
    expect(blocks[1]).toEqual({
      kind: "code",
      language: "ts",
      code: "const safe = true;",
    });
    expect(blocks[2]?.kind).toBe("paragraph");

    const longLines = Array.from({ length: 30 }, (_, i) => `row-${i}`).join("\n");
    const display = buildToolCardDisplay({
      itemKey: "tool-1",
      anchorSeq: 1,
      lastItemEventSeq: 1,
      turnIndex: 0,
      kind: "tool_call",
      isComplete: true,
      text: `[bash] run\n${longLines}\nauriga-blob://localhost/blob-0123456789abcdef`,
      subagentSessionId: null,
      delegation: null,
      approvalCard: null,
      promptStatus: null,
      fileDiff: null,
      turnUsage: null,
      compactedAtMs: null,
      payloadRawBytes: null,
      planChecklist: null,
      elicitationCard: null,
    });
    expect(display.toolName).toBe("bash");
    expect(display.summary.isTruncated).toBe(true);
    expect(display.blobIds).toEqual(["blob-0123456789abcdef"]);
    expect(parseContentRangeTotalBytes("bytes 0-65535/131072")).toBe(131072);
    expect(parseContentRangeTotalBytes("bytes */0")).toBe(0);
    expect(parseContentRangeTotalBytes("bytes */*")).toBeNull();
    expect(parseContentRange("bytes 0-54/55")).toEqual({
      start: 0,
      endInclusive: 54,
      total: 55,
    });
    expect(parseContentRange("bytes 65536-131071/300000")).toEqual({
      start: 65536,
      endInclusive: 131071,
      total: 300000,
    });
    expect(parseContentRange("bytes */*")).toBeNull();
  });

  it("统一映射子 Agent 5 态中文语义、驱动名称与单行摘要（零英文状态泄漏）", () => {
    expect(resolveSubagentStatusPresentation("completed", 1, 0)).toEqual({
      kind: "waiting",
      label: "待介入",
      pulse: true,
    });
    expect(resolveSubagentStatusPresentation("running", 0, 1)).toEqual({
      kind: "waiting",
      label: "待介入",
      pulse: true,
    });
    expect(resolveSubagentStatusPresentation("running", 0, 0)).toEqual({
      kind: "running",
      label: "运行中",
      pulse: true,
    });
    expect(resolveSubagentStatusPresentation("completed", 0, 0, true)).toEqual({
      kind: "running",
      label: "运行中",
      pulse: true,
    });
    expect(resolveSubagentStatusPresentation("failed", 0, 0)).toEqual({
      kind: "failed",
      label: "失败",
      pulse: false,
    });
    expect(resolveSubagentStatusPresentation("cancelled", 0, 0)).toEqual({
      kind: "cancelled",
      label: "已取消",
      pulse: false,
    });
    expect(resolveSubagentStatusPresentation("completed", 0, 0)).toEqual({
      kind: "completed",
      label: "已完成",
      pulse: false,
    });

    expect(resolveSubagentDriverLabel("codex")).toBe("Codex");
    expect(resolveSubagentDriverLabel("agy:default")).toBe("Antigravity");
    expect(resolveSubagentDriverLabel("pi")).toBe("Pi");
    expect(resolveSubagentDriverLabel("custom-harness")).toBe("custom-harness");

    const latest = summarizeSubagentLatestText(
      [
        {
          itemKey: "m1",
          anchorSeq: 1,
          lastItemEventSeq: 1,
          turnIndex: 0,
          kind: "user_prompt",
          isComplete: true,
          text: "旧指令",
          subagentSessionId: "sub-1",
          delegation: null,
          approvalCard: null,
          promptStatus: null,
          fileDiff: null,
          turnUsage: null,
          compactedAtMs: null,
          payloadRawBytes: null,
          planChecklist: null,
          elicitationCard: null,
        },
        {
          itemKey: "m2",
          anchorSeq: 2,
          lastItemEventSeq: 2,
          turnIndex: 0,
          kind: "assistant_message",
          isComplete: true,
          text: "第一行\n  第二行结果",
          subagentSessionId: "sub-1",
          delegation: null,
          approvalCard: null,
          promptStatus: null,
          fileDiff: null,
          turnUsage: null,
          compactedAtMs: null,
          payloadRawBytes: null,
          planChecklist: null,
          elicitationCard: null,
        },
      ],
      "默认回退",
    );
    expect(latest).toBe("第一行 第二行结果");
    expect(summarizeSubagentLatestText([], "默认回退")).toBe("默认回退");
  });
});
