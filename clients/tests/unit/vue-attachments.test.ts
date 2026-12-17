import { expect, it } from "vitest";
import { attachmentAccept, checkAttachment } from "../../apps/desktop/vue/shared/external";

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
