import { readFileSync, readdirSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ClipboardWriteError,
  classifyClipboardError,
  writeBrowserClipboardText,
  writeClipboardText,
} from "../../apps/desktop/vue/shared/clipboard";
import { setup, tick } from "../support/session-bridge";
import { settingsActions } from "../../apps/desktop/vue/actions/system";

const vueRoot = fileURLToPath(new URL("../../apps/desktop/vue", import.meta.url));

function listVueFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listVueFiles(full));
    else if (/\.(?:vue|ts)$/.test(entry.name)) out.push(full);
  }
  return out;
}

const originalNavigatorDescriptor = Object.getOwnPropertyDescriptor(globalThis, "navigator");

afterEach(() => {
  if (originalNavigatorDescriptor) {
    Object.defineProperty(globalThis, "navigator", originalNavigatorDescriptor);
  } else {
    Reflect.deleteProperty(globalThis, "navigator");
  }
  vi.restoreAllMocks();
});

describe("QA-FINAL-007 前端公共剪贴板只写边界与脱敏回归", () => {
  it("前端源码仅允许 vue/shared/clipboard.ts 访问 navigator.clipboard 且严禁任何读取接口", () => {
    const directWriters: string[] = [];
    const directReaders: string[] = [];
    for (const file of listVueFiles(vueRoot)) {
      const rel = relative(vueRoot, file).replaceAll("\\", "/");
      const content = readFileSync(file, "utf8");
      if (/\bnavigator\.clipboard\b/.test(content) && rel !== "shared/clipboard.ts") {
        directWriters.push(rel);
      }
      if (/\bclipboard\s*\??\.\s*read(?:Text)?\b/.test(content)) {
        directReaders.push(rel);
      }
    }
    expect(directWriters).toEqual([]);
    expect(directReaders).toEqual([]);
  });

  it("固定错误码归一化且彻底剥离含敏感标记的底层异常文本", () => {
    expect(classifyClipboardError("clipboard_busy")).toBe("busy");
    expect(classifyClipboardError("clipboard_unfocused")).toBe("unfocused");
    expect(classifyClipboardError("clipboard_too_large")).toBe("too_large");
    expect(classifyClipboardError("clipboard_unavailable")).toBe("unavailable");
    expect(classifyClipboardError("clipboard_unsupported")).toBe("unavailable");
    expect(classifyClipboardError("clipboard_write_failed")).toBe("failed");
    expect(classifyClipboardError(new Error("clipboard_busy"))).toBe("busy");

    const domDenied = Object.assign(new Error("SENSITIVE_DOM_MARKER"), { name: "NotAllowedError" });
    expect(classifyClipboardError(domDenied)).toBe("unfocused");

    const rawSecretErr = new Error("win32 open failed for SECRET_TOKEN_999");
    expect(classifyClipboardError(rawSecretErr)).toBe("failed");
    const wrapped = new ClipboardWriteError(classifyClipboardError(rawSecretErr));
    expect(wrapped.message).toBe("clipboard_failed");
    expect(wrapped.message).not.toContain("SECRET_TOKEN_999");
  });

  it("优先调用注入的受控写手一次，逐字符保真长文本且失败不回退静默成功", async () => {
    const longPayload = "  开头中文🚀\n" + "x".repeat(70_000) + "\n结尾空白  ";
    const browserSpy = vi.fn(async () => {});
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: { clipboard: { writeText: browserSpy } },
    });

    const received: string[] = [];
    await writeClipboardText(longPayload, async text => { received.push(text); });
    expect(received).toEqual([longPayload]);
    expect(browserSpy).not.toHaveBeenCalled();

    // 注入写手失败时严禁偷偷回退到可能假成功的 navigator.clipboard.writeText
    const failWriter = vi.fn(async () => { throw new Error("SENSITIVE_HOST_ERR"); });
    await expect(writeClipboardText("payload", failWriter)).rejects.toMatchObject({
      name: "ClipboardWriteError",
      reason: "failed",
      message: "clipboard_failed",
    });
    expect(failWriter).toHaveBeenCalledTimes(1);
    expect(browserSpy).not.toHaveBeenCalled();
  });

  it("未注入写手时通过浏览器路径写入一次，缺失 API 或拒绝时明确报错并脱敏", async () => {
    Object.defineProperty(globalThis, "navigator", { configurable: true, value: {} });
    await expect(writeBrowserClipboardText("hello")).rejects.toMatchObject({
      reason: "unavailable",
      message: "clipboard_unavailable",
    });

    const writes: string[] = [];
    let deny = false;
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: {
        clipboard: {
          writeText: async (text: string) => {
            if (deny) throw new Error("PRIVATE_CLIP_REASON");
            writes.push(text);
          },
        },
      },
    });

    await writeClipboardText("first");
    expect(writes).toEqual(["first"]);

    deny = true;
    await expect(writeClipboardText("second")).rejects.toMatchObject({
      reason: "failed",
      message: "clipboard_failed",
    });
    expect(writes).toEqual(["first"]);

    // 解除拒绝后立即恢复
    deny = false;
    await writeClipboardText("third");
    expect(writes).toEqual(["first", "third"]);
  });

  it("配对码复制：成功与失败状态严格互斥、解锁恢复且离页后迟到结果不污染状态", async () => {
    const f = await setup();
    const settings = settingsActions(f.directory.system(f.node().nodeId, f.node().epoch));
    const key = "c".repeat(64);
    const addr = "127.0.0.1:48443";
    const gateway = {
      enabled: true, tlsMode: "self_signed_spki_pinned", tlsSpkiFingerprint: key, listenAddr: addr,
      activePairingWindows: 0, activeRemoteConnections: 0,
    };
    const loading = settings.select("网关服务");
    f.reply("host_status", { nodeId: "L", identityFingerprint: key });
    f.reply("remote_status", gateway);
    f.reply("pairing_requests_list", { requests: [] });
    await loading;

    const expiresAtMs = Date.now() + 60_000;
    const advertiseUrl = "https://" + addr;
    const pairPayload = {
      v: 1, nodeId: "L", url: advertiseUrl, spkiSha256: key,
      pairingToken: "SECRET_PAIR_TOKEN", expiresAtMs,
    };
    const pairingCode = "auriga-pair:v1:" + btoa(JSON.stringify(pairPayload))
      .replace(/=+$/, "").replaceAll("/", "_").replaceAll("+", "-");
    const issuing = settings.gateway.issue();
    f.reply("remote_pairing_code", {
      pairingCode, nodeId: "L", advertiseUrl, tlsSpkiFingerprint: key, expiresAtMs,
    });
    await tick();
    f.reply("host_status", { nodeId: "L", identityFingerprint: key });
    f.reply("remote_status", gateway);
    f.reply("pairing_requests_list", { requests: [] });
    await issuing;

    // 1) 正常复制成功
    const copied: string[] = [];
    await settings.gateway.copy(async value => { copied.push(value); });
    expect(copied).toEqual([pairingCode]);
    expect(settings.gateway.state.result).toContain("已复制");
    expect(settings.gateway.state.notice).toBe("");

    // 2) 独占锁定拒绝：必须清空旧成功提示，仅显示失败提示且不泄漏配对码或异常详情
    await settings.gateway.copy(async () => { throw new Error("clipboard_busy_SECRET_PAIR_TOKEN"); });
    expect(settings.gateway.state.result).toBe("");
    expect(settings.gateway.state.notice).toContain("复制失败");
    expect(JSON.stringify(settings.gateway.state)).not.toContain("SECRET_PAIR_TOKEN");

    // 3) 解锁恢复：清空旧失败提示并重新成功
    await settings.gateway.copy(async value => { copied.push(value); });
    expect(copied).toHaveLength(2);
    expect(settings.gateway.state.notice).toBe("");
    expect(settings.gateway.state.result).toContain("已复制");

    // 4) 挂起复制期间切页，迟到拒绝/成功不得回写新页状态
    let release!: () => void;
    const pending = settings.gateway.copy(() => new Promise<void>(resolve => { release = resolve; }));
    await settings.select("通用");
    release();
    await pending;
    expect(settings.gateway.state.result).toBe("");
    expect(settings.gateway.state.notice).toBe("");

    settings.dispose();
    f.dispose();
  });
});
