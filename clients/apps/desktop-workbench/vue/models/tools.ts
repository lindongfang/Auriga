import { extractBlobReferences, extractToolName, summarizeLargeOutput } from "@auriga/contract-client";

export function toolDisplay(text: string) {
  const name = extractToolName(text);
  return {
    name: name.length > 72 ? name.slice(0, 71) + "…" : name,
    summary: summarizeLargeOutput(text, 7, 1200),
    resources: extractBlobReferences(text),
  };
}
