import { extractBlobReferences, extractToolName, summarizeLargeOutput } from "@auriga/contract-client";

const SEARCH_TOOL_RE = /检索|搜索|查询|读取|浏览|查找|web|search|fetch|read|grep|glob|find|list|ls|cat|stat|inspect|lookup/i;
const CJK_RE = /[\u3400-\u9fff]/;

export function toolDisplay(text: string) {
  const trimmed = text.trim();
  const rawName = extractToolName(text);
  const name = !trimmed ? "工具调用" : (rawName.length > 72 ? rawName.slice(0, 71) + "…" : rawName);
  const summary = summarizeLargeOutput(text, 7, 1200);
  const resources = extractBlobReferences(text);
  // 若工具原文为空或仅等于单行标题本身且无截断/附件资源，不展开无意义的重复详情框。
  const hasDetail = Boolean(
    trimmed && (trimmed !== rawName || summary.isTruncated || resources.length > 0),
  );
  const isSearch = Boolean(trimmed) && SEARCH_TOOL_RE.test(rawName);
  const isMonoTitle = Boolean(trimmed) && !CJK_RE.test(name);
  return {
    name,
    summary,
    resources,
    hasDetail,
    isSearch,
    isMonoTitle,
  };
}
