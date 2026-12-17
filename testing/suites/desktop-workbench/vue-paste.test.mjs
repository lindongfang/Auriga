import assert from "node:assert/strict";
import test from "node:test";
import { crc32, inflateSync } from "node:zlib";
import { uploads, literal, previewOnly } from "./vue-paste.mjs";

test("离线样本为固定 UTF-8 短文和黑、白两个不同的灰度 PNG", () => {
  assert.deepEqual(uploads.map(({ name, type }) => [name, type]), [
    ["note.txt", "text/plain"], ["card.png", "image/png"], ["only.png", "image/png"],
  ]);
  const [note, black, white] = uploads.map(file => Buffer.from(file.base64, "base64"));
  assert.deepEqual(note, Buffer.from("窗边的晨光。\n石阶上有两片落叶。\n"));
  for (const [image, gray] of [[black, 0], [white, 255]]) {
    assert.equal(image.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
    let offset = 8;
    for (const kind of ["IHDR", "IDAT", "IEND"]) {
      const end = offset + 8 + image.readUInt32BE(offset);
      assert.equal(image.toString("ascii", offset + 4, offset + 8), kind);
      assert.equal(crc32(image.subarray(offset + 4, end)), image.readUInt32BE(end));
      const body = image.subarray(offset + 8, end);
      if (kind === "IHDR") assert.equal(body.toString("hex"), "00000001000000010800000000");
      if (kind === "IDAT") assert.deepEqual(inflateSync(body), Buffer.from([0, gray]));
      offset = end + 4;
    }
    assert.equal(offset, image.length);
  }
});

test("仅显式点击向唯一可写消息框派发一个文件，超限样本恰好多一字节", async t => {
  class Element extends EventTarget {
    style = {};
    children = [];
    append(child) { this.children.push(child); }
    getClientRects() { return this.hidden ? [] : [{}]; }
  }
  const body = new Element();
  const input = new Element();
  let targets = [input];
  const pasted = [];
  input.addEventListener("paste", event => {
    pasted.push(event);
    event.preventDefault();
  });
  const surface = {
    document: {
      body, createElement: tag => Object.assign(new Element(), { tag }),
      querySelectorAll(selector) {
        assert.equal(selector, 'textarea[aria-label="消息正文"]');
        return targets;
      },
    },
    DataTransfer: class {
      files = [];
      items = { add: file => this.files.push(file) };
    },
    ClipboardEvent: class extends Event {
      constructor(type, init) { super(type, init); this.clipboardData = init.clipboardData; }
    },
  };
  for (const [name, value] of Object.entries(surface)) {
    const previous = Object.getOwnPropertyDescriptor(globalThis, name);
    Object.defineProperty(globalThis, name, { value, configurable: true });
    t.after(() => {
      if (previous) Object.defineProperty(globalThis, name, previous);
      else delete globalThis[name];
    });
  }
  await import("./vue-paste.mjs?controls");
  assert.equal(pasted.length, 0);
  const [label, ...buttons] = body.children[0].children;
  assert.match(label.textContent, /test-only/);
  const preview = buttons.pop();
  const samples = [{ name: "oversize.txt", type: "text/plain" }, ...uploads];
  assert.deepEqual(buttons.map(button => button.textContent), samples.map(file => "QA 粘贴 " + file.name));
  for (const [i, button] of buttons.entries()) {
    assert.equal(button.tag, "button");
    assert.equal(button.type, "button");
    button.dispatchEvent(new Event("click"));
    assert.equal(pasted.length, i + 1);
    const event = pasted[i];
    assert.ok(event.bubbles && event.cancelable && event.defaultPrevented);
    assert.equal(event.clipboardData.files.length, 1);
    const [file] = event.clipboardData.files;
    assert.ok(file instanceof File);
    assert.equal(file.name, samples[i].name);
    assert.equal(file.type, samples[i].type);
    if (i === 0) assert.equal(file.size, 16 * 1024 ** 2 + 1);
    else assert.equal(Buffer.from(await file.arrayBuffer()).toString("base64"), samples[i].base64);
  }
  for (const key of ["disabled", "readOnly", "hidden"]) {
    input[key] = true;
    buttons[1].dispatchEvent(new Event("click"));
    input[key] = false;
  }
  targets = [input, new Element()];
  buttons[1].dispatchEvent(new Event("click"));
  targets = [];
  buttons[1].dispatchEvent(new Event("click"));
  assert.equal(pasted.length, 4);
  assert.equal(preview.textContent, "QA 粘贴 literal.txt");
  assert.ok(!uploads.includes(previewOnly));
  targets = [input];
  preview.dispatchEvent(new Event("click"));
  assert.equal(pasted.length, 5);
  const [file] = pasted[4].clipboardData.files;
  assert.equal(file.name, "literal.txt");
  assert.equal(file.type, "text/plain");
  assert.equal(await file.text(), literal);
  assert.equal(literal, "<svg><title>IVS005_PREVIEW_ONLY</title></svg>");
});
