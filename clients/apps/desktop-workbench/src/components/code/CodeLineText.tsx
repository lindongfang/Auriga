/**
 * 受控单行片段渲染组件（Rank 2，零 `innerHTML`）：
 * 将 `RenderedCodeSegment[]` 声明式渲染为纯文本 `<span>` / `<mark>` 节点。
 */

import { For, Show } from "solid-js";
import type { SyntaxTokenKind } from "../markdown/highlight.js";
import type { RenderedCodeSegment } from "./highlight-segments.js";

function syntaxClass(kind: SyntaxTokenKind): string {
  switch (kind) {
    case "kw":
      return "insp-tok-kw";
    case "str":
      return "insp-tok-str";
    case "cmt":
      return "insp-tok-cmt";
    case "typ":
      return "insp-tok-typ";
    case "fn":
      return "insp-tok-fn";
    case "num":
      return "insp-tok-num";
    case "prop":
      return "insp-tok-prop";
    case "plain":
    default:
      return "";
  }
}

export interface CodeLineTextProps {
  readonly segments: readonly RenderedCodeSegment[];
  readonly activeSearchHitIndex: number;
}

/** 将预处理后的平铺词法/词级差异/搜索片段安全渲染为纯文本 DOM。 */
export function CodeLineText(props: CodeLineTextProps) {
  return (
    <Show when={props.segments.length > 0} fallback={<span>{" "}</span>}>
      <For each={props.segments}>
        {(seg) => {
          const baseClass = () => {
            const parts: string[] = [];
            const syn = syntaxClass(seg.syntaxKind);
            if (syn) parts.push(syn);
            if (seg.wordDiffKind === "add") parts.push("insp-word-add");
            else if (seg.wordDiffKind === "del") parts.push("insp-word-del");
            return parts.join(" ");
          };
          return (
            <Show
              when={seg.searchHitIndex !== null}
              fallback={<span class={baseClass()}>{seg.text}</span>}
            >
              <mark
                data-search-hit-idx={seg.searchHitIndex ?? 0}
                class={`insp-search-hit ${
                  seg.searchHitIndex === props.activeSearchHitIndex
                    ? "is-current"
                    : ""
                } ${baseClass()}`.trim()}
              >
                {seg.text}
              </mark>
            </Show>
          );
        }}
      </For>
    </Show>
  );
}
