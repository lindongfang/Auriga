import { defineConfig } from "@playwright/test";

const baseURL = "http://127.0.0.1:15175";
export default defineConfig({
  testMatch: "bench-workbench.ts",
  workers: 1,
  timeout: 120_000,
  reporter: "list",
  use: { baseURL, viewport: { width: 1280, height: 800 }, trace: "off" },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    { name: "webkit", use: { browserName: "webkit" } },
  ],
  webServer: {
    command: "npx vite preview --config vite.candidate.config.ts --host 127.0.0.1 --port 15175 --strictPort",
    cwd: "../apps/desktop-workbench",
    url: baseURL,
    reuseExistingServer: false,
  },
});
