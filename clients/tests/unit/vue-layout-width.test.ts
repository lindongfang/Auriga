import { expect, it } from "vitest";
import { sizes } from "../../apps/desktop/vue/shell/layout/sizing";

it("D-08 宽窗协作区上限 700，审阅默认 660，侧栏保持 240 至 360", () => {
  expect(sizes(1800, 264, 660, true, true)).toMatchObject({ side: 264, panel: 660, maxRight: 700 });
  expect(sizes(1800, 500, 900, true, true)).toMatchObject({ side: 360, panel: 700 });
  expect(sizes(1800, 200, 100, true, true)).toMatchObject({ side: 240, panel: 260 });
});

it("D-08 缩窗后按可用空间限宽，保留主区，抽屉不覆盖轨道", () => {
  const at = (width: number) => sizes(width, 360, 700, true, true);
  for (const width of [1140, 1280, 1500, 1800]) {
    const { side, panel, dockRight } = at(width);
    expect(dockRight).toBe(true);
    expect(width - side - panel - 88 - 2).toBeGreaterThanOrEqual(480);
    expect(panel).toBeGreaterThanOrEqual(260);
    expect(panel).toBeLessThanOrEqual(700);
  }
  for (const [width, rail] of [[1139, 88], [808, 88], [767, 78], [639, 42], [390, 42]] as const) {
    expect(at(width)).toMatchObject({ dockRight: false, panel: Math.min(width - rail, 700) });
  }
  expect(at(1800)).toMatchObject({ side: 360, panel: 700 });
});
