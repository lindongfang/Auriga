import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { source } from './node-fixture.mjs';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

export const web = resolve(process.env.TEST_WEB || 'apps/web/dist');
export { source };
const edge = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA]
  .filter(Boolean).map(root => join(root, 'Microsoft/Edge/Application/msedge.exe')).find(existsSync);
assert.ok(edge, 'Microsoft Edge is required');
assert.ok(existsSync(join(web, 'index.html')) && existsSync(source), 'Run npm run build first');

export async function until(ready, what) {
  const deadline = Date.now() + 18_000;
  while (Date.now() < deadline) {
    if (await ready()) return;
    await sleep(60);
  }
  throw new Error('Timed out waiting for ' + what);
}

// Edge DevTools runs over inherited pipes. Only this process's temporary profile trusts the test key.
export async function withEdge(env, { spki, width }, run) {
  const browser = spawn(edge, [
    '--user-data-dir=' + join(env.TEMP, 'profile'), '--headless=new', '--no-first-run',
    '--no-default-browser-check', '--disable-background-networking', '--disable-component-update',
    '--disable-extensions', '--disable-sync', '--disable-breakpad', '--no-proxy-server',
    '--host-resolver-rules=MAP auriga.test 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost',
    '--remote-debugging-pipe', ...(spki ? ['--ignore-certificate-errors-spki-list=' + spki] : []),
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding', 'about:blank',
  ], { env, windowsHide: true, stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
  const exited = once(browser, 'exit');
  const pending = new Map();
  const [, , , input, output] = browser.stdio;
  let serial = 0;
  let buffer = '';
  output.setEncoding('utf8');
  output.on('data', chunk => {
    const messages = (buffer + chunk).split('\0');
    buffer = messages.pop();
    for (const frame of messages) {
      const { id, result, error } = JSON.parse(frame);
      const call = pending.get(id);
      if (!call) continue;
      if (error) call.reject(new Error(error.message));
      else call.resolve(result);
    }
  });
  function abort() {
    for (const call of pending.values()) call.reject(new Error('Edge closed its pipe'));
  }
  input.on('error', abort);
  output.on('error', abort);
  output.on('end', abort);
  async function send(method, params = {}, sessionId) {
    const id = ++serial;
    const call = Promise.withResolvers();
    pending.set(id, call);
    const timer = setTimeout(() => call.reject(new Error('Timeout in ' + method)), 12_000);
    try {
      input.write(JSON.stringify({ id, method, params, sessionId }) + '\0');
      return await call.promise;
    } finally {
      pending.delete(id);
      clearTimeout(timer);
    }
  }
  async function tab(url) {
    const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    await send('Page.enable', {}, sessionId);
    if (width) {
      await send('Emulation.setDeviceMetricsOverride', {
        width, height: 844, mobile: width < 500, deviceScaleFactor: 1,
      }, sessionId);
    }
    const nav = await send('Page.navigate', { url }, sessionId);
    assert.equal(nav.errorText, undefined);
    return {
      async read(fn) {
        const response = await send('Runtime.evaluate', {
          expression: '(' + fn.toString() + ')()', returnByValue: true, awaitPromise: true,
        }, sessionId);
        if (response.exceptionDetails) throw new Error(response.exceptionDetails.text);
        return response.result.value;
      },
      act: (method, params) => send(method, params, sessionId),
      diagnostics: () => send('Page.getInstallabilityErrors', {}, sessionId),
    };
  }
  try {
    console.log('Browser', (await send('Browser.getVersion')).product);
    await run(tab);
  } finally {
    if (browser.exitCode === null) await send('Browser.close').catch(() => {});
    await Promise.race([exited, sleep(12_000, undefined, { ref: false })]);
    if (browser.exitCode === null) browser.kill();
    const [code] = await exited;
    assert.equal(code, 0, 'Edge must exit cleanly');
  }
}
