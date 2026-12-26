import { posix } from "node:path";
import { compileTemplate, parse } from "vue/compiler-sfc";
import postcss from "postcss";
import ts from "typescript";
import {
  FORBIDDEN_HTML_SINKS, FORBIDDEN_NATIVE_SELECT, FORBIDDEN_TAURI_MARKERS,
  cssReferences, findViolations, moduleReference, scanVendorBranches,
} from "./source-scan.mjs";

const allowed = {
  app: ["runtime", "shell", "features", "actions", "models", "ui", "shared", "backend", "services"],
  runtime: ["backend", "models", "shared"],
  shell: ["features", "models", "ui", "shared"],
  features: ["actions", "models", "ui", "shared"],
  actions: ["models", "backend", "services", "shared"],
  models: ["shared"],
  backend: ["shared"],
  services: ["shared"],
  ui: ["shared"],
  shared: [],
};
const projections = new Set(["extractBlobReferences", "extractToolName", "summarizeLargeOutput",
  "TimelineIndex", "makeSessionKey", "createEmptySessionTimeline", "applyHistoryPage", "applyStreamDelta"]);
const exportsOfContract = new Set(["HelloFrame", "CommandPayload", "SessionTimelineState", "ProjectedTimelineItem"]);
const layer = (path) => path.startsWith("vue/app/runtime/") ? "runtime"
  : path.split("/")[1]?.replace(/^(main.ts|App.vue)$/, "app");

function checkEdge(file, spec, symbols, files, ports, report) {
  if (!spec) {
    report("dynamic");
    return;
  }
  if (file.startsWith("preview/")) {
    const local = spec.startsWith(".") && posix.join(posix.dirname(file), spec.replaceAll("\\", "/")).startsWith("preview/");
    if (spec !== "@auriga/contract-client" && !local) report("preview dependency");
    return;
  }
  if (file === "code/density.ts") {
    if (spec !== "@auriga/contract-client" || !symbols.length ||
        symbols.some(s => !s.type && s.name !== "buildRenderBlocks")) report("density dependency");
    return;
  }
  if (file === "code/diff-engine.ts") {
    if (spec !== "@auriga/contract-client" || !symbols.length ||
        symbols.some(s => !s.type || !["WorkspaceFileChangeKind", "FileDiffChangeKind"].includes(s.name))) {
      report("diff dependency");
    }
    return;
  }
  if (file.startsWith("markdown/") && !/^\.\/(parser|highlight)\.js$/.test(spec)) {
    report("markdown dependency");
    return;
  }
  const from = layer(file);
  if (/^(?:solid-js|@kobalte\/|@solid-primitives\/|vite-plugin-solid)/.test(spec)) {
    report("framework");
    return;
  }
  if (/^(?:vue|pinia)(?:\/|$)|^@vue\//.test(spec)) {
    if (["backend", "actions", "services", "shared", "runtime"].includes(from)) report("framework");
    return;
  }
  if (spec.startsWith("@tauri-apps/")) {
    if (!(from === "backend" || (from === "services" && spec === "@tauri-apps/api/window"))) report("host");
    return;
  }
  if (spec.startsWith("@auriga/contract-client")) {
    if (spec !== "@auriga/contract-client" || (from !== "backend" &&
      (from !== "models" || !symbols.length || symbols.some(({ name, type }) =>
        !projections.has(name) && !(type && exportsOfContract.has(name)))))) report("contract");
    return;
  }
  if (spec === "tailwindcss" && from === "ui") return;
  if (spec === "reka-ui" && from === "ui") return;
  if (spec === "reka-ui") {
    report("ui primitive");
    return;
  }
  const clean = spec.replaceAll("\\", "/").split(/[?#]/)[0];
  const path = posix.normalize(clean.startsWith("@/") ? "vue/" + clean.slice(2)
    : clean.startsWith("/") ? "vue" + clean : posix.join(posix.dirname(file), clean));
  if (/^src\//.test(path)) return report("framework");
  if (/(?:^|\/)src-tauri\//.test(path)) return report("native");
  if (/(?:^|\/)(?:preview|dev|fixtures|__tests__|mock-transport)(?:\/|\.)/.test(path)) return report("preview");
  const base = path.replace(/\.js$/, "");
  const target = [path, base + ".ts", base + ".tsx", base + ".vue", base + "/index.ts", base + "/index.tsx"]
    .find((candidate) => files.has(candidate));
  if (!target) {
    report("unresolved " + spec);
    return;
  }
  if (/^markdown\/(parser|highlight)\.ts$/.test(target)) return target;
  if (target === "code/density.ts" && file.startsWith("vue/features/timeline/")) return target;
  if (target === "code/diff-engine.ts" && (file.startsWith("vue/features/") || from === "models")) return target;

  const to = layer(target);
  if (["shell", "features"].includes(from) && to === "models" && target !== "vue/models/index.ts")
    report("private model");
  if (from !== to && !allowed[from]?.includes(to)) report("layer " + to);
  if (from === "actions" && ["backend", "services"].includes(to) &&
      (!/^vue\/(backend\/api|services\/platform)\/index\.ts$/.test(target) ||
       !symbols.length || symbols.some(({ name }) => !ports.get(target)?.has(name)))) report("raw port");
  if (to === "features" && file.split("/")[2] !== target.split("/")[2] &&
      !/^vue\/features\/[^/]+\/index\.ts$/.test(target)) report("private feature");
  return target;
}

export function inspectSources(files, ports = new Map([["vue/backend/api/index.ts", new Set(["SessionApi", "SystemApi", "NodeApi"])]])) {
  const problems = [];
  const graph = new Map();
  for (const [file, source] of files) {
    const edges = [];
    const sfcTables = new Map();
    const allowVendorIcon = file === "vue/ui/HarnessIcon.vue";
    graph.set(file, edges);
    function block(text, kind, start = 1, templateAst) {
      const report = (message, line = 1) => problems.push(file + ":" + (start + line - 1) + " " + message);
      function edge(spec, symbols, line) {
        const target = checkEdge(file, spec, symbols, files, ports, (reason) => report(reason, line));
        if (target) edges.push({ target, line: start + line - 1 });
      }
      if (kind === "style") {
        const css = postcss.parse(text, { from: file });
        for (const { specifier, line } of cssReferences(css)) edge(specifier, [], line);
        if (!file.startsWith("vue/")) return;
        css.walkRules((rule) => {
          if (/:deep\(|::v-deep/.test(rule.selector)) report("style", rule.source.start.line);
        });
        css.walkDecls(({ prop, value, source }) => {
          if (/backdrop-filter$/i.test(prop) && /\bblur\(/i.test(value)) report("blur", source.start.line);
          if (file === "vue/ui/theme.css") return;
          const color = /^(?:color|background(?:-color)?|.*-color|fill|stroke)$/i.test(prop);
          if (/#[a-f\d]{3,8}\b|\b(?:rgb|hsl|oklch)a?\(/i.test(value) ||
              (color && !/^(?:var\(|currentColor$|transparent$|inherit$|none$)/i.test(value)) ||
              (prop === "z-index" && !value.startsWith("var("))) report("style", source.start.line);
        });
        return;
      }
      const rules = [...FORBIDDEN_HTML_SINKS, ...FORBIDDEN_NATIVE_SELECT, { name: "v-html", re: /\bv-html\b/i }];
      if (file.startsWith("preview/")) rules.push(...FORBIDDEN_TAURI_MARKERS);
      else if (file.startsWith("vue/") && file !== "vue/services/window.ts" && layer(file) !== "backend")
        rules.push({ name: "raw host", re: /__TAURI/ });
      for (const { line, rule } of findViolations(text, rules, file)) report(rule, line);
      if (kind === "template") {
        const compiled = compileTemplate({ source: text, filename: file, id: "scan" });
        if (compiled.errors.length) report("template parse", compiled.errors[0].loc?.start.line ?? 1);
        const bindings = new Map();
        function visitTemplate(node) {
          // 业务区可以画动态进度环，通用图标路径统一由 ui 提供。
          if (["path", "use", "polyline"].includes(node.tag) && !file.startsWith("vue/ui/"))
            report("icon", node.loc.start.line - start + 1);
          for (const prop of node.props || []) {
            if (prop.arg?.isStatic) {
              const name = prop.arg.content.replace(/-(\w)/g, (_, c) => c.toUpperCase());
              bindings.set(name, prop.loc.start.line - start + 1);
            } else if (prop.arg) block(prop.arg.content, "expression", prop.arg.loc.start.line);
            if (prop.exp) block(prop.exp.content, "expression", prop.exp.loc.start.line);
          }
          if (node.content?.content) block(node.content.content, "expression", node.content.loc.start.line);
          for (const child of node.children || []) visitTemplate(child);
        }
        if (templateAst) visitTemplate(templateAst);
        const hits = findViolations(compiled.code, FORBIDDEN_HTML_SINKS);
        for (const rule of new Set(hits.map((hit) => hit.rule))) {
          if (!text.includes(rule)) report(rule + " compiled binding", bindings.get(rule) ?? 1);
        }
        return;
      }
      const ast = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true,
        file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
      const watchers = new Set(["watch", "watchEffect"]);
      for (const node of ast.statements) {
        if (!ts.isImportDeclaration(node) || node.moduleSpecifier.text !== "vue") continue;
        for (const item of node.importClause?.namedBindings?.elements || []) {
          if (watchers.has(item.propertyName?.text)) watchers.add(item.name.text);
        }
      }
      function visit(node) {
        const line = () => ast.getLineAndCharacterOfPosition(node.getStart()).line + 1;
        const ref = moduleReference(node);
        if (ref) edge(ref.specifier, ref.symbols, line());
        if (file === "vue/backend/api/index.ts" && ts.isExportDeclaration(node) &&
            (!ref?.symbols.length || ref.symbols.some(({ name }) => /command|invoke|transport/i.test(name)))) report("raw port", line());
        if (ts.isCallExpression(node)) {
          const fn = node.expression.getText();
          if (file.startsWith("vue/") && watchers.has(fn.split(".").at(-1))) {
            if (/deep\s*:\s*(true|\d+)/.test(node.getText())) report("deep watch", line());
            if (/\b(?:dispatch|invoke|sendCommand|command)\s*\(/.test(node.getText())) report("watch command", line());
          }
        }
        ts.forEachChild(node, visit);
      }
      visit(ast);
      if (file.startsWith("vue/") && !allowVendorIcon) {
        const scanned = scanVendorBranches(ast, kind === "expression" ? sfcTables : undefined);
        for (const [name, table] of scanned.tables) sfcTables.set(name, table);
        for (const hitLine of scanned.lines) report("vendor capability", hitLine);
      }
    }
    if (file.endsWith(".vue")) {
      const { descriptor, errors } = parse(source, { filename: file });
      if (errors.length) problems.push(file + ":" + (errors[0].loc?.start.line ?? 1) + " parse");
      for (const part of [descriptor.script, descriptor.scriptSetup, descriptor.template, ...descriptor.styles]) {
        if (!part) continue;
        if (part.src) problems.push(file + ":" + part.loc.start.line + " external block");
        block(part.content, part.type, part.loc.start.line, part.ast);
      }
    } else block(source, file.endsWith(".css") ? "style" : "script");
  }
  const done = new Set();
  const stack = new Set();
  function walk(file) {
    if (done.has(file)) return;
    stack.add(file);
    for (const { target, line } of graph.get(file) || []) {
      if (stack.has(target)) problems.push(file + ":" + line + " cycle " + [...stack, target].join(" -> "));
      else walk(target);
    }
    stack.delete(file);
    done.add(file);
  }
  for (const file of graph.keys()) walk(file);
  return problems;
}
