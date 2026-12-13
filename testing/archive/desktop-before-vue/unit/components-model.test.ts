import { describe, expect, it } from "vitest";
import {
  createApprovalSubmitGuard,
  formatPermissionOption,
  resolvePermissionOptionHint,
  resolvePermissionOptionTone,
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

  it("resolvePermissionOptionTone 与 resolvePermissionOptionHint 按控制面 kind 分层映射且绝不透出协议枚举", () => {
    expect(resolvePermissionOptionTone("allow_once")).toBe("allow_once");
    expect(resolvePermissionOptionTone(" allow_always ")).toBe("allow_always");
    expect(resolvePermissionOptionTone("REJECT_ONCE")).toBe("reject_once");
    expect(resolvePermissionOptionTone("reject_always")).toBe("reject_always");
    expect(resolvePermissionOptionTone("custom_unknown")).toBe("neutral");
    expect(resolvePermissionOptionTone(null)).toBe("neutral");

    expect(resolvePermissionOptionHint("allow_once")).toBe("仅对本次操作放行");
    expect(resolvePermissionOptionHint("allow_always")).toContain("自动放行");
    expect(resolvePermissionOptionHint("reject_once")).toBe("仅拒绝本次调用");
    expect(resolvePermissionOptionHint("reject_always")).toContain("自动拒绝");
    expect(resolvePermissionOptionHint("unknown")).toBeNull();
    expect(resolvePermissionOptionHint(undefined)).toBeNull();
  });
});
