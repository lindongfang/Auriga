import { fileURLToPath } from "node:url";
import metadata from "./package.json";
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

export default defineConfig({
  define: { "import.meta.env.AURIGA_UI_VERSION": JSON.stringify(metadata.version) },
  plugins: [vue(), tailwindcss()],
  publicDir: false,
  resolve: { alias: { "@": here("./vue") } },
  build: { target: "es2022", outDir: here("./dist/web"), emptyOutDir: true },
});
