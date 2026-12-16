import { expect, test } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";

test("IVW-019 子代理四档保留进行中、诊断、失败和待办，完成时冻结耗时", async ({ page }) => {
  await page.setViewportSize({ width: 1500, height: 900 });
  const worker = { delegationId: "id", subagentSessionId: "worker", title: "Research", status: "running",
    parentSessionId: "root", parentTurnIndex: 2, parentAnchorSeq: 3, hasHistory: true };
  const { stage, probe, button, errors } = await openAgentSession(page, "daylight", true, [], {
    root: [{ kind: "user_prompt", text: "主会话", turnIndex: 2 }],
    agents: [worker],
    children: { worker: [
      { kind: "reasoning_block", text: "流式公开摘要", isComplete: false, createdAtMs: 1000 },
      { kind: "tool_call", text: "[shell] build", display: { exitCode: 2 } },
      { kind: "plan_checklist", isComplete: false, planChecklist: {
        title: "任务步骤", items: [{ id: "one", text: "检查文件", status: "in_progress" }] } },
      { kind: "subagent_delegation", delegation: { delegationId: "two", subagentSessionId: "descendant",
        parentSessionId: "worker", title: "下级检查", status: "failed" } },
      { kind: "diagnostic_notice", diagnosticNotice: { noticeId: "notice", kind: "unsupported_reverse_request",
        method: "unavailable", summary: "无法处理请求", subagentSessionId: "worker" } },
      { kind: "approval_card", approvalCard: { approvalId: "a", options: [], status: "pending",
        toolName: "等待确认", subagentSessionId: "worker" } },
    ] },
  });
  await page.clock.setFixedTime(new Date(1600));
  await button("子代理").click();
  await button("Research · running").click();
  const child = stage.getByLabel("子代理对话");
  const time = child.locator(".think-card .step-dur");
  await expect(time).toHaveText("0.60s");
  const before = await probe();
  for (const mode of ["详尽", "标准", "精简", "专注"]) {
    await stage.getByRole("button", { name: mode, exact: true }).click();
    await expect(time).toHaveText("0.60s");
    await expect(child.getByText("流式公开摘要")).toBeVisible();
    await expect(child.getByText("检查文件", { exact: false })).toBeVisible();
    await expect(child.getByText("· 可能失败")).toBeVisible();
    await expect(child.getByText("下级检查 · 失败")).toBeVisible();
    await expect(child.getByText("无法处理请求")).toBeVisible();
    await expect(child.getByText("等待确认")).toBeVisible();
  }
  expect(await probe()).toEqual(before);
  await page.clock.setFixedTime(new Date(2400));
  await page.evaluate(() => (window as typeof window & { cardUpdate(n: number, value: object): void }).cardUpdate(1, {
    subagentSessionId: "worker", itemKey: "worker0", kind: "reasoning_block",
    textDelta: "流式公开摘要", isComplete: true, createdAtMs: 1000,
  }));
  await expect(child.locator(".think-card")).toHaveCount(0);
  await page.clock.setFixedTime(new Date(9000));
  await stage.getByRole("button", { name: "详尽", exact: true }).click();
  await expect(time).toHaveText("1.4s");
  await expect(page.locator(".chat-density-btn")).toContainText("标准");
  expect(errors).toEqual([]);
});
