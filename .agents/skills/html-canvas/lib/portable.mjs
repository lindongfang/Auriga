import { readFile } from 'node:fs/promises';
import { isPortable, marker } from './frame.mjs';

const read = file => readFile(new URL('../web/' + file, import.meta.url), 'utf8');
const dataTag = '<script id="canvas-data" type="application/json">';
const cssTag = '<link rel="stylesheet" href="style.css">';
const appTag = '<script src="app.js"></script>';

export async function buildPortable(board) {
  const [page, css, js] = await Promise.all(['index.html', 'style.css', 'app.js'].map(read));
  if (!page.includes(cssTag) || !page.includes(appTag)) {
    throw new Error('Viewer template is missing a stylesheet or runtime');
  }
  // The same pure metadata module parses dropped files online and offline.
  const metadata = await readFile(new URL('./frame.mjs', import.meta.url), 'utf8');
  // Capture a pristine document before the application adds iframes or menus.
  // Re-exporting only needs to replace the data block, even when offline.
  const data = JSON.stringify(board)
    .replaceAll('<', '\\u003c')
    .replaceAll('\u2028', '\\u2028')
    .replaceAll('\u2029', '\\u2029');
  const boot = `${dataTag}${data}</script>
<script id="canvas-runtime" type="module">
${metadata}
window.__CANVAS_PARSE_FRAME__ = parseFrame;
window.__CANVAS__ = JSON.parse(document.getElementById('canvas-data').textContent);
window.__CANVAS_TEMPLATE__ = '<!doctype html>${marker}' + document.documentElement.outerHTML;
${js}
</script>`;
  return page.replace(/<!doctype html>/i, '<!doctype html>' + marker)
    .replace(cssTag, () => '<style>' + css + '</style>')
    .replace(appTag, () => boot);
}

// Read a returned review as data. Never run its scripts or parse it as a page.
export function readPortable(html) {
  const start = html.indexOf(dataTag);
  const end = html.indexOf('</script>', start);
  if (!isPortable(html) || start < 0 || end < start + dataTag.length) {
    throw new Error('Expected a review exported by HTML Canvas.');
  }
  const board = JSON.parse(html.slice(start + dataTag.length, end));
  const fraction = n => Number.isFinite(n) && n >= 0 && n <= 1;
  const validNote = n => typeof n?.text === 'string' && fraction(n.x) && fraction(n.y);
  const validFrame = f => typeof f?.id === 'string' && typeof f.title === 'string'
    && ['keep', 'adopt', 'reject'].includes(f.status)
    && Array.isArray(f.notes) && f.notes.every(validNote);
  if (typeof board?.name !== 'string' || !Array.isArray(board.frames) || !board.frames.every(validFrame)) {
    throw new Error('Invalid review data in HTML Canvas export.');
  }
  return board;
}
