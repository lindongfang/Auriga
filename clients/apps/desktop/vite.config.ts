import { resolve } from "node:path";
import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

export default defineConfig({
  plugins: [solid()],
  resolve: {
    alias: {
      "@auriga/contract-client": resolve(__dirname, "../../packages/contract-client/src/index.ts"),
    },
  },
  server: { watch: { ignored: ["**/src-tauri/**"] } },
  build: {
    outDir: "dist/web",
    emptyOutDir: true,
    target: "es2022",
  },
});
