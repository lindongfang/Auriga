import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "./tests/e2e",
  fullyParallel: true,
  workers: process.env["CI"] ? "50%" : 4,
  forbidOnly: !!process.env["CI"],
  retries: process.env["CI"] ? 1 : 0,
  reporter: "list",
  use: {
    baseURL: "http://127.0.0.1:4173",
    trace: "off",
  },
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
    {
      name: "webkit",
      use: { ...devices["Desktop Safari"] },
    },
  ],
  webServer: [{
    command: "npx vite preview --host 127.0.0.1 --port 4173 --strictPort",
    cwd: "./apps/desktop-workbench",
    url: "http://127.0.0.1:4173",
    reuseExistingServer: false,
    timeout: 30_000,
  }, {
    command: "npx vite preview --config vite.vue.config.ts --host 127.0.0.1 --port 4174 --strictPort",
    cwd: "./apps/desktop-workbench",
    url: "http://127.0.0.1:4174/vue.html",
    reuseExistingServer: false,
    timeout: 30_000,
  }, {
    command: "npx vite preview --config vite.candidate.config.ts --host 127.0.0.1 --port 4175 --strictPort",
    cwd: "./apps/desktop-workbench",
    url: "http://127.0.0.1:4175",
    reuseExistingServer: false,
    timeout: 30_000,
  }],
});
