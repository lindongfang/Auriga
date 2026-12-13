import base from "./playwright.config.js";
const url="http://127.0.0.1:4186";
export default {
  ...base, testDir: "./tests/host", globalSetup: "./tests/host/build.mjs",
  timeout: 120000, retries: 0, workers: 1, preserveOutput:"never", use:{actionTimeout:10000,...base.use,baseURL:url},
  webServer:{url,command:"node node_modules/vite/bin/vite.js preview apps/desktop-workbench --host 127.0.0.1 --port 4186 --strictPort",reuseExistingServer:false},
};
