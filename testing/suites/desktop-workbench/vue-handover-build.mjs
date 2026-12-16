// 单独编译的时序实验。只给测试副本的应用桥加探针，保持传输与原生实现不变。
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [app, outDir] = process.argv.slice(2);
const require = createRequire(join(app, "package.json"));
const { build } = await import(pathToFileURL(require.resolve("vite")).href);
let installed = 0;
await build({
  configFile: join(app, "vite.vue.config.ts"),
  mode: "production",
  logLevel: "error",
  build: { outDir, emptyOutDir: false },
  plugins: [{
    name: "qa-observe-bridge",
    enforce: "pre",
    transform(code, id) {
      if (!id.replaceAll("\\", "/").endsWith("/vue/backend/desktop.ts")) return;
      installed++;
      const core = "import { invoke, isTauri }";
      const event = "import { listen }";
      assert.ok(code.includes(core) && code.includes(event));
      // 仅包装业务桥对正式 Tauri API 的调用，测试脚本自己的监听和退订不计入。
      return code.replace(core, "import { invoke as shellInvoke, isTauri }")
        .replace(event, "import { listen as shellListen }") +
        "\nconst { invoke, listen } = window.aurigaTestBridge(shellInvoke, shellListen);\n";
    },
  }],
});
assert.equal(installed, 1);
