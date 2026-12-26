// 只在独立网页副本中观察宿主桥及交接回调，正式构建记录仅供比对。
import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { createRequire } from "node:module";
import { isAbsolute, join, relative, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { checkPath, digest, equal } from "../../ci/windows/material.mjs";

export const bridgeGroups = ["handover", "files", "paste", "receipts"];

export async function buildBridge(app, outDir, kind, modules) {
  assert.ok(bridgeGroups.includes(kind));
  assert.match(relative(join(app, "dist"), outDir), new RegExp("^qa-" + kind + "-[a-zA-Z0-9]{6}$"));
  checkPath(outDir, true);
  assert.equal(readdirSync(outDir).length, 0);
  const require = createRequire(join(app, "package.json"));
  const { build } = await import(pathToFileURL(require.resolve("vite")).href);
  let installed = 0, transport = 0;
  const { output } = await build({
    configFile: join(app, "vite.config.ts"),
    mode: "production",
    logLevel: "error",
    build: { outDir, emptyOutDir: false },
    plugins: [{
      name: "qa-observe-bridge",
      enforce: "pre",
      configResolved(config) {
        assert.equal(resolve(config.root), join(app, "vue"));
        assert.equal(resolve(config.root, config.build.outDir), outDir);
        assert.equal(config.build.emptyOutDir, false);
      },
      transform(code, id) {
        const path = id.replaceAll("\\", "/");
        if (kind === "handover" && path.endsWith("/contract-client/dist/transport.js")) {
          // 交接实验只数实际进入业务回调的帧。任一插桩点移动就拒绝生成副本。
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
      writeBundle() {
        const actual = new Set();
        for (const id of this.getModuleIds()) {
          const file = id.split("?")[0];
          if (id.startsWith("\0") || !isAbsolute(file)) continue;
          actual.add(relative(resolve(app, "../.."), file).replaceAll("\\", "/"));
        }
        equal([...actual].sort(), modules, "观察组与正式构建的来源模块不一致");
      },
    }],
  });
  assert.equal(installed, 1);
  assert.equal(transport, Number(kind === "handover"));
  return output.map(file => {
    const body = file.type === "chunk" ? file.code : file.source;
    return { name: file.fileName, bytes: Buffer.byteLength(body), sha256: digest(body) };
  }).sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
}
