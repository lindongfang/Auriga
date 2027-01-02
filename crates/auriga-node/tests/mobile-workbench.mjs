// Windows, Edge, Codex CLI and managed Pi. Run from the repository root after npm run build.
// node crates/auriga-node/tests/mobile-workbench.mjs
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { withDrivers } from './driver-fixture.mjs';
import { start } from './node-fixture.mjs';
import { until, web, withEdge } from './edge.mjs';

async function click(tab, selector) {
  const point = await tab.read('() => {' +
    'const el = document.querySelector(' + JSON.stringify(selector) + ');' +
    'if (!el || el.disabled) return;' +
    'el.scrollIntoView({ block: "center", behavior: "instant" });' +
    'const r = el.getBoundingClientRect();' +
    'if (r.width && r.height) return { x: r.left + r.width / 2, y: r.top + r.height / 2 };' +
  '}');
  assert.ok(point, selector);
  for (const type of ['mousePressed', 'mouseReleased']) {
    await tab.act('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
}

async function wait(tab, read, description) {
  await until(() => tab.read(read), description);
}

async function message(tab, text) {
  await wait(tab, () => !document.querySelector('#send').disabled &&
    document.querySelector('#send-caption').textContent === '发送', 'send button');
  await click(tab, '#prompt');
  await tab.act('Input.insertText', { text });
  await click(tab, '#send');
}

async function pair(tab) {
  await wait(tab, () => document.getElementById('status')?.dataset.state === 'unpaired', 'pairing form');
  await click(tab, '#submit');
  await wait(tab, () => document.getElementById('status')?.dataset.state === 'online', 'online');
  await wait(tab, () => document.querySelector('#drivers option[value="builtin.codex"]'), 'Codex available');
}

async function select(tab, selector, value) {
  await wait(tab, '() => {' +
    'const el = document.querySelector(' + JSON.stringify(selector) + ');' +
    'return !el.disabled && [...el.options].some(o => o.value === ' + JSON.stringify(value) + ');' +
  '}', value);
  await tab.read('() => {' +
    'const el = document.querySelector(' + JSON.stringify(selector) + ');' +
    'if (el.value === ' + JSON.stringify(value) + ') return;' +
    'el.value = ' + JSON.stringify(value) + '; el.dispatchEvent(new Event("change"));' +
  '}');
}

async function chooseSkill(tab, name) {
  await click(tab, '#settings');
  const skill = '[...document.querySelectorAll(".picker label")].find(l => l.textContent === ' +
    JSON.stringify(name) + ')';
  await wait(tab, '() => Boolean(' + skill + ')', 'Skill ' + name);
  await tab.read('() => ' + skill + '.querySelector("input").click()');
  await click(tab, '#dismiss');
  await wait(tab, '() => document.querySelector("#chips").textContent.includes(' +
    JSON.stringify(name) + ')', 'Skill chip');
}

const complete = () => document.querySelector('#turn-status').textContent.includes('已完成');
const pending = () => document.querySelector('.approval')?.innerText.includes('decline.txt');

async function activity(tab, expected) {
  const labels = await tab.read(() => [
    document.querySelector('.session[aria-current="true"] .activity')?.textContent,
    document.querySelector('#turn-status .activity')?.textContent,
  ]);
  assert.deepEqual(labels, [expected, expected]);
}

async function verify(node, folder, cwd, git, expanded) {
  function profile(name) {
    const dir = join(folder, name);
    mkdirSync(dir);
    return { ...process.env, TEMP: dir, TMP: dir };
  }

  const desktop = await node.pairing();
  await withEdge(profile('desktop'), { width: 1280 }, async open => {
    const tab = await open(desktop);
    assert.equal(await tab.read(() => innerWidth), 1280);
    await pair(tab);
    await select(tab, '#drivers', 'builtin.codex');
    await message(tab, 'decline');
    await wait(tab, pending, 'desktop approval');
    await activity(tab, '待审批');
  });
  console.log('PASS desktop process exited with command pending');

  const mobile = await node.pairing(true);
  await withEdge(profile('phone'), { width: 390 }, async open => {
    const tab = await open(mobile);
    await pair(tab);
    assert.equal(await tab.read(() => innerWidth), 390);
    await wait(tab, pending, 'mobile approval');
    await activity(tab, '待审批');
    await click(tab, '.approval button.danger');
    await wait(tab, complete, 'decline completed');
    await activity(tab, '空闲');
    assert.ok(!existsSync(join(cwd, 'decline.txt')));
    console.log('PASS separate mobile profile rejected the command and prevented the write');

    await message(tab, 'edit');
    await wait(tab, () => document.querySelector('.approval')?.innerText.includes('tracked.txt'), 'edit approval');
    await click(tab, '.approval button.primary');
    await wait(tab, complete, 'edit completed');
    assert.equal(readFileSync(join(cwd, 'tracked.txt'), 'utf8').trim(), 'changed');
    assert.match(git('diff'), /\+changed/);
    await click(tab, '#diff');
    await wait(tab, () => document.querySelector('#drawer-body')?.innerText.includes('+changed'), 'edit diff');
    await click(tab, '#dismiss');
    console.log('PASS mobile approval changed tracked.txt and Git and the UI agree');

    await chooseSkill(tab, 'auriga-sample');
    await message(tab, 'invoke-sample');
    await wait(tab, () => document.querySelector('#timeline').innerText.includes('native-skill-expanded'), 'Codex Skill');
    await wait(tab, complete, 'Codex Skill completed');
    console.log('PASS Codex Skill chip expanded by the daemon');

    await click(tab, '#menu');
    await sleep(340);
    await click(tab, '#new-session');
    await select(tab, '#drivers', 'builtin.pi');
    await select(tab, '#models', 'loopback/fixture');
    assert.match(await tab.read(() => document.querySelector('#security').innerText), /Unisolated.*Unsupported/);
    await chooseSkill(tab, 'fixture');
    await message(tab, 'invoke-pi');
    await wait(tab, () => document.querySelector('#timeline').innerText.includes('answer'), 'Pi answer');
    await wait(tab, complete, 'Pi Skill completed');
    assert.ok(expanded());
    console.log('PASS Pi risk warning and native Skill expansion in model request');

    await message(tab, '/dialog');
    await wait(tab, () => document.querySelector('.approval .primary')?.textContent === '确认', 'confirm');
    await activity(tab, '待回复');
    await click(tab, '.approval button.primary');
    await wait(tab, () => document.querySelector('.approval textarea')?.value === 'before', 'editor');
    await activity(tab, '待回复');
    await click(tab, '.approval textarea');
    await tab.act('Input.insertText', { text: ' mobile verification' });
    await click(tab, '.approval button.primary');
    await wait(tab, complete, 'Pi dialog completed');
    await activity(tab, '空闲');
    console.log('PASS mobile Pi confirmation and editor completed');
  });
}

let expanded = false;
await withDrivers(async fixture => {
  const node = await start({ ...fixture, web }, join(fixture.temp, 'data'));
  await verify(node, fixture.temp, fixture.workspace, fixture.git, () => expanded);
}, ({ messages }) => {
  expanded ||= JSON.stringify(messages.slice(1)).includes('Local skill body');
});
if (!process.exitCode) console.log('PASS temporary profiles, node, drivers and workspace removed');
