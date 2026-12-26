// command 绑定在测试监督端已核实的独立节点本机 Owner 连接上。
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

export async function seed(command, workspacePath, receiptDir) {
  const harnessId = "d18-offline";
  const receipt = resolve(receiptDir, "d18-acp.jsonl");
  writeFileSync(receipt, "", { flag: "wx" });
  const existing = await command("session_list", { includeArchived: true });
  if (existing.sessions.length) throw Error("D18 needs an empty test node");
  const config = await command("harness_config_update", {
    harnessId, enabled: true, source: "declarative_acp", displayName: "D18 offline",
    customProgram: process.execPath, customArgs: [fileURLToPath(new URL("./driver.mjs", import.meta.url)), receipt],
  });
  if (config.harnessId !== harnessId || !config.enabled) throw Error("D18 driver registration failed");

  async function write(title) {
    const { sessionId, generation } = await command("session_create", { workspacePath, harnessId, title });
    await command("session_prompt", { sessionId, text: title, attachmentBlobIds: [] });
    // 只观察本次提交，绝不重发。以落盘字段和回合结束共同判断写入完成。
    const deadline = Date.now() + 30000;
    let kinds;
    for (let wait = 100; Date.now() < deadline; wait = Math.min(wait * 2, 1000)) {
      await delay(wait);
      const { sessions } = await command("session_list", { includeArchived: false });
      const summary = sessions.find(session => session.sessionId === sessionId);
      if (!summary || summary.isRunning) continue;
      const page = await command("session_history_page", { sessionId, generation, turnsPerPage: 1 });
      if (page.hasWriteGap) throw Error("D18 write gap");
      const { items } = page;
      kinds = items.map(item => item.kind);
      if (title === "D18-other") {
        if (items.some(item => item.kind === "assistant_message" && item.text === "d18-isolated")) return sessionId;
      } else if (items.some(item => item.kind === "tool_call" && item.details?.length === 3) &&
        items.some(item => item.kind === "unknown" && item.details?.length === 1)) {
        return sessionId;
      }
    }
    throw Error("D18 write incomplete, kinds " + JSON.stringify(kinds));
  }

  const otherSessionId = await write("D18-other");
  const sessionId = await write("D18-main");
  const events = readFileSync(receipt, "utf8").trim().split("\n").map(line => JSON.parse(line));
  for (const [name, expected] of [["start", 2], ["initialize", 2], ["new", 2], ["prompt", 2], ["completed", 2], ["input", 4]]) {
    if (events.filter(e => e.event === name).length !== expected) throw Error("unexpected D18 " + name + " count");
  }
  return { sessionId, otherSessionId };
}
