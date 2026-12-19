import { defineConfig, devices } from "@playwright/test";

function serve(port: number, mode: "production" | "preview" | "dev-preview") {
  const action = mode === "dev-preview" ? "--mode preview" : `preview --mode ${mode}`;
  return {
    command: `node ../../node_modules/vite/bin/vite.js ${action} --host 127.0.0.1 --port ${port} --strictPort`,
    cwd: "./apps/desktop",
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: false,
    timeout: 30_000,
  };
}

const production = serve(4175, "production");
export default defineConfig({
  testDir: "./tests/e2e",
  outputDir: "test-results/vue",
  fullyParallel: true,
  workers: process.env["CI"] ? "50%" : 4,
  forbidOnly: !!process.env["CI"],
  retries: process.env["CI"] ? 1 : 0,
  reporter: "list",
  use: {
    baseURL: production.url,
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
  webServer: [production, serve(4176, "preview"), serve(4177, "dev-preview")],
});
