import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import {
  DEFAULT_MAX_FRAME_BYTES, Dialogs, StrictLfFrameDecoder, applyPatch, defaultDirectory,
  hasBranch, projectHistory, readEntries, sendHistory,
} from '../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs';

test('Pi 只读历史保持 v2 文件字节，拒绝同编码目录的其他会话，保留 Unicode 行分隔符', t => {
  const dir = mkdtempSync(join(tmpdir(), 'pi-history-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const cwd = join(dir, 'app', 'one');
  const other = join(dir, 'app-one');
  assert.equal(defaultDirectory(dir, cwd), defaultDirectory(dir, other));
  const path = join(dir, 'session.jsonl');
  const text = 'a\u2028b\u2029c';
  const bytes = [
    { type: 'session', version: 2, id: 'n', cwd },
    { type: 'message', id: '1', parentId: null, message: { role: 'user', content: text } },
    { type: 'message', id: '2', parentId: '1', message: { role: 'assistant', content: [
      { type: 'thinking', thinking: 'internal' }, { type: 'text', text: 'answer' },
    ] } },
  ].map(item => JSON.stringify(item)).join('\r\n');
  writeFileSync(path, bytes);
  const entries = readEntries(path, cwd, 'n');
  assert.deepEqual(projectHistory(entries), [{ role: 'user', text }, { role: 'assistant', text: 'answer' }]);
  assert.equal(readFileSync(path, 'utf8'), bytes);
  assert.throws(() => readEntries(path, other, 'n'));
  assert.throws(() => readEntries(path, cwd, 'wrong'));
  assert.equal(hasBranch(entries, '1'), false);
  entries.push({ type: 'message', id: '3', parentId: '1', message: { role: 'assistant', content: 'fork' } });
  assert.equal(hasBranch(entries, '1'), true);
  assert.equal(hasBranch(entries, 'missing'), true);
  assert.equal(projectHistory(entries).at(-1)?.text, 'fork');
  assert.equal(projectHistory(entries).length, 2);
});

test('Pi 超过 5 MiB 的单条和累计历史按 UTF-8 字节分片，每帧均能通过严格 LF 解码', async () => {
  const text = '界🪐\u2028\u2029\n"\\'.repeat(360000);
  assert.ok(Buffer.byteLength(text) > 5 * 1024 * 1024);
  for (const history of [
    [{ role: 'user', text }],
    Array.from({ length: 12 }, () => ({ role: 'assistant', text: text.slice(0, 300000) })),
  ]) {
    const decoder = new StrictLfFrameDecoder();
    let joined = '';
    let size = 0;
    let frames = 0;
    await sendHistory(23, history, frame => {
      const bytes = Buffer.from(JSON.stringify(frame) + '\n');
      assert.ok(bytes.length <= DEFAULT_MAX_FRAME_BYTES + 1);
      const [line] = decoder.pushChunk(bytes);
      assert.ok(line.ok);
      const part = JSON.parse(line.frame);
      assert.equal(part.id, 23);
      if ('chunk' in part) {
        assert.equal(part.offset, Buffer.byteLength(joined));
        joined += part.chunk;
        frames++;
      } else size = part.result;
      return true;
    });
    assert.ok(frames > 1);
    assert.equal(size, Buffer.byteLength(joined));
    assert.deepEqual(JSON.parse(joined), history);
  }
});

test('Pi 自动压缩修改在后续回合保留，Clear 恢复原生开关', async () => {
  for (const initial of [false, true]) {
    let enabled = initial;
    const session = { settingsManager: {
      /** @param {{compaction: {enabled: boolean}}} settings */
      applyOverrides(settings) { enabled = settings.compaction.enabled; },
    } };
    await applyPatch(session, { autoCompaction: String(!initial) }, initial);
    assert.equal(enabled, !initial);
    await applyPatch(session, {}, initial);
    assert.equal(enabled, !initial);
    await applyPatch(session, { autoCompaction: null }, initial);
    assert.equal(enabled, initial);
    await assert.rejects(applyPatch(session, { autoCompaction: 'invalid' }, initial));
  }
});

test('Pi 扩展确认、文本、选项与编辑器按请求隔离，拒绝非法回答和重放', async () => {
  /** @type {string[]} */
  const ids = [];
  const dialogs = new Dialogs(event => ids.push(event.request_id), new AbortController().signal);
  const ui = dialogs.ui(undefined);
  const replies = [ui.confirm('Q', 'body', {}), ui.input('I', '', {}), ui.select('S', ['one'], {}), ui.editor('E', 'before', {})];
  dialogs.answer(ids[3], 'after');
  dialogs.answer(ids[0], true);
  dialogs.answer(ids[1], 'input');
  dialogs.answer(ids[2], 'two');
  assert.deepEqual(await Promise.all(replies), [true, 'input', undefined, 'after']);
  assert.throws(() => dialogs.answer(ids[0], true));
  assert.equal(dialogs.pending.size, 0);
});

test('Pi editor 与 confirm 在宿主超时、扩展取消、单会话中断后默认取消', { timeout: 1000 }, async () => {
  const run = new AbortController();
  /** @type {{type: string, [key: string]: any}[]} */
  const events = [];
  const dialogs = new Dialogs(event => events.push(event), run.signal, 20);
  const ui = dialogs.ui(undefined);
  const before = Date.now();
  assert.equal(await ui.editor('edit', '', {}), undefined);
  assert.ok(events[0].expires_at >= Math.floor((before + 20) / 1000));
  assert.ok(events[0].expires_at <= Math.floor((Date.now() + 20) / 1000));
  const extension = new AbortController();
  const confirm = ui.confirm('approve', '', { signal: extension.signal });
  extension.abort();
  assert.equal(await confirm, false);
  const edit = ui.editor('unfinished', '', {});
  run.abort();
  assert.equal(await edit, undefined);
  assert.equal(dialogs.pending.size, 0);
  const dismissals = events.filter(event => event.type === 'dismiss');
  assert.equal(dismissals.length, 3);
  assert.deepEqual(dismissals.map(event => event.timed_out), [true, false, false]);
  assert.deepEqual(dismissals.map(event => event.request_id),
    events.filter(event => event.type === 'interaction').map(event => event.request_id));
});
