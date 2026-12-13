/**
 * WKBN-025（代码/Diff 引擎与零 innerHTML 片段合成部分）：
 * 覆盖 CRLF/枚举归一化、前后缀裁剪与超 DP 预算大文件防卡死降级、Split 配对、行内词级 Diff、
 * >5 行上下文折叠、Unified Diff 解析（含非 L1 起始 Hunk 真实行号保真）、
 * 严格新版正整数闭区间坐标格式化/拒绝旧版坐标、以及三层结构化高亮片段无损切分。
 */

import { describe, expect, test } from "vitest";
import {
  MAX_LCS_DP_CELLS,
  clampLineSelectionToLines,
  computeDiffStatBlocks,
  computeIntralineWordDiff,
  computeLineDiff,
  computeNextLineSelection,
  computeSplitDiffPairs,
  foldSplitContext,
  formatLineRangeRef,
  hasFoldableSplitContext,
  normalizeFileChangeKind,
  normalizeLineEndings,
  parseLineRefSpec,
  parseUnifiedDiffToSplitModel,
  toSourceCodeLines,
} from "../../apps/desktop-workbench/src/components/code/diff-engine.js";
import {
  buildRenderedCodeSegments,
  countSearchHitsInLines,
  getFileLanguageLabel,
  inferHighlightLanguage,
} from "../../apps/desktop-workbench/src/components/code/highlight-segments.js";

describe("code/diff-engine — 行级 LCS、词级差异、上下文折叠与快照解析", () => {
  test("CRLF 与孤立 CR 换行归一化及双协议枚举归一", () => {
    expect(normalizeLineEndings("a\r\nb\rc\n")).toBe("a\nb\nc\n");
    const lines = toSourceCodeLines("first\r\nsecond\rthird\r\n");
    expect(lines).toEqual([
      { lineNumber: 1, text: "first" },
      { lineNumber: 2, text: "second" },
      { lineNumber: 3, text: "third" },
    ]);

    expect(normalizeFileChangeKind("added")).toBe("added");
    expect(normalizeFileChangeKind("add")).toBe("added");
    expect(normalizeFileChangeKind("modified")).toBe("modified");
    expect(normalizeFileChangeKind("update")).toBe("modified");
    expect(normalizeFileChangeKind("deleted")).toBe("deleted");
    expect(normalizeFileChangeKind("delete")).toBe("deleted");
    expect(normalizeFileChangeKind("unknown")).toBeNull();
    expect(normalizeFileChangeKind(null)).toBeNull();
  });

  test("精确 LCS、Split 配对与行内词级差异拆分", () => {
    const base = [
      "import { a } from './x';",
      "const version = 1;",
      "const unchanged = true;",
      "return version;",
    ].join("\r\n");
    const cur = [
      "import { a } from './x';",
      "const version = 2;",
      "const unchanged = true;",
      "const addedLine = 'ok';",
      "return version;",
    ].join("\n");

    const rows = computeLineDiff(base, cur, "modified");
    expect(rows.map((r) => r.type)).toEqual(["ctx", "del", "add", "ctx", "add", "ctx"]);

    const pairs = computeSplitDiffPairs(rows);
    expect(pairs).toHaveLength(5);
    expect(pairs[1]?.changeBlockIdx).toBe(0);
    expect(pairs[1]?.left?.text).toBe("const version = 1;");
    expect(pairs[1]?.right?.text).toBe("const version = 2;");
    expect(pairs[1]?.leftWordSegments).toEqual([
      { kind: "same", text: "const version = " },
      { kind: "del", text: "1" },
      { kind: "same", text: ";" },
    ]);
    expect(pairs[1]?.rightWordSegments).toEqual([
      { kind: "same", text: "const version = " },
      { kind: "add", text: "2" },
      { kind: "same", text: ";" },
    ]);

    // 整行无公共前后缀退化为纯同色，避免碎裂。
    const fullReplace = computeIntralineWordDiff("foo", "bar");
    expect(fullReplace.oldSegments).toEqual([{ kind: "same", text: "foo" }]);
    expect(fullReplace.newSegments).toEqual([{ kind: "same", text: "bar" }]);
  });

  test("大文件超出 MAX_LCS_DP_CELLS 预算时走前后缀裁剪与锚点平滑降级不卡死、不丢行", () => {
    // 构造中段 > 1300 x 1300 (> 1_500_000) 且带首尾公共行与中间唯一锚点的文件。
    const prefix = ["// header-1", "// header-2"];
    const suffix = ["// footer-1"];
    const midA: string[] = [];
    const midB: string[] = [];
    for (let i = 0; i < 1400; i += 1) {
      if (i === 700) {
        midA.push("export const SHARED_ANCHOR = 700;");
        midB.push("export const SHARED_ANCHOR = 700;");
      } else {
        midA.push(`const oldLine_${i} = ${i};`);
        midB.push(`const newLine_${i} = ${i + 1};`);
      }
    }
    expect(midA.length * midB.length).toBeGreaterThan(MAX_LCS_DP_CELLS);

    const startMs = Date.now();
    const rows = computeLineDiff(
      [...prefix, ...midA, ...suffix].join("\n"),
      [...prefix, ...midB, ...suffix].join("\n"),
      "modified",
    );
    const elapsedMs = Date.now() - startMs;

    expect(elapsedMs).toBeLessThan(1000);
    // 验证旧行与新行 100% 完整保留无丢失。
    const reconstructedOld = rows
      .filter((r) => r.type === "ctx" || r.type === "del")
      .map((r) => r.text);
    const reconstructedNew = rows
      .filter((r) => r.type === "ctx" || r.type === "add")
      .map((r) => r.text);
    expect(reconstructedOld).toEqual([...prefix, ...midA, ...suffix]);
    expect(reconstructedNew).toEqual([...prefix, ...midB, ...suffix]);
    // 锚点行被识别为 ctx。
    expect(
      rows.some((r) => r.type === "ctx" && r.text === "export const SHARED_ANCHOR = 700;"),
    ).toBe(true);
  });

  test("连续 >5 行未修改上下文自动折叠，携带作用域签名并支持单块/全量展开", () => {
    const baseLines = [
      "export function demoWorkflow() {",
      "  const a = 1;",
      "  const c1 = 1;",
      "  const c2 = 2;",
      "  const c3 = 3;",
      "  const c4 = 4;",
      "  const c5 = 5;",
      "  const c6 = 6;",
      "  const c7 = 7;",
      "  const c8 = 8;",
      "  return a;",
      "}",
    ];
    const curLines = [...baseLines];
    curLines[1] = "  const a = 2;";
    curLines[10] = "  return a + 1;";

    const pairs = computeSplitDiffPairs(
      computeLineDiff(baseLines.join("\n"), curLines.join("\n"), "modified"),
    );
    expect(hasFoldableSplitContext(pairs)).toBe(true);

    const collapsed = foldSplitContext(pairs, {
      fileKey: "src/demo.ts",
      expandAll: false,
      searchActive: false,
      expandedHunkKeys: {},
    });
    const foldMarker = collapsed.find((s) => s.kind === "hunk_fold");
    expect(foldMarker).toBeDefined();
    if (foldMarker && foldMarker.kind === "hunk_fold") {
      expect(foldMarker.expanded).toBe(false);
      expect(foldMarker.hiddenCount).toBe(4);
      expect(foldMarker.scopeSignature).toContain("export function demoWorkflow()");

      const expandedSingle = foldSplitContext(pairs, {
        fileKey: "src/demo.ts",
        expandAll: false,
        searchActive: false,
        expandedHunkKeys: { [foldMarker.key]: true },
      });
      expect(
        expandedSingle.filter((s) => s.kind === "pair").length,
      ).toBe(pairs.length);
    }

    const searchExpanded = foldSplitContext(pairs, {
      fileKey: "src/demo.ts",
      expandAll: false,
      searchActive: true,
      expandedHunkKeys: {},
    });
    expect(searchExpanded.every((s) => s.kind === "pair")).toBe(true);
  });

  test("Unified Diff 解析保留非 L1 起始 Hunk 的真实 newLineNumber 且支持降级预览", () => {
    const patch = [
      "--- a/src/service.ts",
      "+++ b/src/service.ts",
      "@@ -120,4 +120,5 @@ export function handleTask() {",
      "   const ready = true;",
      "-  const limit = 10;",
      "+  const limit = 20;",
      "+  const strict = true;",
      "   return limit;",
      "\\ No newline at end of file",
    ].join("\n");

    const model = parseUnifiedDiffToSplitModel(patch, "update");
    expect(model.isFallbackPreview).toBe(false);
    expect(model.additions).toBe(2);
    expect(model.deletions).toBe(1);
    expect(model.newLines).toEqual([
      { lineNumber: 120, text: "  const ready = true;" },
      { lineNumber: 121, text: "  const limit = 20;" },
      { lineNumber: 122, text: "  const strict = true;" },
      { lineNumber: 123, text: "  return limit;" },
    ]);
    // 验证删除行记录真实旧行号 121 且无新行号。
    const delRow = model.diffRows.find((r) => r.type === "del");
    expect(delRow?.oldLineNumber).toBe(121);
    expect(delRow?.newLineNumber).toBeNull();
    // 基于快照行号可精确格式化为 @src/service.ts:L121-L122。
    expect(
      formatLineRangeRef("src/service.ts", model.newLines[1]!.lineNumber, model.newLines[2]!.lineNumber),
    ).toBe("@src/service.ts:L121-L122");

    // 无标准 Hunk 头的纯摘要文本平滑降级为只读预览（isFallbackPreview: true）。
    const fallback = parseUnifiedDiffToSplitModel("line one\nline two", "add");
    expect(fallback.isFallbackPreview).toBe(true);
    expect(fallback.additions).toBe(2);
    expect(fallback.newLines).toEqual([
      { lineNumber: 1, text: "line one" },
      { lineNumber: 2, text: "line two" },
    ]);
  });

  test("新版行号闭区间格式化与非法/旧版坐标拒绝", () => {
    expect(formatLineRangeRef("src/app.ts", 12)).toBe("@src/app.ts:L12");
    expect(formatLineRangeRef("src/app.ts", 21, 12)).toBe("@src/app.ts:L12-L21");
    expect(() => formatLineRangeRef("src/app.ts", 0, 5)).toThrow();
    expect(() => formatLineRangeRef("src/app.ts", -3, 2)).toThrow();
    expect(() => formatLineRangeRef("src/app.ts", 1.5, 2)).toThrow();

    expect(parseLineRefSpec("@src/app.ts:L25-L10")).toEqual({
      path: "src/app.ts",
      start: 10,
      end: 25,
      suffix: ":L10-L25",
      formatted: "@src/app.ts:L10-L25",
    });
    expect(parseLineRefSpec("@src/old:L2")).toMatchObject({ path: "src/old", start: 2, end: 2 });
    expect(parseLineRefSpec("@old:src/app.ts:L10")).toBeNull();
    expect(parseLineRefSpec("old:src/app.ts:L10")).toBeNull();
    expect(parseLineRefSpec("src/app.ts:L0")).toBeNull();
    expect(parseLineRefSpec("src/app.ts:L-5")).toBeNull();
  });

  test("5 格 DiffStatMeter 比例计算、再次单击同一单行取消选区与行号区间钳位", () => {
    expect(computeDiffStatBlocks(0, 0)).toEqual([]);
    expect(computeDiffStatBlocks(8, 0)).toEqual(["add", "add", "add", "add", "add"]);
    expect(computeDiffStatBlocks(0, 5)).toEqual(["del", "del", "del", "del", "del"]);
    expect(computeDiffStatBlocks(1, 99)).toEqual(["add", "del", "del", "del", "del"]);
    expect(computeDiffStatBlocks(99, 1)).toEqual(["add", "add", "add", "add", "del"]);
    expect(computeDiffStatBlocks(3, 2)).toEqual(["add", "add", "add", "del", "del"]);

    // 单击选单行 -> Shift 连选 -> 再次单击单行取消选区
    const sel1 = computeNextLineSelection({ start: null, end: null }, null, 12, false);
    expect(sel1).toEqual({ anchor: 12, range: { start: 12, end: 12 } });
    const selToggleOff = computeNextLineSelection(sel1.range, sel1.anchor, 12, false);
    expect(selToggleOff).toEqual({ anchor: null, range: { start: null, end: null } });

    const selExpand = computeNextLineSelection(sel1.range, sel1.anchor, 8, true);
    expect(selExpand).toEqual({ anchor: 12, range: { start: 8, end: 12 } });
    // 多行选区状态下非 Shift 单击其中一行重新聚焦单行而非清空
    const selNarrow = computeNextLineSelection(selExpand.range, selExpand.anchor, 8, false);
    expect(selNarrow).toEqual({ anchor: 8, range: { start: 8, end: 8 } });

    const sampleLines = toSourceCodeLines("l1\nl2\nl3\nl4\nl5\n");
    expect(clampLineSelectionToLines({ start: 2, end: 4 }, sampleLines)).toEqual({
      start: 2,
      end: 4,
    });
    expect(clampLineSelectionToLines({ start: 20, end: 2 }, sampleLines)).toEqual({
      start: 2,
      end: 5,
    });
    expect(clampLineSelectionToLines({ start: 1, end: 3 }, [])).toEqual({
      start: null,
      end: null,
    });
  });
});

describe("code/highlight-segments — 零 innerHTML 三层代码片段合成", () => {
  test("词法着色 + 词级 Diff + 大小写不敏感搜索高亮无损切分与全局序号递增", () => {
    const xssLine = 'const badge = "<script>window.__aurigaXss=99</script>"; // badge note';
    const res1 = buildRenderedCodeSegments({
      line: xssLine,
      filePath: "src/sample.ts",
      wordSegments: [
        { kind: "same", text: 'const ' },
        { kind: "add", text: 'badge' },
        { kind: "same", text: ' = "<script>window.__aurigaXss=99</script>"; // badge note' },
      ],
      searchQuery: "BADGE",
      startSearchHitIndex: 0,
    });

    expect(res1.segments.map((s) => s.text).join("")).toBe(xssLine);
    expect(res1.nextSearchHitIndex).toBe(2);
    expect(res1.segments.some((s) => s.syntaxKind === "kw" && s.text === "const")).toBe(true);
    expect(
      res1.segments.some(
        (s) => s.wordDiffKind === "add" && s.searchHitIndex === 0 && s.text === "badge",
      ),
    ).toBe(true);
    expect(
      res1.segments.some(
        (s) => s.syntaxKind === "cmt" && s.searchHitIndex === 1 && s.text === "badge",
      ),
    ).toBe(true);
    // 恶意标签作为纯字符串片段输出，绝不转译为 HTML。
    expect(res1.segments.some((s) => s.text.includes("<script>"))).toBe(true);

    // 跨行搜索计数延续。
    const res2 = buildRenderedCodeSegments({
      line: "return badge;",
      filePath: "src/sample.ts",
      searchQuery: "badge",
      startSearchHitIndex: res1.nextSearchHitIndex,
    });
    expect(res2.nextSearchHitIndex).toBe(3);
    expect(countSearchHitsInLines([xssLine, "return badge;"], "badge")).toBe(3);
    expect(inferHighlightLanguage("crates/host/src/main.rs")).toBe("rs");
    expect(getFileLanguageLabel("styles/inspector.css")).toBe("CSS");
  });
});
