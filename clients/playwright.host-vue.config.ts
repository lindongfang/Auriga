import { defineConfig, devices } from "@playwright/test";

const url = "http://127.0.0.1:4186";
export default defineConfig({
  testDir: "./tests/host",
  testMatch: ["**/vue-edit.spec.mjs", "**/vue-history.spec.mjs", "**/vue-viewport.spec.mjs",
    "**/vue-external.spec.mjs", "**/vue-prompts.spec.mjs", "**/vue-vi040-041-combo.spec.mjs",
    "**/vue-host-workspace.spec.mjs", "**/vue-host-history-lifecycle.spec.mjs", "**/vue-host-external-shell.spec.mjs"],
  // 既有脚本离线编译并核验两个测试程序。仅替代桌面壳，浏览器始终加载生产版 Vue。
  globalSetup: "./tests/host/build.mjs",
  outputDir: "test-results/host-vue",
  workers: 1,
  retries: 0,
  forbidOnly: true,
  timeout: 120_000,
  expect: { timeout: 15_000 },
  preserveOutput: "never",
  reporter: "list",
  use: { baseURL: url, actionTimeout: 15_000, trace: "off", video: "off", screenshot: "off" },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
  ],
  webServer: {
    command: "node ../../node_modules/vite/bin/vite.js preview --mode production --host 127.0.0.1 --port 4186 --strictPort",
    cwd: "./apps/desktop",
    url,
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
