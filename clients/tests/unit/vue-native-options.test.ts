import { describe, expect, it } from "vitest";
import type { SessionOptionDescriptorWire } from "@auriga/contract-client";
import {
  hasOptions, optionIssue, optionText, prepareOptions, scopedOptions, validOptionValue, type NativeOption,
} from "../../apps/desktop/vue/shared/native-options";

const low = { label: "低", value: "low" };
const high = { label: "高", value: "high", description: null };
const budget: SessionOptionDescriptorWire = {
  key: "budget", label: "预算", scope: "session", description: null, choices: [low, high], defaultValue: "low",
};
const tag: NativeOption = { key: "turn_tag", scope: "turn", label: "标签", choices: [] };
const hidden: NativeOption = { ...tag, key: "future", scope: "unknown" };
const ok = (values = {}) => ({ values, error: "" });
const failure = { values: {}, error: expect.stringContaining("扩展选项") };

describe("IVW-012 原生选项只提交本次显式修改", () => {
  it("空声明不展示，非法声明保留提示入口且不作为选项", () => {
    expect(hasOptions([], "session")).toBe(false);
    expect(hasOptions([tag], "session")).toBe(false);
    expect(hasOptions([budget], "turn")).toBe(false);
    for (const malformed of [[null], "unreadable", { length: 0 }]) {
      const descriptors = malformed as unknown as readonly NativeOption[];
      expect(hasOptions(descriptors, "session")).toBe(true);
      expect(optionIssue(descriptors, "turn")).toContain("无效");
      expect(scopedOptions(descriptors, "session")).toEqual([]);
      expect(prepareOptions(descriptors, "turn", { turn_tag: "draft" }, true)).toEqual(failure);
    }
  });

  it("无选择不生成默认值，也不因不相关声明阻塞普通操作", () => {
    expect(prepareOptions(undefined, "session", undefined, true)).toEqual(ok());
    expect(prepareOptions([budget, hidden], "session", {}, false, [])).toEqual(ok());
    expect(optionIssue(undefined, "session")).toBe("");
    expect(optionIssue([tag], "session")).toBe("");
    expect(scopedOptions([tag], "session")).toEqual([]);
  });

  it("创建和单轮省略选回的默认值，运行中显式重置仍要发送", () => {
    const choice = Object.freeze({ budget: " low " });
    const options = [budget, { ...tag, defaultValue: "x" }];
    expect(prepareOptions(options, "session", choice, true)).toEqual(ok());
    expect(prepareOptions(options, "session", choice, false)).toEqual(ok({ budget: "low" }));
    expect(prepareOptions(options, "session", { budget: "high" }, true)).toEqual(ok({ budget: "high" }));
    expect(prepareOptions(options, "turn", { turn_tag: "x" }, true)).toEqual(ok());
    expect(prepareOptions(options, "turn", { turn_tag: "y" }, true)).toEqual(ok({ turn_tag: "y" }));
    expect(prepareOptions(options, "turn", undefined, true)).toEqual(ok());
  });

  it("未声明、未知、错域、候选越界均拒绝整批，不回显键值或驱动文本", () => {
    const options = [budget, tag, hidden, { ...budget, key: "private_key", label: "private_label" }];
    expect(optionIssue(options, "turn")).toContain("作用域未知");
    for (const key of ["missing", "turn_tag", "future", "private_key"]) {
      const result = prepareOptions(options, "session", { budget: "high", [key]: "private_value" }, false);
      expect(result).toEqual(failure);
      expect(result.error).not.toContain("private");
    }
    expect(prepareOptions(undefined, "turn", { turn_tag: "x" }, true)).toEqual(failure);
    expect(prepareOptions(options, "turn", { budget: "low" }, true)).toEqual(failure);
  });

  it("同名项先按键取首项再看作用域和候选，不能以后项放宽或剥离", () => {
    const shared = { ...tag, key: "budget", defaultValue: "high" };
    for (const later of [shared, { ...shared, scope: "session" } satisfies NativeOption]) {
      const options = [budget, later];
      expect(scopedOptions(options, "session")).toEqual([budget]);
      expect(scopedOptions(options, "turn")).toEqual([]);
      expect(optionIssue(options, "session")).toContain("重复");
      expect(prepareOptions(options, "session", { budget: "high" }, true)).toEqual(ok({ budget: "high" }));
      expect(prepareOptions(options, "session", { budget: "other" }, true)).toEqual(failure);
      expect(prepareOptions(options, "turn", { budget: "high" }, true)).toEqual(failure);
    }
    expect(optionIssue([budget, shared], "turn")).toContain("重复");
    expect(prepareOptions([shared, budget], "turn", { budget: "low" }, true)).toEqual(ok({ budget: "low" }));
    const first = { ...budget, defaultValue: null };
    expect(prepareOptions([first, budget], "session", { budget: "low" }, true)).toEqual(ok({ budget: "low" }));
  });

  it("未知或畸形首项使整键不可用，其他正常声明独立生效", () => {
    for (const first of [{ ...hidden, key: "budget" }, { ...budget, choices: [low, low] }]) {
      const options = [first, budget, tag];
      expect(scopedOptions(options, "session")).toEqual([]);
      expect(prepareOptions(options, "session", { budget: "low" }, true)).toEqual(failure);
      expect(prepareOptions(options, "turn", { turn_tag: "x" }, true)).toEqual(ok({ turn_tag: "x" }));
    }
  });

  it("先复核触及项的最新作用域、候选和默认语义，再剥离默认值", () => {
    const altered = [
      [], [{ ...budget, scope: "turn" }], [{ ...budget, scope: "unknown" }],
      [{ ...budget, choices: [low] }], [{ ...budget, choices: [] }],
      [{ ...budget, choices: [low, { ...high, value: "other" }] }],
      [{ ...budget, defaultValue: "high" }], [{ ...budget, defaultValue: null }],
      [{ ...budget, choices: [low, low] }, budget],
      [{ ...tag, key: "budget" }, budget],
    ] satisfies NativeOption[][];
    for (const latest of altered) {
      const result = prepareOptions([budget], "session", { budget: "low" }, true, latest);
      expect(result).toEqual(failure);
      expect(result.error).toContain("变更");
    }
    const renamed = { ...budget, label: "用量", choices: [{ ...high, label: "多" }, low] };
    expect(prepareOptions([budget, tag], "session", { budget: "high" }, true, [renamed, hidden]))
      .toEqual(ok({ budget: "high" }));
    expect(prepareOptions([tag], "turn", { turn_tag: "x" }, true, [{ ...tag, defaultValue: null }]))
      .toEqual(ok({ turn_tag: "x" }));
    expect(prepareOptions([], "session", { budget: "low" }, true, [budget])).toEqual(failure);
  });
});

describe("IVW-012 选项格式与受控驱动边界", () => {
  it("数量只计显式项，最多 32 项且计数在默认值剥离前", () => {
    const options = Array.from({ length: 33 }, (_, i) => ({ ...tag, key: "tag_" + i, defaultValue: "x" }));
    const selected = Object.fromEntries(options.slice(0, 32).map(item => [item.key, "y"]));
    expect(prepareOptions(options, "turn", selected, true)).toEqual(ok(selected));
    expect(prepareOptions(options, "turn", { ...selected, tag_32: "x" }, true)).toEqual(failure);
  });

  it("只允许 1–64 字节的规定 ASCII 键，保留项含规范化后的敏感后缀", () => {
    const key64 = "A_./-" + "z".repeat(59);
    expect(prepareOptions([{ ...tag, key: key64 }], "turn", { [key64]: "x" }, true)).toEqual(ok({ [key64]: "x" }));
    for (const key of [
      "", " ", " tag", "tag ", "tag\n", "abc=def", "中文", key64 + "a",
      "model", "permissionMode", "permission_mode", "effort", "vendor/model", "vendor.PERMISSION-mode",
      "launch.args", "argv", "ENV", "Environment", "credential", "credentials", "user.password",
      "api-key", "system_prompt", "instructions", "access.token", "SECRET",
    ]) {
      const options = [{ ...tag, key }];
      expect(optionIssue(options, "turn")).toContain("无效");
      expect(prepareOptions(options, "turn", { [key]: "x" }, true)).toEqual(failure);
    }
  });

  it("先拒控制字符与孤立代理项，按 Rust 去首尾空白后以 UTF-8 字节计长", () => {
    const text = "文".repeat(168) + "😀😀";
    const values = (turn_tag: string) => prepareOptions([tag], "turn", { turn_tag }, true);
    expect(values(" \u3000" + text + "\u00a0")).toEqual(ok({ turn_tag: text }));
    expect(values(" \uFEFFa  b ")).toEqual(ok({ turn_tag: "\uFEFFa  b" }));
    for (const raw of ["", " \u3000", "\tvalue", "value\n", "a\0b", "a\u0085", "\u009F", "\uD800", text + "a"]) {
      expect(values(raw)).toEqual(failure);
      expect(validOptionValue(tag, raw)).toBe(false);
    }
    expect(validOptionValue(budget, " high ")).toBe(true);
    expect(optionText(" high ")).toBe("high");
    expect(validOptionValue(budget, "HIGH")).toBe(false);
    expect(validOptionValue(budget, undefined)).toBe(false);
  });

  it("畸形声明、重复候选和不可达默认值不会出现在可用控件中", () => {
    for (const option of [
      { ...budget, label: " " }, { ...budget, choices: [low, low] },
      { ...budget, choices: [low, { ...high, label: "" }] },
      { ...budget, choices: [low, { ...high, value: " high" }] },
      { ...budget, defaultValue: "other" }, { ...budget, defaultValue: " low" },
      { ...budget, choices: [], defaultValue: "" }, { ...budget, choices: [], defaultValue: "a".repeat(513) },
    ]) {
      expect(optionIssue([option], "session")).toContain("无效");
      expect(scopedOptions([option], "session")).toEqual([]);
      expect(validOptionValue(option, "low")).toBe(false);
      expect(prepareOptions([option], "session", { budget: "low" }, true)).toEqual(failure);
    }
  });

  it("缺字段和非字符串取值明确失败，不能把缺失的候选表当作自由输入", () => {
    const missing = JSON.parse('[{"key":"budget","scope":"session","label":"预算"}]');
    expect(optionIssue(missing, "session")).toContain("无效");
    expect(prepareOptions(missing, "session", { budget: "x" }, true)).toEqual(failure);
    for (const text of ['{"budget":null}', '{"budget":1}', '["high"]']) {
      expect(prepareOptions([budget], "session", JSON.parse(text), true)).toEqual(failure);
    }
  });

  it("特殊对象键作为普通数据属性往返，忽略继承值", () => {
    const keys = ["__proto__", "constructor", "toString"];
    const selected = Object.fromEntries(keys.map(key => [key, "tag"]));
    Object.setPrototypeOf(selected, { inherited: "skip" });
    const result = prepareOptions(keys.map(key => ({ ...tag, key })), "turn", selected, true);
    expect(result.error).toBe("");
    expect(Object.keys(result.values)).toEqual(keys);
    expect(Object.getPrototypeOf(result.values)).toBe(Object.prototype);
    for (const key of keys) expect(result.values[key]).toBe("tag");
  });
});
