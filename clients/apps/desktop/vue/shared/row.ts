/** 同一主或子时间线内，执行锚点和业务键共同确定一行。 */
export function rowKey(item: { readonly anchorSeq: number; readonly itemKey: string }) {
  return String(item.anchorSeq) + ":" + item.itemKey;
}
