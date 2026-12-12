import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [vue(), tailwindcss()],
  resolve: { alias: { "@": fileURLToPath(new URL("./vue", import.meta.url)) } },
  publicDir: false,
  server: { open: "/vue.html" },
  build: {
    target: "es2022",
    outDir: "dist/vue-preview",
    rollupOptions: { input: fileURLToPath(new URL("./vue.html", import.meta.url)) },
  },
});
