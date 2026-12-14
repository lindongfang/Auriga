/**
 * 受控零原始 HTML 注入的块级 Markdown SolidJS 渲染组件：
 * - 支持 CRLF 归一化与流式未闭合围栏代码实时词法高亮；
 * - 代码块内置「复制代码」按钮，危险协议一律纯文本化；
 * - 严守 `eslint-plugin-solid`：禁止 `props` 解构，列表全部使用 `<For>`。
 */

import { For, Match, Show, Switch, createMemo, createSignal, onCleanup } from "solid-js";
import { Icon } from "../ui/Icon.js";
import type { SyntaxToken } from "./highlight.js";
import {
  parseMarkdownDocument,
  type MarkdownBlockNode,
  type MarkdownInlineNode,
  type MarkdownTableAlignment,
} from "./parser.js";

export interface MarkdownContentProps {
  readonly text: string;
  readonly class?: string | undefined;
  readonly showIcons?: boolean | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
}

function renderInlineNode(node: MarkdownInlineNode) {
  return (
    <Switch>
      <Match when={node.kind === "link" && node}>
        {(link) => (
          <a
            class="tl-safe-link"
            href={link().href}
            target="_blank"
            rel="noopener noreferrer"
          >
            {link().label}
          </a>
        )}
      </Match>
      <Match when={node.kind === "code" && node}>
        {(code) => <code class="tl-inline-code">{code().text}</code>}
      </Match>
      <Match when={node.kind === "strong" && node}>
        {(strong) => <strong>{strong().text}</strong>}
      </Match>
      <Match when={node.kind === "em" && node}>
        {(em) => <em>{em().text}</em>}
      </Match>
      <Match when={node.kind === "text" && node}>
        {(text) => <span>{text().text}</span>}
      </Match>
    </Switch>
  );
}

function tokenClass(token: SyntaxToken): string | undefined {
  return token.kind === "plain" ? undefined : `tok-${token.kind}`;
}

interface CodeFenceCardProps {
  readonly language: string;
  readonly code: string;
  readonly unclosed: boolean;
  readonly tokenizedLines: readonly (readonly SyntaxToken[])[];
  readonly showIcons?: boolean | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
}

function CodeFenceCard(props: CodeFenceCardProps) {
  const [copied, setCopied] = createSignal(false);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;

  onCleanup(() => {
    if (resetTimer !== null) {
      clearTimeout(resetTimer);
    }
  });

  const handleCopy = async () => {
    if (props.onCopyCode) {
      props.onCopyCode(props.code);
    } else if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(props.code);
      } catch {
        // 剪贴板不可用时静默降级，仍展示按钮点击反馈。
      }
    }
    setCopied(true);
    if (resetTimer !== null) {
      clearTimeout(resetTimer);
    }
    resetTimer = setTimeout(() => setCopied(false), 1500);
  };

  const langLabel = () => (props.language ? props.language.toUpperCase() : "CODE");

  return (
    <div
      class="tl-code-card"
      data-unclosed={props.unclosed ? "true" : undefined}
      data-language={props.language || undefined}
    >
      <div class="tl-code-card-header">
        <div class="tl-code-card-meta">
          <span class="tl-code-lang">{langLabel()}</span>
          <Show when={props.unclosed}>
            <span class="tl-code-streaming-badge">流式输出中…</span>
          </Show>
        </div>
        <button
          type="button"
          class="tl-code-copy-btn"
          data-testid="md-copy-code-btn"
          onClick={() => void handleCopy()}
        >
          <Show when={props.showIcons}>
            <Icon name={copied() ? "check" : "copy"} size={12} />
          </Show>
          <span>{copied() ? "已复制" : "复制代码"}</span>
        </button>
      </div>
      <pre class="tl-code-block scroll-region">
        <code data-language={props.language || undefined}>
          <For each={props.tokenizedLines}>
            {(lineTokens, lineIdx) => (
              <>
                {lineIdx() > 0 ? "\n" : null}
                <For each={lineTokens}>
                  {(tok) => (
                    <span class={tokenClass(tok)}>{tok.text}</span>
                  )}
                </For>
              </>
            )}
          </For>
          <Show when={props.unclosed}>
            <span class="tl-streaming-cursor" aria-hidden="true" />
          </Show>
        </code>
      </pre>
    </div>
  );
}

function renderHeading(
  level: 1 | 2 | 3 | 4 | 5 | 6,
  children: readonly MarkdownInlineNode[],
) {
  return (
    <Switch>
      <Match when={level === 1}>
        <h1 class="tl-md-heading tl-md-h1">
          <For each={children}>{(node) => renderInlineNode(node)}</For>
        </h1>
      </Match>
      <Match when={level === 2}>
        <h2 class="tl-md-heading tl-md-h2">
          <For each={children}>{(node) => renderInlineNode(node)}</For>
        </h2>
      </Match>
      <Match when={level === 3}>
        <h3 class="tl-md-heading tl-md-h3">
          <For each={children}>{(node) => renderInlineNode(node)}</For>
        </h3>
      </Match>
      <Match when={level === 4}>
        <h4 class="tl-md-heading tl-md-h4">
          <For each={children}>{(node) => renderInlineNode(node)}</For>
        </h4>
      </Match>
      <Match when={level === 5}>
        <h5 class="tl-md-heading tl-md-h5">
          <For each={children}>{(node) => renderInlineNode(node)}</For>
        </h5>
      </Match>
      <Match when={level === 6}>
        <h6 class="tl-md-heading tl-md-h6">
          <For each={children}>{(node) => renderInlineNode(node)}</For>
        </h6>
      </Match>
    </Switch>
  );
}

interface MarkdownTableProps {
  readonly headers: readonly (readonly MarkdownInlineNode[])[];
  readonly alignments: readonly MarkdownTableAlignment[];
  readonly rows: readonly (readonly (readonly MarkdownInlineNode[])[])[];
}

function MarkdownTable(props: MarkdownTableProps) {
  const alignFor = (colIdx: number): MarkdownTableAlignment =>
    props.alignments[colIdx] ?? null;

  return (
    <div class="md-table-scroll" data-testid="md-table-scroll">
      <table class="md-table">
        <thead>
          <tr>
            <For each={props.headers}>
              {(cellNodes, colIdx) => (
                <th scope="col" data-align={alignFor(colIdx()) ?? undefined}>
                  <For each={cellNodes}>{(node) => renderInlineNode(node)}</For>
                </th>
              )}
            </For>
          </tr>
        </thead>
        <tbody>
          <For each={props.rows}>
            {(rowCells) => (
              <tr>
                <For each={rowCells}>
                  {(cellNodes, colIdx) => (
                    <td data-align={alignFor(colIdx()) ?? undefined}>
                      <For each={cellNodes}>{(node) => renderInlineNode(node)}</For>
                    </td>
                  )}
                </For>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </div>
  );
}

/** 渲染受控结构化 Markdown 文档（零原始 HTML 注入）。 */
export function MarkdownContent(props: MarkdownContentProps) {
  const blocks = createMemo<readonly MarkdownBlockNode[]>(() =>
    parseMarkdownDocument(props.text),
  );

  return (
    <div
      class={props.class ? `tl-md-root ${props.class}` : "tl-md-root"}
    >
      <For each={blocks()}>
        {(block) => (
          <Switch>
            <Match when={block.kind === "code" && block}>
              {(codeBlock) => (
                <CodeFenceCard
                  language={codeBlock().language}
                  code={codeBlock().code}
                  unclosed={codeBlock().unclosed}
                  tokenizedLines={codeBlock().tokenizedLines}
                  showIcons={props.showIcons}
                  onCopyCode={props.onCopyCode}
                />
              )}
            </Match>
            <Match when={block.kind === "heading" && block}>
              {(heading) => renderHeading(heading().level, heading().children)}
            </Match>
            <Match when={block.kind === "blockquote" && block}>
              {(quote) => (
                <blockquote class="tl-md-blockquote">
                  <For each={quote().lines}>
                    {(lineNodes, lineIdx) => (
                      <>
                        {lineIdx() > 0 ? <br /> : null}
                        <For each={lineNodes}>{(node) => renderInlineNode(node)}</For>
                      </>
                    )}
                  </For>
                </blockquote>
              )}
            </Match>
            <Match when={block.kind === "table" && block}>
              {(table) => (
                <MarkdownTable
                  headers={table().headers}
                  alignments={table().alignments}
                  rows={table().rows}
                />
              )}
            </Match>
            <Match when={block.kind === "list" && block}>
              {(list) =>
                list().ordered ? (
                  <ol class="tl-md-list tl-md-list-ordered">
                    <For each={list().items}>
                      {(itemNodes) => (
                        <li>
                          <For each={itemNodes}>{(node) => renderInlineNode(node)}</For>
                        </li>
                      )}
                    </For>
                  </ol>
                ) : (
                  <ul class="tl-md-list tl-md-list-unordered">
                    <For each={list().items}>
                      {(itemNodes) => (
                        <li>
                          <For each={itemNodes}>{(node) => renderInlineNode(node)}</For>
                        </li>
                      )}
                    </For>
                  </ul>
                )
              }
            </Match>
            <Match when={block.kind === "paragraph" && block}>
              {(para) => (
                <p class="tl-paragraph">
                  <For each={para().lines}>
                    {(lineNodes, lineIdx) => (
                      <>
                        {lineIdx() > 0 ? <br /> : null}
                        <For each={lineNodes}>{(node) => renderInlineNode(node)}</For>
                      </>
                    )}
                  </For>
                </p>
              )}
            </Match>
          </Switch>
        )}
      </For>
    </div>
  );
}
