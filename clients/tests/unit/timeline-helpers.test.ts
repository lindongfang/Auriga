import { describe, expect, it } from "vitest";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import {
  buildToolCardDisplay,
  classifyToolCategory,
  extractToolHeaderMeta,
  formatCanonicalHarnessName,
  formatReadOnlyGroupDuration,
  formatTurnUsageSummary,
  isSafeClickHref,
  itemHasInternalRawButton,
  parseContentRange,
  parseContentRangeTotalBytes,
  parseMessageBlocks,
  parseSafeFileRefSpec,
  parseSafeInlineSegments,
  parseToolDuration,
  parseUserPromptMessage,
  resolveSubagentDriverLabel,
  resolveSubagentStatusPresentation,
  resolveToolCardDefaultBodyOpen,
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
      createdAtMs: null,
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

  it("正确规范化驱动显示名并安全提取用户消息前缀 @path:Lstart-Lend 芯片", () => {
    expect(formatCanonicalHarnessName("codex")).toBe("Codex");
    expect(formatCanonicalHarnessName("codex:work")).toBe("Codex");
    expect(formatCanonicalHarnessName("agy")).toBe("Antigravity");
    expect(formatCanonicalHarnessName("antigravity:pro")).toBe("Antigravity");
    expect(formatCanonicalHarnessName("pi")).toBe("Pi");
    expect(formatCanonicalHarnessName("")).toBe("助手");
    expect(formatCanonicalHarnessName(null)).toBe("助手");

    // 安全校验拒绝路径穿越与绝对路径
    expect(parseSafeFileRefSpec("../etc/passwd")).toBeNull();
    expect(parseSafeFileRefSpec("/etc/passwd:L1-L5")).toBeNull();
    expect(parseSafeFileRefSpec("C:\\secret\\a.ts:L1")).toBeNull();
    expect(parseSafeFileRefSpec("src\\app.ts:L21-L12")).toEqual({
      raw: "src/app.ts:L12-L21",
      path: "src/app.ts",
      startLine: 12,
      endLine: 21,
      displayLabel: "@src/app.ts:L12-L21",
    });

    // 解析出站格式 `[引用工作区文件: ...]` 并按规范串去重
    const outbound = parseUserPromptMessage(
      "[引用工作区文件: @src/app.ts:L12-L21, @src/app.ts:L12-L21, @README.md]\n\n请检查这里的报错",
    );
    expect(outbound.fileRefs.map((r) => r.displayLabel)).toEqual([
      "@src/app.ts:L12-L21",
      "@README.md",
    ]);
    expect(outbound.bodyText).toBe("请检查这里的报错");

    // 纯引用芯片无正文
    const chipsOnly = parseUserPromptMessage("[引用工作区文件: @src/main.ts:L5]");
    expect(chipsOnly.fileRefs.map((r) => r.raw)).toEqual(["src/main.ts:L5"]);
    expect(chipsOnly.bodyText).toBe("");

    // 前置手打 @path 引用提取
    const handTyped = parseUserPromptMessage("@src/index.ts:L10 @notes.md 分析这两个文件");
    expect(handTyped.fileRefs.map((r) => r.raw)).toEqual(["src/index.ts:L10", "notes.md"]);
    expect(handTyped.bodyText).toBe("分析这两个文件");

    // 普通 @用户名 与邮箱绝不误提取
    const plainMention = parseUserPromptMessage("@alice 请联系 foo@bar.com 确认");
    expect(plainMention.fileRefs).toEqual([]);
    expect(plainMention.bodyText).toBe("@alice 请联系 foo@bar.com 确认");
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
          createdAtMs: null,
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
          createdAtMs: null,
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

  it("拆解工具卡片头命令摘要与耗时、分层输出体量并按密度决策折叠", () => {
    const makeToolItem = (
      itemKey: string,
      text: string,
      isComplete = true,
    ): ProjectedTimelineItem => ({
      itemKey,
      anchorSeq: 1,
      lastItemEventSeq: 1,
      turnIndex: 0,
      kind: "tool_call",
      isComplete,
      text,
      subagentSessionId: null,
      delegation: null,
      approvalCard: null,
      promptStatus: null,
      fileDiff: null,
      turnUsage: null,
      compactedAtMs: null,
      createdAtMs: null,
      payloadRawBytes: null,
      planChecklist: null,
      elicitationCard: null,
    });

    expect(parseToolDuration("0.14s")).toEqual({ label: "0.14s", seconds: 0.14 });
    expect(parseToolDuration("320 ms")).toEqual({ label: "320ms", seconds: 0.32 });
    expect(parseToolDuration("1m 12s")).toEqual({ label: "1m 12s", seconds: 72 });
    expect(parseToolDuration("ok")).toBeNull();
    expect(parseToolDuration("3 matches")).toBeNull();

    const timedBash = extractToolHeaderMeta(
      "[bash] cargo test -p auriga-host (1.42s)\nrunning 4 tests\ntest result: ok",
    );
    expect(timedBash).toEqual({
      toolName: "bash",
      commandSummary: "cargo test -p auriga-host",
      durationLabel: "1.42s",
      durationSeconds: 1.42,
      bodyText: "running 4 tests\ntest result: ok",
    });

    const colonTool = extractToolHeaderMeta("read_file: src/main.ts · 320ms\nline 1");
    expect(colonTool).toEqual({
      toolName: "read_file",
      commandSummary: "src/main.ts",
      durationLabel: "320ms",
      durationSeconds: 0.32,
      bodyText: "line 1",
    });

    const fnStyle = extractToolHeaderMeta("probe_read_context(sess-1)");
    expect(fnStyle).toEqual({
      toolName: "probe_read_context",
      commandSummary: "sess-1",
      durationLabel: null,
      durationSeconds: null,
      bodyText: "",
    });

    // 普通状态括号 (ok) / (3 matches) 不得被误判为耗时
    const okRead = extractToolHeaderMeta("[read_file] crates/host/src/main.rs (ok)");
    expect(okRead.durationLabel).toBeNull();
    expect(okRead.commandSummary).toBe("crates/host/src/main.rs (ok)");

    expect(classifyToolCategory("read_file")).toBe("read");
    expect(classifyToolCategory("grep")).toBe("search");
    expect(classifyToolCategory("edit_file")).toBe("edit");
    expect(classifyToolCategory("bash")).toBe("shell");

    // 仅单行头部的只读调用应为 none
    const singleRead = buildToolCardDisplay(
      makeToolItem("ro-1", "[read_file] single-after-bash.ts"),
    );
    expect(singleRead.outputTier).toBe("none");
    expect(singleRead.hasRenderableOutput).toBe(false);
    expect(resolveToolCardDefaultBodyOpen(singleRead, "all")).toBe(false);

    // 只读短输出在标准模式收敛，在全展开模式打开
    const shortRead = buildToolCardDisplay(
      makeToolItem("ro-short", "[read_file] src/a.ts (0.08s)\nexport const a = 1;"),
    );
    expect(shortRead.isReadOnly).toBe(true);
    expect(shortRead.outputTier).toBe("short");
    expect(resolveToolCardDefaultBodyOpen(shortRead, "all")).toBe(false);
    expect(resolveToolCardDefaultBodyOpen(shortRead, "expanded")).toBe(true);

    // 超过 7 行输出触发 196px 日志封顶与轻量脚注，compact 模式折叠，错误工具始终展开
    const eightLines = Array.from({ length: 8 }, (_, idx) => `line-${idx + 1}`).join("\n");
    const longShell = buildToolCardDisplay(makeToolItem("sh-long", `[bash] ls\n${eightLines}`));
    expect(longShell.outputTier).toBe("long");
    expect(longShell.needsLogCap).toBe(true);
    expect(resolveToolCardDefaultBodyOpen(longShell, "all")).toBe(true);
    expect(resolveToolCardDefaultBodyOpen(longShell, "compact")).toBe(false);

    const errTool = buildToolCardDisplay(
      makeToolItem("sh-err", "[bash] cargo check\nerror: failed to compile"),
    );
    expect(errTool.status).toBe("error");
    expect(resolveToolCardDefaultBodyOpen(errTool, "compact")).toBe(true);

    // 纯 Diff 卡片不重复渲染裸 diff pre 文本
    const diffOnly = buildToolCardDisplay(
      makeToolItem(
        "edit-1",
        "[edit_file] 更新 src/app.ts\n```diff\n--- a/src/app.ts\n+++ b/src/app.ts\n@@ -1 +1 @@\n-old\n+new\n```",
      ),
    );
    expect(diffOnly.diffBlocks).toHaveLength(1);
    expect(diffOnly.hasRenderableOutput).toBe(false);
    expect(diffOnly.outputTier).toBe("none");
    expect(resolveToolCardDefaultBodyOpen(diffOnly, "all")).toBe(true);

    // 只读组总耗时聚合
    expect(
      formatReadOnlyGroupDuration([
        makeToolItem("g1", "[glob] *.ts (0.08s)"),
        makeToolItem("g2", "[read_file] a.ts · 120ms"),
      ]),
    ).toBe("0.20s");
    expect(
      formatReadOnlyGroupDuration([
        makeToolItem("g3", "[read_file] a.ts (ok)"),
      ]),
    ).toBeNull();
  });

  it("formatTurnUsageSummary 与 itemHasInternalRawButton 覆盖全部 kind 与兜底分支", () => {
    expect(
      formatTurnUsageSummary({
        last: {
          inputTokens: 1500,
          cachedInputTokens: 900,
          cacheWriteInputTokens: 120,
          outputTokens: 380,
          reasoningOutputTokens: 80,
          totalTokens: 1880,
        },
        total: {
          inputTokens: 1500,
          cachedInputTokens: 900,
          cacheWriteInputTokens: 120,
          outputTokens: 380,
          reasoningOutputTokens: 80,
          totalTokens: 1880,
        },
        modelContextWindow: 200000,
      }),
    ).toBe("Tokens 1880（入 1500 / 出 380 · 缓存命中 900）");

    expect(
      formatTurnUsageSummary({
        last: {
          inputTokens: 100,
          cachedInputTokens: 0,
          cacheWriteInputTokens: 0,
          outputTokens: 50,
          reasoningOutputTokens: 0,
          totalTokens: 150,
        },
        total: {
          inputTokens: 100,
          cachedInputTokens: 0,
          cacheWriteInputTokens: 0,
          outputTokens: 50,
          reasoningOutputTokens: 0,
          totalTokens: 150,
        },
      }),
    ).toBe("Tokens 150（入 100 / 出 50）");

    const baseItem = {
      itemKey: "k",
      anchorSeq: 1,
      lastItemEventSeq: 1,
      turnIndex: 0,
      isComplete: true,
      text: "",
      subagentSessionId: null,
      delegation: null,
      approvalCard: null,
      promptStatus: null,
      fileDiff: null,
      turnUsage: null,
      compactedAtMs: null,
      createdAtMs: null,
      payloadRawBytes: null,
      planChecklist: null,
      elicitationCard: null,
    };

    // 7 种无内置原始载荷按钮的专用卡片
    expect(itemHasInternalRawButton({ ...baseItem, kind: "reasoning_block" })).toBe(false);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "tool_call" })).toBe(false);
    expect(
      itemHasInternalRawButton({
        ...baseItem,
        kind: "plan_checklist",
        planChecklist: { title: "t", items: [] },
      }),
    ).toBe(false);
    expect(
      itemHasInternalRawButton({
        ...baseItem,
        kind: "file_diff",
        fileDiff: { itemId: "d", totalRawBytes: 0, files: [] },
      }),
    ).toBe(false);
    expect(
      itemHasInternalRawButton({
        ...baseItem,
        kind: "elicitation_card",
        elicitationCard: {
          elicitationId: "e",
          mode: "form",
          status: "pending",
          allowCustomInput: false,
          subagentSessionId: null,
          submittedAnswer: null,
          questions: [],
        },
      }),
    ).toBe(false);
    expect(
      itemHasInternalRawButton({
        ...baseItem,
        kind: "approval_card",
        approvalCard: {
          approvalId: "a",
          toolCallId: "t",
          toolName: "bash",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: null,
        },
      }),
    ).toBe(false);
    expect(
      itemHasInternalRawButton({
        ...baseItem,
        kind: "subagent_delegation",
        delegation: {
          delegationId: "del",
          subagentSessionId: "sub",
          parentSessionId: "sess",
          parentToolCallId: "tc",
          title: "sub",
          status: "completed",
        },
      }),
    ).toBe(false);

    // 5 种结构化载荷缺失时降级走 MessageCard（自带内置按钮）
    expect(itemHasInternalRawButton({ ...baseItem, kind: "plan_checklist" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "file_diff" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "elicitation_card" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "approval_card" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "subagent_delegation" })).toBe(true);

    // 用户消息、助手消息、turn_usage、unknown 及未来扩展 kind 均有内置按钮
    expect(itemHasInternalRawButton({ ...baseItem, kind: "user_prompt" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "assistant_message" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "turn_usage" })).toBe(true);
    expect(itemHasInternalRawButton({ ...baseItem, kind: "unknown" })).toBe(true);
    expect(
      itemHasInternalRawButton({
        ...baseItem,
        kind: "future_event" as ProjectedTimelineItem["kind"],
      }),
    ).toBe(true);
  });

  it("formatMessageTimestamp 按本地时间格式化 MM-DD HH:mm 且空值/非法值返回 null", async () => {
    const { formatMessageTimestamp } = await import(
      "../../apps/desktop-workbench/src/components/timeline/helpers.js"
    );
    const localSample = new Date(2026, 11, 9, 8, 5, 30, 0).getTime();
    expect(formatMessageTimestamp(localSample)).toBe("12-09 08:05");
    expect(formatMessageTimestamp(null)).toBeNull();
    expect(formatMessageTimestamp(undefined)).toBeNull();
    expect(formatMessageTimestamp(0)).toBeNull();
    expect(formatMessageTimestamp(-1)).toBeNull();
    expect(formatMessageTimestamp(Number.NaN)).toBeNull();
  });

  it("Issue #427 (D10a): formatPermissionOption 默认中文兜底与 layoutApprovalOptions 按 kind 排位收纳", async () => {
    const {
      formatPermissionOption,
      layoutApprovalOptions,
      resolvePermissionOptionSortRank,
    } = await import(
      "../../apps/desktop-workbench/src/components/timeline/helpers.js"
    );

    expect(
      formatPermissionOption({
        optionId: "raw-allow",
        optionIdRawJson: '"raw-allow"',
        label: "  ",
        kind: "allow_once",
        rawJson: "{}",
      }).label,
    ).toBe("仅本次允许");
    expect(
      formatPermissionOption({
        optionId: "raw-unknown",
        optionIdRawJson: '"raw-unknown"',
        label: null,
        kind: "custom_kind",
        rawJson: "{}",
      }).label,
    ).toBe("raw-unknown");

    expect(resolvePermissionOptionSortRank("allow_once")).toBeLessThan(
      resolvePermissionOptionSortRank("allow_always"),
    );
    expect(resolvePermissionOptionSortRank("allow_always")).toBeLessThan(
      resolvePermissionOptionSortRank("future_kind"),
    );
    expect(resolvePermissionOptionSortRank("future_kind")).toBeLessThan(
      resolvePermissionOptionSortRank("reject_once"),
    );
    expect(resolvePermissionOptionSortRank("reject_once")).toBeLessThan(
      resolvePermissionOptionSortRank("reject_always"),
    );

    // 4 项乱序：全部平铺不收纳，按 kind 排位
    const fourLayout = layoutApprovalOptions([
      { optionId: "r2", optionIdRawJson: '"r2"', label: "永久拒绝", kind: "reject_always", rawJson: "{}" },
      { optionId: "a2", optionIdRawJson: '"a2"', label: "始终允许", kind: "allow_always", rawJson: "{}" },
      { optionId: "r1", optionIdRawJson: '"r1"', label: "本次拒绝", kind: "reject_once", rawJson: "{}" },
      { optionId: "a1", optionIdRawJson: '"a1"', label: "仅本次允许", kind: "allow_once", rawJson: "{}" },
    ]);
    expect(fourLayout.overflowAllowAlways).toEqual([]);
    expect(fourLayout.primaryBeforeMore.map((o) => o.optionId)).toEqual(["a1", "a2", "r1", "r2"]);

    // 7 项乱序（含 3 个 allow_always 与 1 个未知 kind）：零丢弃且将多余 allow_always 收纳至展开菜单
    const sevenLayout = layoutApprovalOptions([
      { optionId: "r2", optionIdRawJson: '"r2"', label: "", kind: "reject_always", rawJson: "{}" },
      { optionId: "aa1", optionIdRawJson: '"aa1"', label: "始终允许 1", kind: "allow_always", rawJson: "{}" },
      { optionId: "unk", optionIdRawJson: '"unk"', label: "未知兜底", kind: "mystery", rawJson: "{}" },
      { optionId: "aa2", optionIdRawJson: '"aa2"', label: "始终允许 2", kind: "allow_always", rawJson: "{}" },
      { optionId: "r1", optionIdRawJson: '"r1"', label: "", kind: "reject_once", rawJson: "{}" },
      { optionId: "aa3", optionIdRawJson: '"aa3"', label: "始终允许 3", kind: "allow_always", rawJson: "{}" },
      { optionId: "a1", optionIdRawJson: '"a1"', label: "仅本次允许", kind: "allow_once", rawJson: "{}" },
    ]);
    expect(sevenLayout.ordered).toHaveLength(7);
    expect(sevenLayout.primaryBeforeMore.map((o) => o.optionId)).toEqual(["a1"]);
    expect(sevenLayout.overflowAllowAlways.map((o) => o.optionId)).toEqual(["aa1", "aa2", "aa3"]);
    expect(sevenLayout.primaryAfterMore.map((o) => o.optionId)).toEqual(["unk", "r1", "r2"]);
    expect(sevenLayout.primaryAfterMore.find((o) => o.optionId === "r1")?.label).toBe("本次拒绝");
    expect(sevenLayout.primaryAfterMore.find((o) => o.optionId === "r2")?.label).toBe("永久拒绝");
  });
});
