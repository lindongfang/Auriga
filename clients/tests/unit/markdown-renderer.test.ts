import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  normalizeFenceLanguage,
  tokenizeCodeLine,
} from "../../apps/desktop-workbench/markdown/highlight.js";
import {
  parseMarkdownDocument,
  parseSafeInlineNodes,
} from "../../apps/desktop-workbench/markdown/parser.js";

describe("WP1 零 innerHTML Markdown 解析与 4 语言族词法着色", () => {
  it("支持 CRLF 归一化与标题/列表/引用/行内格式解析", () => {
    const raw = [
      "# 主标题",
      "",
      "> 引用第一行",
      "> 引用第二行",
      "",
      "- 第一项 **加粗** 与 `inline()`",
      "- 第二项 *斜体*",
      "",
      "1. 有序一",
      "2. 有序二",
    ].join("\r\n");

    const blocks = parseMarkdownDocument(raw);
    expect(blocks.map((b) => b.kind)).toEqual([
      "heading",
      "blockquote",
      "list",
      "list",
    ]);
    const h = blocks[0];
    if (h?.kind === "heading") {
      expect(h.level).toBe(1);
      expect(h.children).toEqual([{ kind: "text", text: "主标题" }]);
    }
    const ul = blocks[2];
    if (ul?.kind === "list") {
      expect(ul.ordered).toBe(false);
      expect(ul.items).toHaveLength(2);
      expect(ul.items[0]).toEqual([
        { kind: "text", text: "第一项 " },
        { kind: "strong", text: "加粗" },
        { kind: "text", text: " 与 " },
        { kind: "code", text: "inline()" },
      ]);
    }
  });

  it("支持流式未闭合 fenced 代码块即时识别语言与 Token 着色", () => {
    const streaming = [
      "正在生成代码：",
      "```rust",
      "pub fn build_gate(count: usize) -> bool {",
      '    let label = "ok";',
    ].join("\r\n");

    const blocks = parseMarkdownDocument(streaming);
    expect(blocks).toHaveLength(2);
    expect(blocks[0]?.kind).toBe("paragraph");
    const code = blocks[1];
    expect(code?.kind).toBe("code");
    if (code?.kind === "code") {
      expect(code.language).toBe("rust");
      expect(code.unclosed).toBe(true);
      expect(code.tokenizedLines).toHaveLength(2);
      const firstLine = code.tokenizedLines[0] ?? [];
      expect(firstLine.some((t) => t.kind === "kw" && t.text === "pub")).toBe(true);
      expect(firstLine.some((t) => t.kind === "fn" && t.text === "build_gate")).toBe(true);
      const secondLine = code.tokenizedLines[1] ?? [];
      expect(secondLine.some((t) => t.kind === "str" && t.text === '"ok"')).toBe(true);
    }
  });

  it("Shell 仅对行首或空白后 # 标注释，绝不误伤 URL #fragment", () => {
    expect(normalizeFenceLanguage("bash")).toBe("shell");
    const urlTokens = tokenizeCodeLine(
      "curl https://example.com/docs#section-1 --silent # 获取锚点",
      "bash",
    );
    expect(
      urlTokens.some((t) => t.kind === "cmt" && t.text.includes("#section-1")),
    ).toBe(false);
    expect(
      urlTokens.some((t) => t.kind === "cmt" && t.text === "# 获取锚点"),
    ).toBe(true);
    expect(
      urlTokens.some((t) => t.kind === "prop" && t.text === "--silent"),
    ).toBe(true);
  });

  it("CSS 将 #hex 色值着色为字面量而非注释，正确区分 Python 与 TS/Rust", () => {
    const cssTokens = tokenizeCodeLine(
      "--bg-canvas: #151519; color: #38bdf8cc; /* theme */",
      "css",
    );
    expect(
      cssTokens.some((t) => t.kind === "prop" && t.text === "--bg-canvas"),
    ).toBe(true);
    expect(
      cssTokens.some((t) => t.kind === "num" && t.text === "#151519"),
    ).toBe(true);
    expect(
      cssTokens.some((t) => t.kind === "num" && t.text === "#38bdf8cc"),
    ).toBe(true);
    expect(
      cssTokens.some((t) => t.kind === "cmt" && t.text === "/* theme */"),
    ).toBe(true);

    const pyTokens = tokenizeCodeLine(
      "def verify(item: TimelineItem): # check",
      "python",
    );
    expect(pyTokens.some((t) => t.kind === "kw" && t.text === "def")).toBe(true);
    expect(pyTokens.some((t) => t.kind === "typ" && t.text === "TimelineItem")).toBe(true);
    expect(pyTokens.some((t) => t.kind === "cmt" && t.text === "# check")).toBe(true);
  });

  it("危险协议链接一律降级为不可点击纯文本，仅放行 http(s)://", () => {
    const nodes = parseSafeInlineNodes(
      "安全 [文档](https://example.com/a#b) 危险 [xss](javascript:alert(1)) [d](data:text/html,<script>1</script>) vbscript:msg file:///etc/passwd",
    );
    const links = nodes.filter((n) => n.kind === "link");
    expect(links).toEqual([
      { kind: "link", label: "文档", href: "https://example.com/a#b" },
    ]);
    const textAll = nodes
      .filter((n) => n.kind === "text")
      .map((n) => n.text)
      .join("");
    expect(textAll).toContain("xss (javascript:alert(1))");
    expect(textAll).toContain("d (data:text/html,<script>1</script>)");
    expect(textAll).toContain("vbscript:msg");
    expect(textAll).toContain("file:///etc/passwd");
  });

  it("支持标准 GFM 表格（列对齐、无外边框与 CRLF 归一化）解析", () => {
    const raw = [
      "| 名称 | 居中指标 | 耗时 | 说明 |",
      "| :--- | :---: | ---: | --- |",
      "| **Worker** | `ok` | 12ms | *正常运行* |",
      "无边框首列 | 无边框居中 | 99ms | [文档](https://example.com/guide)",
    ].join("\r\n");

    const blocks = parseMarkdownDocument(raw);
    expect(blocks).toHaveLength(1);
    const table = blocks[0];
    expect(table?.kind).toBe("table");
    if (table?.kind === "table") {
      expect(table.alignments).toEqual(["left", "center", "right", null]);
      expect(table.headers).toEqual([
        [{ kind: "text", text: "名称" }],
        [{ kind: "text", text: "居中指标" }],
        [{ kind: "text", text: "耗时" }],
        [{ kind: "text", text: "说明" }],
      ]);
      expect(table.rows).toHaveLength(2);
      expect(table.rows[0]).toEqual([
        [{ kind: "strong", text: "Worker" }],
        [{ kind: "code", text: "ok" }],
        [{ kind: "text", text: "12ms" }],
        [{ kind: "em", text: "正常运行" }],
      ]);
      expect(table.rows[1]).toEqual([
        [{ kind: "text", text: "无边框首列" }],
        [{ kind: "text", text: "无边框居中" }],
        [{ kind: "text", text: "99ms" }],
        [{ kind: "link", label: "文档", href: "https://example.com/guide" }],
      ]);
    }
  });

  it("支持表格单元格内转义竖线与反斜杠语义，并强制降级危险协议链接", () => {
    const raw = [
      "| 表达式 | 链接 |",
      "| --- | --- |",
      String.raw`| a \| b 与 \\| 分隔 | [XSS](javascript:alert(1)) |`,
      String.raw`| ` + "`x \\| y`" + String.raw` 与 \\\| 保留 | [数据](data:text/html,<script>1</script>) |`,
    ].join("\n");

    const blocks = parseMarkdownDocument(raw);
    expect(blocks).toHaveLength(1);
    const table = blocks[0];
    expect(table?.kind).toBe("table");
    if (table?.kind === "table") {
      // 第 1 行第 2 列中的 `\\|` 是成对反斜杠加真实列分隔符，保持前 2 个反斜杠语义不吞字
      expect(table.rows[0]?.[0]).toEqual([{ kind: "text", text: "a | b 与 \\\\" }]);
      expect(table.rows[0]?.[1]).toEqual([{ kind: "text", text: "分隔" }]);

      // 第 2 行：行内代码里的 `\|` 还原为字面 `|`，`\\\|` 还原为 `\\|` 且不拆列
      expect(table.rows[1]?.[0]).toEqual([
        { kind: "code", text: "x | y" },
        { kind: "text", text: " 与 \\\\| 保留" },
      ]);
      expect(table.rows[1]?.[1]).toEqual([
        { kind: "text", text: "数据 (data:text/html,<script>1</script>)" },
      ]);
    }
  });

  it("列数不齐时按表头列数补齐空单元格或截断多余列", () => {
    const raw = [
      "| A | B | C |",
      "| --- | --- | --- |",
      "| 1 |",
      "| 1 | 2 | 3 | 4 | 5 |",
    ].join("\n");

    const blocks = parseMarkdownDocument(raw);
    const table = blocks[0];
    expect(table?.kind).toBe("table");
    if (table?.kind === "table") {
      expect(table.rows[0]).toEqual([
        [{ kind: "text", text: "1" }],
        [{ kind: "text", text: "" }],
        [{ kind: "text", text: "" }],
      ]);
      expect(table.rows[1]).toEqual([
        [{ kind: "text", text: "1" }],
        [{ kind: "text", text: "2" }],
        [{ kind: "text", text: "3" }],
      ]);
    }
  });

  it("流式输出期未闭合分隔行安全回退为段落，闭合后升级为表格并支持增量追加", () => {
    // 1. 仅表头行 -> 段落
    const step1 = parseMarkdownDocument("| 列1 | 列2 |");
    expect(step1.map((b) => b.kind)).toEqual(["paragraph"]);

    // 2. 分隔行列数不足 -> 段落
    const step2 = parseMarkdownDocument("| 列1 | 列2 |\n| --- |");
    expect(step2.map((b) => b.kind)).toEqual(["paragraph"]);

    // 3. 分隔行尚未打完短横线 -> 段落
    const step3 = parseMarkdownDocument("| 列1 | 列2 |\n| --- | :");
    expect(step3.map((b) => b.kind)).toEqual(["paragraph"]);

    // 4. 分隔行尾部 `|` 尚未闭合并处于流式末行 -> 段落
    const step4 = parseMarkdownDocument("| 列1 | 列2 |\n| --- | ---");
    expect(step4.map((b) => b.kind)).toEqual(["paragraph"]);

    // 5. 分隔行闭合 -> 立即升级为表格（rows 为空）
    const step5 = parseMarkdownDocument("| 列1 | 列2 |\n| :--- | ---: |");
    expect(step5).toHaveLength(1);
    expect(step5[0]?.kind).toBe("table");
    if (step5[0]?.kind === "table") {
      expect(step5[0].alignments).toEqual(["left", "right"]);
      expect(step5[0].rows).toEqual([]);
    }

    // 6. 数据行逐行流式追加（含末行尚未打尾 `|`）
    const step6 = parseMarkdownDocument(
      "| 列1 | 列2 |\n| :--- | ---: |\n| 第1行 | 10ms |\n| 第2行 | 20",
    );
    expect(step6).toHaveLength(1);
    if (step6[0]?.kind === "table") {
      expect(step6[0].rows).toHaveLength(2);
      expect(step6[0].rows[1]).toEqual([
        [{ kind: "text", text: "第2行" }],
        [{ kind: "text", text: "20" }],
      ]);
    }
  });

  it("支持无空行紧邻段落、标题、列表与代码块的表格边界切分", () => {
    const raw = [
      "前导段落说明",
      "| 项 | 值 |",
      "| --- | --- |",
      "| A | 1 |",
      "## 后续标题",
      "- 列表项",
    ].join("\n");

    const blocks = parseMarkdownDocument(raw);
    expect(blocks.map((b) => b.kind)).toEqual([
      "paragraph",
      "table",
      "heading",
      "list",
    ]);
  });

  it("MarkdownText 表格样式遵循零硬编码 #hex、零 backdrop-filter 与三层语义 Token 约束", () => {
    const timelineCssPath = join(
      dirname(fileURLToPath(import.meta.url)),
      "../../apps/desktop-workbench/vue/ui/MarkdownText.vue",
    );
    const stripped = readFileSync(timelineCssPath, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
    expect(stripped).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(stripped).not.toMatch(/backdrop-filter\s*:/i);
    expect(stripped).toContain(".table-wrap");
    expect(stripped).toContain("--divider");
    expect(stripped).toContain("--text-muted");
    expect(stripped).toContain("overflow: auto");
  });

  it("外部回放摘要只保留允许的链接，代码与列表保持结构", () => {
    const blocks = parseMarkdownDocument(
      [
        "## 外部回放摘要",
        "",
        "- 查看 [安全文档](https://example.com/docs)",
        "- 拦截 [危险脚本](javascript:alert(1)) 与 data:text/html,xss",
        "",
        "```ts",
        "const answer = 42;",
        "```",
      ].join("\n"),
    );

    expect(blocks[0]?.kind).toBe("heading");
    expect(blocks[1]?.kind).toBe("list");
    expect(blocks[2]?.kind).toBe("code");
    if (blocks[1]?.kind === "list") {
      expect(blocks[1].items[0]?.some((n) => n.kind === "link")).toBe(true);
      expect(blocks[1].items[1]?.some((n) => n.kind === "link")).toBe(false);
    }
  });
});
