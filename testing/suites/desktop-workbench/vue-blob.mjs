// --observe-blob 专用。仅在独立主窗副本加载，使用同一已附着节点和自己的临时附件。
export const marker = "IVS005_LOCAL_BODY_PRIVATE_480";
export const limit = 2 * 1024 ** 2;
const text = "text/plain; charset=utf-8";
const binary = "application/octet-stream";
const encode = value => new TextEncoder().encode(value);
const origin = "http://auriga-blob.localhost";
const release = "blob_lease_release";

function check(value, key) {
  if (!value) throw new Error("blob-" + key);
}

export function largeBody() {
  const bytes = new Uint8Array(limit + 8193);
  for (let i = 0; i < bytes.length; i++) bytes[i] = 65 + (i + (i >>> 13)) % 26;
  const tag = encode(marker);
  for (const offset of [0, limit - 7, bytes.length - tag.length]) bytes.set(tag, offset);
  return bytes;
}

export function sameBytes(body, expected) {
  check(body.length === expected.length && body.every((byte, i) => byte === expected[i]), "bytes");
}

export function verifyReply(response, { status, type = null, range = null }) {
  const get = key => response.headers.get(key);
  check(response.status === status && !response.redirected, "status");
  check(get("Content-Type") === type && get("Content-Range") === range &&
    get("Cache-Control") === "no-store" && get("X-Content-Type-Options") === "nosniff" &&
    get("Cross-Origin-Resource-Policy") === "same-site", "headers");
}

export function verifyRelease(frame, requestId) {
  const reply = frame?.outcome?.response;
  check(frame?.type === "command_result" && frame.requestId === requestId && frame.outcome?.status === "ok" &&
    reply?.action === release && reply.data?.accepted === true, "release");
}

async function hash(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(digest)].map(byte => byte.toString(16).padStart(2, "0")).join("");
}

// 同一次已准入主窗连接。先订阅、再发出命令，必须等到匹配的操作回执。
async function releaseLease(api, blobId) {
  const event = "auriga://server-frame";
  const requestId = crypto.randomUUID();
  const frame = { type: "command", requestId, command: { action: release, payload: { blobId } } };
  let route, timer;
  const response = new Promise(resolve => {
    route = api.transformCallback(({ payload }) => {
      if (payload?.requestId === requestId) resolve(payload);
    });
  });
  const eventId = await api.invoke("plugin:event|listen", { event, target: { kind: "Any" }, handler: route });
  try {
    const timeout = new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("blob-timeout")), 10000); });
    const [, ack] = await Promise.race([Promise.all([api.invoke("desktop_send_frame", { frame }), response]), timeout]);
    verifyRelease(ack, requestId);
  } finally {
    clearTimeout(timer);
    window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener(event, eventId);
    await api.invoke("plugin:event|unlisten", { event, eventId });
    api.unregisterCallback?.(route);
  }
}

// 首块之后还有未消费字节才算交叠。此处观察的是 WebView 响应，不推断节点文件句柄的存活期。
export async function readAcrossRelease(stream, expected, during) {
  let reader, byob = true;
  try { reader = stream.getReader({ mode: "byob" }); }
  catch (error) {
    if (!(error instanceof TypeError)) throw error;
    reader = stream.getReader();
    byob = false;
  }
  let received = 0;
  try {
    for (;;) {
      const { value, done } = byob ? await reader.read(new Uint8Array(64 * 1024)) : await reader.read();
      if (done) break;
      check(value.length && received + value.length <= expected.length, "chunk");
      sameBytes(value, expected.subarray(received, received + value.length));
      if (!received) {
        check(value.length < expected.length, "overlap");
        await during();
      }
      received += value.length;
    }
    check(received === expected.length && received > 0, "short");
  } finally {
    reader.releaseLock();
  }
}

// 对照组只计启动期已知的 style-src-attr 拦截。首次附件操作后所有违规都须失败。
export function startupBoundary(compare) {
  let initial = true, failures = 0, other = false;
  return {
    violation(event) {
      if (compare && initial && event.effectiveDirective === "style-src-attr" && event.blockedURI === "inline") {
        failures++;
      } else {
        other = true;
      }
    },
    begin() {
      check(initial && (!compare || failures === 1), "startup");
      initial = false;
      return failures;
    },
    verify() {
      check(!initial && !other, "policy");
    },
  };
}

function mount() {
  const solid = document.getElementById("root");
  const vue = document.getElementById("workbench");
  check(Boolean(solid) !== Boolean(vue), "entry");
  const compare = Boolean(document.querySelector("script[data-solid-catalog]"));
  check(!compare || solid, "entry");
  const mode = compare ? "BlobSolidCatalog" : solid ? "BlobSolid" : "BlobVue";
  const api = window.__TAURI_INTERNALS__;
  const status = document.createElement("button");
  const sample = document.createElement("code");
  const panel = document.createElement("aside");
  Object.assign(panel.style, { position: "fixed", right: "12px", bottom: "8px", zIndex: "9999", background: "#fff", color: "#123" });
  Object.assign(status.style, { color: "#123", background: "#d8efff", padding: "6px" });
  status.type = "button";
  panel.append(status, sample);
  document.body.append(panel);

  // 仅观察主窗。原请求照常发出，额外读件、外部目标或 CSP 违规均令检查失败。
  const current = location.href;
  const permitted = new Set(["http://tauri.localhost", "http://ipc.localhost", origin]);
  const fetchOriginal = window.fetch.bind(window);
  let problem = false, expected, count = 0, node, big, png, active;
  function observe(raw, called) {
    const url = new URL(raw, current);
    if (!permitted.has(url.origin) || raw.includes(marker)) problem = true;
    if (called && url.origin === origin) {
      if (url.href !== expected) problem = true;
      expected = undefined;
      count++;
    }
  }
  window.fetch = (...args) => {
    const [input] = args;
    observe(input instanceof Request ? input.url : String(input), true);
    return fetchOriginal(...args);
  };
  const policy = startupBoundary(compare);
  document.addEventListener("securitypolicyviolation", policy.violation);
  const resources = new PerformanceObserver(list => {
    for (const entry of list.getEntries()) observe(entry.name, false);
  });
  resources.observe({ type: "resource", buffered: true });
  function audit(wanted) {
    policy.verify();
    for (const entry of resources.takeRecords()) observe(entry.name, false);
    check(!problem && location.href === current && count === wanted && expected === undefined, "traffic");
    check(!document.body.textContent.includes(marker), "visible");
    for (const storage of [sessionStorage, localStorage]) {
      check(!JSON.stringify(storage).includes(marker), "storage");
    }
  }

  async function localNode() {
    const state = await api.invoke("desktop_bootstrap_state");
    check(location.origin === "http://tauri.localhost" && !location.search && !location.hash &&
      state.backing === "attached_owner_pipe" && state.platform === "tauri-windows" &&
      state.connected === true && state.grantedScope === "local_owner" && state.nodeId &&
      state.localHost?.connected === true && state.localHost.nodeId === state.nodeId &&
      state.localHost.grantedScope === "local_owner" && state.remoteNodes?.length === 0, "owner");
    return state.nodeId;
  }

  async function stage(bytes, mediaType, type) {
    const id = crypto.randomUUID();
    const sha = await hash(bytes);
    const info = await api.invoke("desktop_stage_ephemeral_blob", bytes, { headers: {
      "x-auriga-node-id": node, "x-auriga-blob-id": id, "x-auriga-media-type": mediaType, "x-auriga-ttl-seconds": "600",
    } });
    check(info.blobId === id && info.ownerClientId === "local:owner" && info.mediaType === mediaType &&
      info.isEphemeral === true && info.rootSessionId === null && info.expiresAtMs > Date.now() &&
      info.byteLen === bytes.length && info.sha256Hex === sha, "stage");
    return { id, bytes, type };
  }

  async function read(item, statusCode, pair, during) {
    const { id, type, bytes } = item;
    const url = origin + "/nodes/" + encodeURIComponent(node) + "/" + id;
    const headers = pair ? { Range: "bytes=" + pair.join("-") } : {};
    expected = url;
    const response = await fetch(url, {
      method: "GET", headers, cache: "no-store", credentials: "omit", redirect: "error", signal: AbortSignal.timeout(20000),
    });
    const start = pair?.[0] ?? 0;
    const end = Math.min(bytes.length, (pair?.[1] ?? bytes.length - 1) + 1, start + limit);
    const range = statusCode === 206 ? "bytes " + start + "-" + (end - 1) + "/" + bytes.length :
      statusCode === 416 ? "bytes */" + bytes.length : null;
    check(response.url === url, "route");
    verifyReply(response, { status: statusCode, type: statusCode === 404 ? null : type, range });
    const wanted = statusCode < 400 ? bytes.subarray(start, end) : new Uint8Array();
    if (during) return readAcrossRelease(response.body, wanted, during);
    const body = new Uint8Array(await response.arrayBuffer());
    sameBytes(body, wanted);
    return body;
  }

  const literal = "<svg><title>窗边晨光</title></svg>";
  async function prepare() {
    const failures = policy.begin();
    if (compare) {
      const notice = document.createElement("code");
      notice.textContent = "QA Solid initial style failures " + failures;
      panel.append(notice);
    }
    node = await localNode();
    audit(0);
    const pixels = atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==");
    png = await stage(Uint8Array.from(pixels, char => char.charCodeAt(0)), "image/png", "image/png");
    active = await stage(encode(literal), "image/png", text);
    big = await stage(largeBody(), "text/plain", text);
    audit(0);
    return "Read " + (await hash(encode(node))).slice(0, 16);
  }

  async function view() {
    audit(0);
    await read(png, 200);
    const body = await read(active, 200);
    sample.textContent = new TextDecoder("utf-8", { fatal: true }).decode(body);
    check(sample.textContent === literal && !sample.childElementCount, "literal");
    await read(big, 413);
    await read(big, 206, [0, big.bytes.length - 1]);
    await read(big, 206, [limit, big.bytes.length + 32]);
    await read(big, 416, [big.bytes.length, big.bytes.length + 1]);
    audit(6);
    return "Release";
  }

  async function cleanup() {
    audit(6);
    check(sample.textContent === literal && !sample.childElementCount && sample.getClientRects().length, "literal");
    let other;
    await read(big, 206, [0, limit - 1], async () => {
      other = await stage(new Uint8Array(limit + 17).fill(255), binary, binary);
      await releaseLease(api, big.id);
      await read(big, 404, [limit, big.bytes.length - 1]);
    });
    await read(other, 206, [0, limit - 1]);
    await read(other, 206, [limit, other.bytes.length - 1]);
    await read(png, 200);
    for (const item of [active, other, png]) await releaseLease(api, item.id);
    sample.textContent = "";
    audit(11);
    return "Check";
  }

  const steps = [prepare, view, cleanup, async () => {
    check(await localNode() === node, "host");
    audit(11);
    resources.disconnect();
    return "OK";
  }];
  const prefix = "QA " + mode + " ";
  status.textContent = prefix + "Stage";
  status.addEventListener("click", async () => {
    if (status.disabled || !steps.length) return;
    status.disabled = true;
    try {
      status.textContent = prefix + await steps.shift()();
    } catch (error) {
      steps.length = 0;
      const code = /^blob-[a-z]+$/.test(error?.message) ? error.message : "blob-unexpected";
      status.textContent = prefix + "FAIL " + code;
    } finally {
      status.disabled = false;
    }
  });
}

if (typeof document !== "undefined") mount();
