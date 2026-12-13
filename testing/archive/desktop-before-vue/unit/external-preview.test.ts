import { describe, expect, it } from "vitest";
import type { TimelineItemKind } from "@auriga/contract-client";
import {
  formatExternalPreviewDriverLabel,
  resolveExternalPreviewActionState,
  resolveExternalPreviewItemMeta,
} from "../../apps/desktop-workbench/src/components/external-preview-model.js";
import { parseMarkdownDocument } from "../../apps/desktop-workbench/src/components/markdown/parser.js";

describe("ExternalPreview pure model & markdown safety", () => {
  it("将全部 TimelineItemKind 映射为规范中文角色与事件标签且零裸露英文枚举", () => {
    const allKinds: readonly TimelineItemKind[] = [
      "user_prompt",
      "assistant_message",
      "reasoning_block",
      "tool_call",
      "subagent_delegation",
      "approval_card",
      "file_diff",
      "turn_usage",
      "plan_checklist",
      "elicitation_card",
      "unknown",
    ];

    const expectedLabels: Record<TimelineItemKind, string> = {
      user_prompt: "用户提问",
      assistant_message: "助手回复",
      reasoning_block: "思考过程",
      tool_call: "工具调用",
      subagent_delegation: "子代理委派",
      approval_card: "权限审批",
      file_diff: "文件变更",
      turn_usage: "轮次用量",
      plan_checklist: "任务清单",
      elicitation_card: "结构化提问",
      unknown: "协议事件",
    };

    for (const kind of allKinds) {
      const meta = resolveExternalPreviewItemMeta(kind);
      expect(meta.label).toBe(expectedLabels[kind]);
      expect(meta.label).not.toContain(kind);
    }

    expect(resolveExternalPreviewItemMeta("future_kind").label).toBe("协议事件");
  });

  it("按条目语义正确分流 markdown 与等宽代码块渲染模式", () => {
    const markdownKinds: readonly TimelineItemKind[] = [
      "user_prompt",
      "assistant_message",
      "reasoning_block",
      "subagent_delegation",
      "approval_card",
      "plan_checklist",
      "elicitation_card",
    ];
    const codeKinds: readonly TimelineItemKind[] = [
      "tool_call",
      "file_diff",
      "turn_usage",
      "unknown",
    ];

    for (const kind of markdownKinds) {
      expect(resolveExternalPreviewItemMeta(kind).renderMode).toBe("markdown");
    }
    for (const kind of codeKinds) {
      expect(resolveExternalPreviewItemMeta(kind).renderMode).toBe("code");
    }
  });

  it("按写权限、连接状态与提交态精确控制顶部「登记并接管」显隐与禁用", () => {
    expect(
      resolveExternalPreviewActionState({
        canWrite: true,
        nodeConnected: true,
        registerBusy: false,
        hasRegisterHandler: true,
      }),
    ).toEqual({
      showRegisterButton: true,
      registerDisabled: false,
      registerLabel: "登记并接管",
      readOnlyBadgeLabel: null,
    });

    expect(
      resolveExternalPreviewActionState({
        canWrite: true,
        nodeConnected: false,
        registerBusy: false,
        hasRegisterHandler: true,
      }),
    ).toEqual({
      showRegisterButton: true,
      registerDisabled: true,
      registerLabel: "节点离线",
      readOnlyBadgeLabel: "节点离线",
    });

    expect(
      resolveExternalPreviewActionState({
        canWrite: true,
        nodeConnected: true,
        registerBusy: true,
        hasRegisterHandler: true,
      }),
    ).toEqual({
      showRegisterButton: true,
      registerDisabled: true,
      registerLabel: "登记接管中…",
      readOnlyBadgeLabel: null,
    });

    expect(
      resolveExternalPreviewActionState({
        canWrite: false,
        nodeConnected: true,
        registerBusy: false,
        hasRegisterHandler: true,
      }),
    ).toEqual({
      showRegisterButton: false,
      registerDisabled: true,
      registerLabel: "登记并接管",
      readOnlyBadgeLabel: "只读权限 · 不可接管",
    });

    expect(
      resolveExternalPreviewActionState({
        canWrite: true,
        nodeConnected: true,
        registerBusy: false,
        hasRegisterHandler: false,
      }).showRegisterButton,
    ).toBe(false);
  });

  it("规范化驱动显示名称并验证 Markdown AST 对标题、代码块与危险链接的受控降级", () => {
    expect(formatExternalPreviewDriverLabel("codex")).toBe("Codex");
    expect(formatExternalPreviewDriverLabel("agy")).toBe("AGY");
    expect(formatExternalPreviewDriverLabel("pi")).toBe("Pi");
    expect(formatExternalPreviewDriverLabel("claude")).toBe("Claude");
    expect(formatExternalPreviewDriverLabel("  custom-cli ")).toBe("custom-cli");
    expect(formatExternalPreviewDriverLabel("")).toBe("外部驱动");

    const blocks = parseMarkdownDocument(
      [
        "## 外部回放摘要",
        "",
        "- 查看 [安全文档](https://example.com/docs)",
        "- 拦截 [危险脚本](javascript:alert(1)) 与 data:text/html,xss",
        "",
        "```ts",
        "const answer = 42;",
        "```",
      ].join("\n"),
    );

    expect(blocks[0]?.kind).toBe("heading");
    expect(blocks[1]?.kind).toBe("list");
    expect(blocks[2]?.kind).toBe("code");
    if (blocks[1]?.kind === "list") {
      expect(blocks[1].items[0]?.some((n) => n.kind === "link")).toBe(true);
      expect(blocks[1].items[1]?.some((n) => n.kind === "link")).toBe(false);
    }
  });
});
