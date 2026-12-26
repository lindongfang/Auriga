#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { lstat, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { findRunningServer, startServer } from '../lib/server.mjs';
import { createStore } from '../lib/store.mjs';
import { buildPortable, readPortable } from '../lib/portable.mjs';
import { feedback } from '../lib/review.mjs';
import { writeDemo } from '../examples/sidebar/index.mjs';

const help = `HTML Canvas — review local HTML prototypes

  html-canvas [folder] [--port N] [--no-open] [--reuse]  Watch a folder (default ./prototypes)
  html-canvas --demo [--no-open]                         Open an editable sample in a temporary folder
  html-canvas url [folder]                               Print the URL of a running server
  html-canvas feedback [folder | snapshot.html]          Print Markdown for a coding agent
  html-canvas export [folder] --out review.html          Save a new standalone review
  html-canvas export --blank --out canvas.html           Make an empty, portable canvas
  html-canvas --help | --version`;

function options(args) {
  const action = ['feedback', 'export', 'url'].includes(args[0]) ? args.shift() : 'serve';
  const opts = { action, port: 0, open: true };
  while (args.length) {
    const flag = args.shift();
    if (action === 'serve' && flag === '--demo') opts.demo = true;
    else if (action === 'serve' && flag === '--no-open') opts.open = false;
    else if (action === 'serve' && flag === '--reuse') opts.reuse = true;
    else if (action === 'serve' && flag === '--port') {
      const port = args.shift();
      if (!/^\d+$/.test(port) || Number(port) > 65535) throw new Error('Expected a port from 0 to 65535.');
      opts.port = Number(port);
    } else if (action === 'export' && flag === '--blank') opts.blank = true;
    else if (action === 'export' && flag === '--out') {
      opts.output = args.shift();
      if (!/\.html?$/i.test(opts.output || '')) throw new Error('Specify an HTML file after --out.');
    } else if (flag.startsWith('-') || opts.folder) throw new Error('Unexpected argument ' + flag);
    else opts.folder = flag;
  }
  if (opts.blank && opts.folder) throw new Error('Use --blank or a folder, one at a time.');
  if (opts.demo && opts.folder) throw new Error('Use --demo or a folder, one at a time.');
  if (opts.demo && opts.reuse) throw new Error('Use --demo or --reuse, one at a time.');
  if (action === 'export' && !opts.output) throw new Error('Specify --out review.html');
  return opts;
}

function openBrowser(url) {
  const [cmd, ...args] = process.platform === 'darwin' ? ['open', url]
    : process.platform === 'win32' ? ['cmd', '/c', 'start', '', url] : ['xdg-open', url];
  const child = spawn(cmd, args, { detached: true, stdio: 'ignore' });
  child.once('error', () => console.error('Open the URL above in your browser.'));
  child.unref();
}

async function main(args) {
  if (args.includes('--help') || args.includes('-h')) return console.log(help);
  if (args.includes('--version') || args.includes('-v')) {
    const pkg = JSON.parse(await readFile(new URL('../package.json', import.meta.url), 'utf8'));
    return console.log(pkg.version);
  }
  const opts = options(args);
  let root = resolve(opts.folder || 'prototypes');
  if (opts.action === 'feedback') {
    const info = await lstat(root);
    if (info.isFile() && info.size > 128 * 1024 * 1024) throw new Error('Snapshot exceeds 128 MiB.');
    const board = info.isFile() ? readPortable(await readFile(root, 'utf8')) : await createStore(root).read();
    return process.stdout.write(feedback(board));
  }
  if (opts.action === 'export') {
    const board = opts.blank ? { name: '原型画布', revision: '', frames: [] } : await createStore(root).read();
    const page = await buildPortable(board);
    await writeFile(opts.output, page, { flag: 'wx' });
    return console.log(resolve(opts.output));
  }
  if (opts.action === 'url') {
    const running = await findRunningServer(root);
    if (!running) throw new Error('No running HTML Canvas server for ' + root);
    return console.log(running.url);
  }
  if (opts.demo) {
    root = join(await mkdtemp(join(tmpdir(), 'html-canvas-')), '山岚手记');
    await writeDemo(root);
  }
  if (opts.reuse) {
    const running = await findRunningServer(root);
    if (running) {
      console.log('HTML Canvas  ' + running.url + '\n' + root);
      if (opts.open) openBrowser(running.url);
      return;
    }
  }
  const server = await startServer({ root, port: opts.port });
  console.log('HTML Canvas  ' + server.url + '\n' + root);
  if (opts.open) openBrowser(server.url);
  const close = () => server.close().catch(err => console.error(err.message));
  process.once('SIGINT', close);
  process.once('SIGTERM', close);
}

main(process.argv.slice(2)).catch(error => {
  console.error('HTML Canvas:', error.message);
  process.exitCode = 1;
});
