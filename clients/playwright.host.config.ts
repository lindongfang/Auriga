import { defineConfig } from "@playwright/test";

// build.mjs 离线编译并核对两个测试程序。现有 host 夹具依赖空白 page，
// 此组直接检测真实节点的 Owner 通道，不启动 Vite，也不计作 Vue 双内核验收。
export default defineConfig({
  testDir: "./tests/host",
  testMatch: "**/frames.spec.mjs",
  globalSetup: "./tests/host/build.mjs",
  outputDir: "test-results/host",
  projects: [{ name: "headless-host", use: { browserName: "chromium" } }],
  workers: 1,
  timeout: 120_000,
  expect: { timeout: 15_000 },
  forbidOnly: true,
  retries: 0,
  preserveOutput: "never",
  reporter: "list",
  use: { trace: "off", screenshot: "off", video: "off" },
});
