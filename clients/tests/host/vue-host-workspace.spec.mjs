// EG-08 真实宿主专属测试：工作区文件读取预算与真实分片读取（WKBN-025）与冷态分阶段零预热/归档恢复门控（WKBN-036）。
// 仅依赖真实 HeadlessHost、真实工作区文件系统与生产构建 Vue，禁止用普通浏览器 Mock 替代。
import { Buffer } from "node:buffer";
import { createHash } from "node:crypto";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect } from "@playwright/test";
import { test } from "./bridge.mjs";

const KIB = 1024;
const INLINE_LIMIT = 128 * KIB;
const FILE_LIMIT = 512 * KIB;
const button = (scope, name) => scope.getByRole("button", { name, exact: true });
const sha256 = buf => createHash("sha256").update(buf).digest("hex");

test("WKBN-025 真实宿主工作区文件读取预算（128 KiB 边界、高转义超帧、512 KiB、二进制与删除）与 Vue 消费", async ({ page, host }) => {
  const { workspace } = await host.openCold({ createSession: true, title: "ws-budget", expectZeroDriver: true });

  // 构造全部边界文件（均写入真实隔离工作区目录）
  const inlineUnder = "a".repeat(INLINE_LIMIT - 1);
  const inlineExact = "b".repeat(INLINE_LIMIT);
  const sidebandPrefix = "SIDEBAND-START-LINE\n";
  const sidebandTail = "\nSIDEBAND-END-海-128K";
  const sidebandOver = sidebandPrefix
    + "c".repeat(INLINE_LIMIT + 1 - Buffer.byteLength(sidebandPrefix + sidebandTail))
    + sidebandTail;
  expect(Buffer.byteLength(sidebandOver)).toBe(INLINE_LIMIT + 1);
  // UTF-8 字节数小于 128 KiB，但 JSON 转义（\" 或 \\）后膨胀至 2 倍并超出 256 KiB 控制帧预算
  const escapePrefix = "ESCAPE-HEAD\n";
  const escapeTail = "\nESCAPE-TAIL";
  const escapeHeavy = escapePrefix
    + '"'.repeat(INLINE_LIMIT - 16 - Buffer.byteLength(escapePrefix + escapeTail))
    + escapeTail;
  expect(Buffer.byteLength(escapeHeavy)).toBe(INLINE_LIMIT - 16);
  // 恰好 512 KiB 文件：在 256 KiB 分片边界处安放跨分片多字节 UTF-8 字符（每行固定长度，便于页内搜索核验）
  const chunkMark = "海跨片边界";
  const lineHead = "L512-HEAD\n";
  const lineTail = "\nL512-TAIL-END";
  const beforeChunk = 256 * KIB - 1; // 让 3 字节中文字符“海”的第 1 字节落在 256 KiB 边界前、后 2 字节落在下一分片
  const pad1Len = beforeChunk - Buffer.byteLength(lineHead) - 1;
  const pad1 = "d".repeat(pad1Len) + "\n";
  const midLine = chunkMark + "\n";
  const pad2Len = FILE_LIMIT - Buffer.byteLength(lineHead + pad1 + midLine + lineTail);
  const limitExact = lineHead + pad1 + midLine + "e".repeat(pad2Len) + lineTail;
  expect(Buffer.byteLength(limitExact)).toBe(FILE_LIMIT);

  const limitOver = "e".repeat(FILE_LIMIT + 1);
  const binaryBytes = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x00, 0x01, 0x02, 0xff]);

  writeFileSync(join(workspace, "inline-under.txt"), inlineUnder, "utf8");
  writeFileSync(join(workspace, "inline-exact.txt"), inlineExact, "utf8");
  writeFileSync(join(workspace, "sideband-over.txt"), sidebandOver, "utf8");
  writeFileSync(join(workspace, "escape-heavy.txt"), escapeHeavy, "utf8");
  writeFileSync(join(workspace, "limit-exact.txt"), limitExact, "utf8");
  writeFileSync(join(workspace, "limit-over.txt"), limitOver, "utf8");
  writeFileSync(join(workspace, "sample.bin"), binaryBytes);
  writeFileSync(join(workspace, "removed-later.txt"), "will be deleted\n", "utf8");

  // 1) 分列核实真实宿主 workspace_read_file 原始返回字段及真实旁路原字节核对
  const readHost = path => host.command("workspace_read_file", {
    sessionId: host.session, path, includeBase: true,
  });

  const rUnder = await readHost("inline-under.txt");
  expect(rUnder.isBinary).toBe(false);
  expect(rUnder.exceedsSizeLimit).toBe(false);
  expect(rUnder.byteLen).toBe(INLINE_LIMIT - 1);
  expect(rUnder.content).toBe(inlineUnder);
  expect(rUnder.contentBlobId ?? null).toBeNull();

  const rExact = await readHost("inline-exact.txt");
  expect(rExact.isBinary).toBe(false);
  expect(rExact.exceedsSizeLimit).toBe(false);
  expect(rExact.byteLen).toBe(INLINE_LIMIT);
  expect(rExact.content).toBe(inlineExact);
  expect(rExact.contentBlobId ?? null).toBeNull();

  const rOver = await readHost("sideband-over.txt");
  expect(rOver.isBinary).toBe(false);
  expect(rOver.exceedsSizeLimit).toBe(false);
  expect(rOver.byteLen).toBe(INLINE_LIMIT + 1);
  expect(rOver.content ?? null).toBeNull();
  expect(typeof rOver.contentBlobId === "string" && rOver.contentBlobId.startsWith("ws-")).toBe(true);
  const rawOver = await host.readBlob(rOver.contentBlobId);
  expect(rawOver.status).toBe(200);
  expect(sha256(Buffer.from(rawOver.bytesB64, "base64"))).toBe(sha256(Buffer.from(sidebandOver, "utf8")));

  const rEscape = await readHost("escape-heavy.txt");
  expect(rEscape.isBinary).toBe(false);
  expect(rEscape.exceedsSizeLimit).toBe(false);
  expect(rEscape.byteLen).toBe(INLINE_LIMIT - 16);
  // 合计字节虽未超 128 KiB，但 JSON 序列化超出单帧预算时宿主必须改走旁路且不得触发 wireFailure
  expect(rEscape.content ?? null).toBeNull();
  expect(typeof rEscape.contentBlobId === "string" && rEscape.contentBlobId.startsWith("ws-")).toBe(true);
  const rawEscape = await host.readBlob(rEscape.contentBlobId);
  expect(rawEscape.status).toBe(200);
  expect(sha256(Buffer.from(rawEscape.bytesB64, "base64"))).toBe(sha256(Buffer.from(escapeHeavy, "utf8")));

  const rLimitExact = await readHost("limit-exact.txt");
  expect(rLimitExact.isBinary).toBe(false);
  expect(rLimitExact.exceedsSizeLimit).toBe(false);
  expect(rLimitExact.byteLen).toBe(FILE_LIMIT);
  expect(rLimitExact.content ?? null).toBeNull();
  expect(typeof rLimitExact.contentBlobId === "string" && rLimitExact.contentBlobId.startsWith("ws-")).toBe(true);

  const rLimitOver = await readHost("limit-over.txt");
  expect(rLimitOver.isBinary).toBe(false);
  expect(rLimitOver.exceedsSizeLimit).toBe(true);
  expect(rLimitOver.byteLen).toBe(FILE_LIMIT + 1);
  expect(rLimitOver.content ?? null).toBeNull();
  expect(rLimitOver.contentBlobId ?? null).toBeNull();

  const rBin = await readHost("sample.bin");
  expect(rBin.isBinary).toBe(true);
  expect(rBin.exceedsSizeLimit).toBe(false);
  expect(rBin.content ?? null).toBeNull();
  expect(rBin.contentBlobId ?? null).toBeNull();

  // 2) 核实 Vue 生产前端对真实宿主内联与真实旁路分片（read_blob Range）的端到端消费行为
  await host.openSession("ws-budget");
  await button(page, "文件").click();
  const stage = page.locator(".stage");
  await expect(stage).toContainText("inline-exact.txt");

  // 128 KiB 恰好上限内联直接呈现（零旁路读取）
  await button(stage, "inline-exact.txt").click();
  await expect(stage.locator(".code")).toContainText("bbbbbbbb");
  expect(host.blobReads).toHaveLength(0);
  await page.keyboard.press("Escape");

  // 128 KiB + 1 走真实旁路单段读取，验证 Vue 真实发 Range 请求且渲染首尾标记
  const readsBeforeOver = host.blobReads.length;
  await button(stage, "sideband-over.txt").click();
  await expect(stage.locator(".code")).toContainText("SIDEBAND-START-LINE");
  await expect(stage.locator(".code")).toContainText("SIDEBAND-END-海-128K");
  const overReads = host.blobReads.slice(readsBeforeOver);
  expect(overReads.length).toBeGreaterThanOrEqual(1);
  expect(overReads[0].blobId.startsWith("ws-")).toBe(true);
  expect(overReads[0].status).toBe(206);
  expect(overReads[0].byteLen).toBe(INLINE_LIMIT + 1);
  await page.keyboard.press("Escape");

  // 高转义超帧文件走真实旁路读取并完整呈现
  const readsBeforeEscape = host.blobReads.length;
  await button(stage, "escape-heavy.txt").click();
  await expect(stage.locator(".code")).toContainText("ESCAPE-HEAD");
  await expect(stage.locator(".code")).toContainText("ESCAPE-TAIL");
  const escapeReads = host.blobReads.slice(readsBeforeEscape);
  expect(escapeReads.length).toBeGreaterThanOrEqual(1);
  expect(escapeReads[0].status).toBe(206);
  expect(escapeReads[0].byteLen).toBe(INLINE_LIMIT - 16);
  await page.keyboard.press("Escape");

  // 512 KiB 恰好上限走真实双段 256 KiB Range 读取，验证跨分片多字节 UTF-8 与末尾完整还原
  const readsBefore512 = host.blobReads.length;
  await button(stage, "limit-exact.txt").click();
  await expect(stage.locator(".code")).toContainText("L512-HEAD");
  const exact512Reads = host.blobReads.slice(readsBefore512);
  expect(exact512Reads.length).toBe(2);
  expect(exact512Reads.map(r => r.range)).toEqual([
    `bytes=0-${256 * KIB - 1}`,
    `bytes=${256 * KIB}-${FILE_LIMIT - 1}`,
  ]);
  expect(exact512Reads.every(r => r.status === 206 && r.byteLen === 256 * KIB)).toBe(true);
  await button(stage, "页内搜索").click();
  const findInput = page.getByLabel("查找代码");
  await findInput.fill(chunkMark);
  await expect(stage.locator(".code mark")).toHaveText(chunkMark);
  await findInput.fill("L512-TAIL-END");
  await expect(stage.locator(".code mark")).toHaveText("L512-TAIL-END");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  // 超 512 KiB 只读拦截提示（零旁路读取）
  const readsBeforeReject = host.blobReads.length;
  await button(stage, "limit-over.txt").click();
  await expect(stage).toContainText("文件超过 512 KiB");
  expect(host.blobReads.length).toBe(readsBeforeReject);
  await page.keyboard.press("Escape");

  // 二进制只读拦截提示（零旁路读取）
  await button(stage, "sample.bin").click();
  await expect(stage).toContainText("无法预览二进制文件");
  expect(host.blobReads.length).toBe(readsBeforeReject);
  await page.keyboard.press("Escape");

  // 清单已列出后从磁盘删除该文件，点击读取应收到宿主拒绝并呈现可读提示
  rmSync(join(workspace, "removed-later.txt"), { force: true });
  await button(stage, "removed-later.txt").click();
  await expect(stage.getByRole("alert")).toBeVisible();

  // 全程未发写命令、零驱动进程启动、无控制帧超限错误
  expect(host.writes()).toEqual([]);
  expect(host.driver()).toEqual([]);
  expect(host.failure).toBeUndefined();
});

test("WKBN-036 真实宿主冷态挂流/聚焦/键入/归档恢复零预热零进程与新建表单按需探测分阶段归因", async ({ page, host }) => {
  await host.openCold({
    createSession: true,
    title: "cold-zero",
    expectMaxDriverPids: 1,
    expectZeroDriverCalls: true,
  });
  await host.openSession("cold-zero");

  const input = page.getByLabel("消息正文", { exact: true });
  await expect(input).toBeVisible();

  // 阶段 1：冷态打开、冷态主动挂流、程序聚焦、Tab、点击、键入草稿、工作区详情 -> 全程 0 驱动进程、0 预热、0 写入
  expect(host.subscriptions).toBe(0);
  expect(host.driverPids()).toEqual([]);

  await button(page, "工作区详情").click();
  await expect(page.getByRole("dialog", { name: "工作区详情" })).toBeVisible();
  await button(page, "跟随").click();
  await expect.poll(() => host.subscriptions).toBe(1);
  await page.keyboard.press("Escape");
  expect(host.driverPids()).toEqual([]);
  expect(host.calls.some(c => c.action === "session_prewarm")).toBe(false);

  await input.focus();
  expect(host.driverPids()).toEqual([]);
  await page.keyboard.press("Tab");
  expect(host.driverPids()).toEqual([]);
  await input.click();
  expect(host.driverPids()).toEqual([]);
  await input.fill("cold draft without driver launch");
  await expect(input).toHaveValue("cold draft without driver launch");
  expect(host.driverPids()).toEqual([]);
  expect(host.calls.some(c => c.action === "session_prewarm" || c.action === "harness_config_list")).toBe(false);
  expect(host.writes()).toEqual([]);
  expect(host.driver()).toEqual([]);

  // 阶段 2：归档禁发 -> 确认恢复后回到活动列表且不自动重读正文 -> 重选后恢复输入权限（全程仍 0 驱动进程）
  await host.command("session_archive", { sessionId: host.session, archived: true, cleanupWorktree: false });
  await button(page, "归档").click();
  await button(page, "cold-zero").click();
  await expect(button(page, "恢复会话")).toBeVisible();
  await expect(page.getByLabel("消息正文", { exact: true })).toHaveCount(0);
  expect(host.driverPids()).toEqual([]);

  await button(page, "恢复会话").click();
  await button(page, "确认恢复会话").click();
  // 恢复后自动切回活动列表、该会话重回活动列表可见、选中清空（遵循未选不自动读正文规格）
  await expect(page.getByText("选择会话查看历史快照", { exact: true })).toBeVisible();
  await expect(button(page, "cold-zero")).toBeVisible();
  const archiveCalls = host.calls.filter(c => c.action === "session_archive");
  expect(archiveCalls).toHaveLength(1);
  expect(archiveCalls[0].payload).toMatchObject({
    sessionId: host.session,
    archived: false,
    cleanupWorktree: false,
  });
  expect(host.driverPids()).toEqual([]);

  // 重选已恢复会话：输入框重新按权限开放，仍保持 0 驱动进程、0 预热、0 写入
  await host.openSession("cold-zero");
  await expect(page.getByLabel("消息正文", { exact: true })).toBeVisible();
  await page.getByLabel("消息正文", { exact: true }).fill("reopened after restore");
  await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("reopened after restore");
  expect(host.driverPids()).toEqual([]);
  expect(host.calls.some(c => c.action === "session_prewarm" || c.action === "session_create")).toBe(false);
  expect(host.writes()).toEqual([]);
  expect(host.driver()).toEqual([]);

  // 阶段 3：打开「新建会话」表单再取消 -> 仅按需发 harness_config_list 做只读能力探测，绝无预热/建会话/写入/回合
  expect(host.calls.filter(c => c.action === "harness_config_list")).toHaveLength(0);
  await button(page, "新建会话").click();
  await expect(page.getByRole("dialog", { name: "新建会话" })).toBeVisible();
  await expect.poll(() => host.calls.filter(c => c.action === "harness_config_list").length).toBe(1);
  await button(page, "取消").click();
  await expect(page.getByRole("dialog", { name: "新建会话" })).toHaveCount(0);

  const pidsAfterFirstNew = host.driverPids();
  // Codex SharedServer 在 harness_config_list 首次按需探测 model/list 时拉起 1 个共享守护，不建会话、不发回合
  expect(pidsAfterFirstNew.length).toBeLessThanOrEqual(1);
  expect(host.calls.some(c => c.action === "session_prewarm" || c.action === "session_create")).toBe(false);
  expect(host.calls.some(c => c.action === "external_sessions_list")).toBe(false);
  expect(host.writes()).toEqual([]);
  expect(host.driver()).toEqual([]);

  // 再次打开「新建会话」再取消：命中同世代单飞能力缓存，不再额外拉起新驱动进程
  await button(page, "新建会话").click();
  await expect(page.getByRole("dialog", { name: "新建会话" })).toBeVisible();
  await button(page, "取消").click();
  expect(host.driverPids()).toEqual(pidsAfterFirstNew);
  expect(host.calls.some(c => c.action === "session_prewarm" || c.action === "session_create")).toBe(false);
  expect(host.writes()).toEqual([]);
  expect(host.driver()).toEqual([]);
});
