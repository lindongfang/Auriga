import { defineConfig } from "@playwright/test";
import base from "./playwright.config";

function serve(port: number, mode: "production" | "preview") {
  return {
    command: `npx vite preview --config vite.vue.config.ts --mode ${mode} --host 127.0.0.1 --port ${port} --strictPort`,
    cwd: "./apps/desktop",
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: false,
    timeout: 30_000,
  };
}

const candidate = serve(4175, "production");
export default defineConfig({
  ...base,
  testMatch: "**/vue-*.spec.ts",
  testIgnore: [],
  outputDir: "test-results/vue",
  workers: process.env["CI"] ? "50%" : 4,
  use: { ...base.use, baseURL: candidate.url },
  webServer: [candidate, serve(4176, "preview")],
});
