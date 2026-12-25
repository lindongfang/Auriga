import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";
import { attachmentAccept, checkAttachment } from "../../apps/desktop/vue/shared/external";
import { formatHarnessLabel } from "../../apps/desktop/vue/shared/telemetry";

it.each([true, false, undefined])("WKBN-048 格式提示与收件校验均遵循图片能力 %s", images => {
  const types = attachmentAccept(images).split(",");
  expect(types.includes("image/*")).toBe(!!images);
  expect(types).toContain(".txt");
  for (const name of ["image.png", "shot.jpg", "SHOT.JPEG", "p.webp", "icon.svg", "a.avif", "hidden.txt"]) {
    const type = name === "hidden.txt" ? "image/png" : "application/octet-stream";
    const file = new File(["data"], name, { type });
    expect(checkAttachment(file, !!images)).toEqual(images ? { image: true } : "当前会话未声明支持图片。");
  }
  expect(checkAttachment(new File(["data"], "input.txt"), !!images)).toEqual({ image: false });
});

it("WKBN-048 预览桥与当前能力契约保持保守一致，且无驱动厂商专用业务分支", () => {
  const bridgePath = resolve(process.cwd(), "apps/desktop/preview/bridge.ts");
  const bridgeSrc = readFileSync(bridgePath, "utf8");
  expect(bridgeSrc).toContain('harnessId: "preview"');
  expect(bridgeSrc).toContain('driverTrack: "unknown"');
  expect(bridgeSrc.toLowerCase()).not.toContain("codex");
  // 所有 14 项能力在只读预览桥中均保守为 false
  for (const flag of [
    "supportsEffort", "supportsSteer", "supportsFork", "supportsRevert", "supportsReview",
    "supportsStructuredDiff", "supportsUsageTelemetry", "supportsInteractiveApproval",
    "supportsElicitation", "supportsNativeResume", "supportsExternalSessions",
    "supportsExternalPreview", "supportsImageAttachments",
  ]) {
    expect(bridgeSrc).toMatch(new RegExp(`${flag}:\\s*false`));
  }
  // 纯文本展示名仅按所属节点目录精确匹配，无目录或无匹配时原样保留完整 harnessId（不硬编码品牌名称）
  expect(formatHarnessLabel("acme-custom")).toBe("acme-custom");
  expect(formatHarnessLabel("codex")).toBe("codex");
  expect(formatHarnessLabel("codex:work")).toBe("codex:work");
  expect(formatHarnessLabel("CODEX:Prod")).toBe("CODEX:Prod");
  expect(formatHarnessLabel("agy")).toBe("agy");
  expect(formatHarnessLabel("claude-code")).toBe("claude-code");
  expect(formatHarnessLabel("gemini-cli")).toBe("gemini-cli");
  expect(formatHarnessLabel("pi")).toBe("pi");
  expect(formatHarnessLabel("opencode")).toBe("opencode");
  expect(formatHarnessLabel("")).toBe("智能体");
  expect(formatHarnessLabel("   ")).toBe("智能体");
  expect(formatHarnessLabel(null)).toBe("智能体");
  expect(formatHarnessLabel(undefined)).toBe("智能体");
});

it("WKBN-048 驱动展示名按完整 harnessId 精确匹配目录 displayName，内置与自定义同一套逻辑", () => {
  const names: Readonly<Record<string, string>> = {
    codex: "  宿主 Codex  ",
    "codex:work": "Codex 工作空间",
    "acme-custom": "Acme 插件",
    "blank-name": "   ",
    "xss-driver": "<img src=x onerror=alert(1)>",
  };
  // 1) 内置风格与自定义驱动走完全相同的精确查表逻辑
  expect(formatHarnessLabel("codex", names)).toBe("宿主 Codex");
  expect(formatHarnessLabel("codex:work", names)).toBe("Codex 工作空间");
  expect(formatHarnessLabel("acme-custom", names)).toBe("Acme 插件");
  expect(formatHarnessLabel("xss-driver", names)).toBe("<img src=x onerror=alert(1)>");
  // 2) 大小写或冒号后缀不一致时绝不模糊剥离或降级匹配，原样显示完整 ID
  expect(formatHarnessLabel("CODEX", names)).toBe("CODEX");
  expect(formatHarnessLabel("Codex:Work", names)).toBe("Codex:Work");
  expect(formatHarnessLabel("codex:other", names)).toBe("codex:other");
  // 3) 目录中 displayName 为空白、缺失或无匹配时原样显示完整 ID
  expect(formatHarnessLabel("blank-name", names)).toBe("blank-name");
  expect(formatHarnessLabel("unlisted:beta", names)).toBe("unlisted:beta");
  expect(formatHarnessLabel("codex", {})).toBe("codex");
  expect(formatHarnessLabel("codex", null)).toBe("codex");
  // 4) 原型链键不误命中 Object.prototype
  for (const protoKey of ["toString", "constructor", "__proto__", "valueOf"]) {
    expect(formatHarnessLabel(protoKey, names)).toBe(protoKey);
  }
  // 5) 同样支持 ReadonlyMap 目录
  const map = new Map<string, string>([
    ["codex", "Map Codex"],
    ["toString", "自定义同名驱动"],
    ["empty", "  "],
  ]);
  expect(formatHarnessLabel("codex", map)).toBe("Map Codex");
  expect(formatHarnessLabel("codex:work", map)).toBe("codex:work");
  expect(formatHarnessLabel("toString", map)).toBe("自定义同名驱动");
  expect(formatHarnessLabel("empty", map)).toBe("empty");
});

it("VPRM-006 文件大小边界不随图片能力变化", () => {
  const limit = 16 * 1024 ** 2;
  for (const size of [0, limit, limit + 1]) {
    const file = new File([new Uint8Array(size)], "input.txt");
    for (const images of [false, true]) {
      expect(checkAttachment(file, images)).toEqual(size === limit ? { image: false }
        : "请选择非空且不超过 16 MiB 的文件。");
    }
  }
});
