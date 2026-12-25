export const defaultWidths = { sidebar: 264, stage: 340, review: 660 } as const;

export function sizes(width: number, left: number, right: number, sidebar: boolean, stage: boolean) {
  const dockLeft = width >= 809;
  const dockRight = width >= 1140;
  const maxLeft = Math.min(360, width - 88 - 1 - 480 - (dockRight && stage ? 261 : 0));
  const side = dockLeft ? Math.max(240, Math.min(left, maxLeft)) : Math.min(width - 54, left);
  const maxRight = Math.min(700, width - 88 - 1 - 480 - (sidebar ? side + 1 : 0));
  const rails = width < 640 ? 42 : width < 768 ? 78 : 88;
  const panel = dockRight ? Math.max(260, Math.min(right, maxRight)) : Math.min(width - rails, right);
  return { dockLeft, dockRight, side, panel, maxLeft, maxRight };
}
