import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import process from "node:process";

// 只采用本次 Cargo 构建真正返回的两个可执行文件，不在 PATH 中查找驱动。
export default function build() {
  const target = resolve("../target/verify");
  const driver = "mock_codex_app_server";
  const bridge = "transcript_browser_bridge";
  const artifacts = execFileSync("cargo", [
    "test", "--offline", "--locked", "-p", "auriga-node", "--all-features", "--test", driver,
    "--test", bridge, "--no-run", "--message-format=json-render-diagnostics",
  ], { encoding: "utf8", env: { ...process.env, CARGO_TARGET_DIR: target },
    stdio: ["ignore","pipe","inherit"], maxBuffer: 32 * 1024 * 1024 });
  const records = artifacts.trim().split("\n").map(s => JSON.parse(s));
  for (const [key, name] of [["AURIGA_BROWSER_DRIVER",driver],["AURIGA_BROWSER_BRIDGE",bridge]]) {
    const found = records.find(r => r.reason === "compiler-artifact" && r.target.name === name && r.executable);
    if (!found?.executable.startsWith(resolve(target,"debug/deps",name+"-"))) throw Error("缺少测试程序 " + name);
    process.env[key] = found.executable;
  }
}
