import { describe, expect, it } from "vitest";
import {
  createApprovalSubmitGuard,
  formatPermissionOption,
} from "../../apps/desktop-workbench/src/components/timeline/helpers.js";

describe("WP3 approval & component pure models", () => {
  it("原样映射 PermissionOptionWire 选项并在标签缺失时回退 optionId", () => {
    expect(
      formatPermissionOption({
        optionId: "allow_once",
        optionIdRawJson: '"allow_once"',
        label: "允许一次",
        kind: "allow_once",
        rawJson: "{}",
      }),
    ).toEqual({
      optionId: "allow_once",
      label: "允许一次",
      kind: "allow_once",
      optionIdRawJson: '"allow_once"',
    });

    expect(
      formatPermissionOption({
        optionId: "42",
        optionIdRawJson: "42",
        label: null,
        kind: null,
        rawJson: "{}",
      }),
    ).toEqual({
      optionId: "42",
      label: "42",
      kind: null,
      optionIdRawJson: "42",
    });
  });

  it("createApprovalSubmitGuard 严格防止网络延时期间重复提交", () => {
    const guard = createApprovalSubmitGuard();
    expect(guard.isSubmitting()).toBe(false);
    expect(guard.tryBegin()).toBe(true);
    expect(guard.isSubmitting()).toBe(true);
    expect(guard.tryBegin()).toBe(false);
    guard.finish();
    expect(guard.isSubmitting()).toBe(false);
    expect(guard.tryBegin()).toBe(true);
  });
});
