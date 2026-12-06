import { describe, expect, it } from "vitest";
import {
  normalizeFenceLanguage,
  tokenizeCodeLine,
} from "../../apps/desktop-workbench/src/components/markdown/highlight.js";
import {
  parseMarkdownDocument,
  parseSafeInlineNodes,
} from "../../apps/desktop-workbench/src/components/markdown/parser.js";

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
});
