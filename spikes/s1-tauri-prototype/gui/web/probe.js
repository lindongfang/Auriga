// @ts-check

/** @type {{core: {invoke: (command: string, args?: object) => Promise<unknown>}}} */
const tauri = Reflect.get(window, '__TAURI__');
const statusLine = document.getElementById('status');
const button = document.getElementById('ready');
const fixture = document.getElementById('fixture');
if (!statusLine || !button || !fixture) throw new Error('Probe elements are missing');

/** @param {FrameRequestCallback} callback */
const nextPaint = (callback) => requestAnimationFrame(() => requestAnimationFrame(callback));
button.addEventListener('click', () => { void exercise(); }, { once: true });
nextPaint(() => button.click());

async function exercise() {
  if (!statusLine || !fixture) return;
  try {
    const origin = location.origin;
    document.documentElement.dataset.platform = /Windows/.test(navigator.userAgent)
      ? 'tauri-windows' : /Macintosh/.test(navigator.userAgent) ? 'tauri-macos' : 'tauri-linux';
    const cold = await tauri.core.invoke('page_ready', { origin });
    statusLine.textContent = 'WebView interactive';
    if (cold) return;

    const blobRoot = location.protocol === 'http:'
      ? 'http://auriga-blob.localhost/' : 'auriga-blob://localhost/';
    const ranges = [];
    const buffers = [];
    const mebibyte = 1024 * 1024;
    for (let index = 0; index < 8; index += 1) {
      const url = new URL('s1-webview.bin', blobRoot);
      const start = index * mebibyte;
      const end = start + mebibyte - 1;
      const response = await fetch(url, { headers: { Range: `bytes=${start}-${end}` } });
      const bytes = new Uint8Array(await response.arrayBuffer());
      const valid = bytes.length === mebibyte && bytes.every((byte) => byte === index);
      ranges.push({
        url: url.href, status: response.status, bytes: bytes.length, valid,
        content_range: response.headers.get('Content-Range'),
        cache_control: response.headers.get('Cache-Control'),
        content_type_options: response.headers.get('X-Content-Type-Options'),
        cross_origin_resource_policy: response.headers.get('Cross-Origin-Resource-Policy'),
      });
      buffers.push(bytes);
    }
    Object.defineProperty(window, 's1BlobBuffers', { value: buffers });

    const active = [];
    for (const ext of ['svg', 'html']) {
      const response = await fetch(new URL(`s1-active.${ext}`, blobRoot));
      active.push({ format: ext, status: response.status, content_type: response.headers.get('Content-Type') });
      await response.text();
    }
    const missingOrigin = new URL('s1-active.html?case=missing-origin', blobRoot);
    await fetch(missingOrigin, { mode: 'no-cors' }).catch(() => undefined);
    const dom = document.createDocumentFragment();
    for (let i = 0; i < 12_000; i += 1) {
      const row = document.createElement('p');
      row.textContent = `RSS fixture ${i}`;
      dom.append(row);
    }
    fixture.replaceChildren(dom);
    const initialUrl = location.href;
    location.assign('https://external.invalid/auriga-s1');
    await new Promise((resolve) => setTimeout(resolve, 100));
    await new Promise((resolve) => nextPaint(() => resolve(undefined)));
    statusLine.textContent = 'WebView checks complete';
    await tauri.core.invoke('page_loaded', {
      payload: { ranges, active, dom_nodes: fixture.childElementCount,
        stayed_on_local_url: location.href === initialUrl,
        script_marker_found: document.documentElement.hasAttribute('data-s1-sample-executed') },
    });
  } catch (error) {
    statusLine.textContent = 'WebView check failed';
    await tauri.core.invoke('page_loaded', { payload: { error: String(error) } });
  }
}
