// 只装入 test-only 副本。离线校验和浏览器用同一组固定字节，超限样本永远不应上传。
export const uploads = [
  {
    name: "note.txt", type: "text/plain",
    base64: btoa(String.fromCharCode(...new TextEncoder().encode("窗边的晨光。\n石阶上有两片落叶。\n"))),
  },
  {
    name: "card.png", type: "image/png",
    base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==",
  },
  {
    name: "only.png", type: "image/png",
    base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AP8BAQEAYIcStQAAAABJRU5ErkJggg==",
  },
];

// 独立文本仅用于显式预览和移除，不能进入三次正式发送。
export const literal = "<svg><title>IVS005_PREVIEW_ONLY</title></svg>";
export const previewOnly = { name: "literal.txt", type: "text/plain", base64: btoa(literal) };

function paste(sample) {
  const inputs = document.querySelectorAll('textarea[aria-label="消息正文"]');
  const target = inputs[0];
  if (inputs.length !== 1 || target.disabled || target.readOnly || !target.getClientRects().length) {
    return "找不到唯一可编辑的消息框";
  }
  const bytes = sample.base64
    ? Uint8Array.from(atob(sample.base64), char => char.charCodeAt(0))
    : new Uint8Array(16 * 1024 ** 2 + 1).fill(65);
  const transfer = new DataTransfer();
  transfer.items.add(new File([bytes], sample.name, { type: sample.type }));
  const event = new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true, composed: true });
  return target.dispatchEvent(event) ? "事件未被接管" : "已派发";
}

function mount() {
  // 工作台可弹性收缩，底栏单独占行，不浮盖发送和附件操作。
  Object.assign(document.body.style, { display: "flex", flexDirection: "column" });
  const panel = document.createElement("aside");
  Object.assign(panel.style, {
    display: "flex", flex: "none", flexWrap: "wrap", gap: "4px", padding: "5px",
    alignItems: "center", justifyContent: "center", background: "#152536", color: "#fff", fontSize: "12px",
  });
  const label = document.createElement("strong");
  label.textContent = "test-only";
  panel.append(label);
  if (typeof window !== "undefined") {
    let explicit = false;
    document.addEventListener("click", event => {
      const name = event.target.closest?.("button")?.getAttribute("aria-label");
      if (name === "预览附件 literal.txt") {
        explicit = !document.body.textContent.includes(literal) && !document.querySelector('[role="dialog"]');
      }
      if (name !== "关闭附件预览" || !explicit) return;
      const views = document.querySelectorAll('[role="dialog"] pre.mono');
      const text = views[0];
      const visible = views.length === 1 && text.getClientRects().length && !text.childElementCount &&
        text.textContent === literal && text.closest('[role="dialog"]').textContent.includes(previewOnly.name);
      label.textContent = visible ? "QA 纯文本预览成功" : "QA 预览检查失败";
      explicit = false;
    }, true);
  }
  for (const sample of [{ name: "oversize.txt", type: "text/plain" }, ...uploads, previewOnly]) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "QA 粘贴 " + sample.name;
    Object.assign(button.style, {
      padding: "4px 8px", color: "#102439", background: "#d8efff", borderRadius: "4px", whiteSpace: "nowrap",
    });
    button.addEventListener("click", () => { label.textContent = "test-only · " + paste(sample); });
    panel.append(button);
  }
  document.body.append(panel);
}

if (typeof document !== "undefined") mount();
