// 独立实验副本观察应用桥。交接场景另计客户端回调次数，原生实现和普通构建不变。
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [app, outDir, kind] = process.argv.slice(2);
const require = createRequire(join(app, "package.json"));
const { build } = await import(pathToFileURL(require.resolve("vite")).href);
let installed = 0, transport = 0;
await build({
  configFile: join(app, "vite.vue.config.ts"),
  mode: "production",
  logLevel: "error",
  build: { outDir, emptyOutDir: false },
  plugins: [{
    name: "qa-observe-bridge",
    enforce: "pre",
    transform(code, id) {
      const path = id.replaceAll("\\", "/");
      if (kind === "handover" && path.endsWith("/contract-client/dist/transport.js")) {
        // 只在交接实验中数实际进入业务回调的帧。任一插桩点移动就拒绝生成副本。
        transport++;
        for (const call of ["sub.onUpdate({", "sub.onFrame(frame.frame);"]) {
          assert.equal(code.split(call).length, 2);
          code = code.replace(call, "window.aurigaTestDelivery(frame); " + call);
        }
        return code;
      }
      if (!path.endsWith("/vue/backend/desktop.ts")) return;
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
assert.equal(transport, Number(kind === "handover"));
