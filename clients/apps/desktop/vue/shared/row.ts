/** 同一主或子时间线内，执行锚点和业务键共同确定一行。 */
export function rowKey(item: { readonly anchorSeq: number; readonly itemKey: string }) {
  return String(item.anchorSeq) + ":" + item.itemKey;
}

/** 补丁更新时按路径保留焦点和展开状态。同一路径的多个变更按出现次序区分。 */
export function keyedFiles<T extends { readonly path?: string | null | undefined }>(files?: readonly T[]) {
  const counts = new Map<string, number>();
  return (files ?? []).map((file, index) => {
    const path = file.path ?? "";
    const occurrence = counts.get(path) ?? 0;
    counts.set(path, occurrence + 1);
    return { file, index, key: String(occurrence) + ":" + path };
  });
}
