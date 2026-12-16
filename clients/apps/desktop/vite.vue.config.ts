import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";
import metadata from "./package.json";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

export default defineConfig(({ mode }) => {
  const preview = mode === "preview";
  return {
    root: here("./vue"),
    publicDir: false,
    plugins: [vue(), tailwindcss()],
    define: {
      "import.meta.env.AURIGA_UI_VERSION": JSON.stringify(metadata.version),
      ...(preview && { "window.__TAURI_INTERNALS__": "undefined" }),
    },
    resolve: {
      alias: [
        { find: "@", replacement: here("./vue") },
        ...(preview ? [{
          find: /^@tauri-apps\/api\/(?:core|event|window)$/,
          replacement: here("./preview/bridge.ts"),
        }] : []),
      ],
    },
    server: { watch: { ignored: ["**/src-tauri/**"] } },
    build: {
      target: "es2022",
      outDir: here(preview ? "./dist/vue-preview" : "./dist/vue-candidate"),
      emptyOutDir: true,
    },
  };
});
