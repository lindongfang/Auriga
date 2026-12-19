import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { isAbsolute, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";
import metadata from "./package.json";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

// 只给默认生产目录留下来源记录，预览和独立观察构建不覆盖它。
function recordWebBuild(): Plugin {
  return {
    name: "auriga-web-build",
    apply: "build",
    enforce: "post",
    writeBundle({ dir }, bundle) {
      if (!dir || resolve(dir) !== here("./dist/web")) return;
      const files = Object.values(bundle);
      const entries = files.filter((file) => file.type === "chunk" && file.isEntry);
      if (entries.length !== 1 || !entries[0]) this.error("桌面生产构建必须恰有一个工作台入口");
      const modules = new Set<string>();
      for (const id of this.getModuleIds()) {
        const path = id.split("?")[0];
        if (path && isAbsolute(path)) {
          modules.add(relative(here("../../"), path).replaceAll("\\", "/"));
        }
      }
      const assets = files.map((file) => {
        const data = file.type === "chunk" ? file.code : file.source;
        return {
          name: file.fileName,
          bytes: Buffer.byteLength(data),
          sha256: createHash("sha256").update(data).digest("hex"),
        };
      }).sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
      const record = {
        format: 1,
        workbench: "vue",
        entry: entries[0].fileName,
        modules: [...modules].sort(),
        assets,
      };
      writeFileSync(here("./dist/web-build.json"), JSON.stringify(record, null, 2) + "\n");
    },
  };
}

export default defineConfig(({ mode }) => {
  const preview = mode === "preview";
  return {
    root: here("./vue"),
    publicDir: false,
    plugins: [vue(), tailwindcss(), !preview && recordWebBuild()],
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
      outDir: here(preview ? "./dist/vue-preview" : "./dist/web"),
      emptyOutDir: true,
    },
  };
});
