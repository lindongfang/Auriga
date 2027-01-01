// 手动集成测试依赖本机 Pi 安装，模型请求仅发往回环地址。
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { appendFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { defaultDirectory } from './auriga-pi-host.mjs';
import { createPiFixture } from './fixture.mjs';

const { env, root, dir, cwd, agent, prefixes, close, model } = await createPiFixture({
  onRequest(request) {
    const message = request.messages.at(-1);
    if (message.role !== 'user') return;
    const text = Array.isArray(message.content) ? message.content[0].text : message.content;
    if (text === 'fork-test') {
      const path = readdirSync(sessions).find(file => file !== 'collision.jsonl');
      assert.ok(path);
      appendFileSync(join(sessions, path), JSON.stringify({
        type: 'message', id: 'external-fork', parentId: null,
        timestamp: new Date().toISOString(), message: { role: 'user', content: 'branch' },
      }) + '\n');
    }
    if (text !== 'launch-cancel') return;
    const tool = request.tools.find(/** @param {any} tool */ tool => ['powershell', 'bash'].includes(tool.function.name));
    assert.ok(tool);
    const call = { index: 0, id: 'call_child', type: 'function',
      function: { name: tool.function.name, arguments: JSON.stringify({ command: 'node child.cjs' }) } };
    return [
      { choices: [{ index: 0, delta: { role: 'assistant', tool_calls: [call] }, finish_reason: null }] },
      { choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }] },
      { choices: [], usage: { prompt_tokens: 23, completion_tokens: 2, total_tokens: 25 } },
    ];
  },
});
const sessions = defaultDirectory(agent, cwd);
try {
  const version = readFileSync(join(root, 'current-version'), 'utf8').trim();
  assert.match(version, /^1\.\d+\.\d+(?:[-+][\w.-]+)?$/);
  const cli = join(root, 'releases', version, 'node_modules', '@earendil-works', 'pi-coding-agent', 'dist', 'cli.js');
  /** @param {string[]} args */
  async function runCli(args) {
    const child = spawn(process.execPath, [cli, '--offline', '--no-extensions', '--no-approve',
      '--model', model, '-p', ...args], { env, cwd, stdio: ['ignore', 'ignore', 'inherit'], timeout: 25000 });
    assert.equal((await once(child, 'exit'))[0], 0);
  }

  mkdirSync(join(cwd, '.pi'), { recursive: true });
  mkdirSync(sessions, { recursive: true });
  writeFileSync(join(cwd, '.pi', 'settings.json'), JSON.stringify({ sessionDir: join(dir, 'other') }));
  writeFileSync(join(cwd, 'attachment.txt'), 'Local attachment body');
  writeFileSync(join(cwd, 'child.cjs'), "require('node:fs').writeFileSync('child.pid',String(process.pid));setTimeout(() => {},30000);");
  writeFileSync(join(sessions, 'collision.jsonl'), JSON.stringify({
    type: 'session', version: 2, id: randomUUID(), timestamp: new Date().toISOString(), cwd: join(dir, 'app-one'),
  }) + '\n');
  await runCli(['--no-session', 'prefix-test']);
  const check = spawn('cargo', ['run', '--locked', '-p', 'auriga-plugin-pi', '--example', 'pi_roundtrip'],
    { env: { ...env, AURIGA_PI_TEST_SESSIONS: sessions }, stdio: ['ignore', 'pipe', 'inherit'], timeout: 90000 });
  const exit = once(check, 'exit');
  check.stdout.setEncoding('utf8');
  for await (const chunk of check.stdout) {
    if (chunk.includes('external')) await runCli(['--session-dir', sessions, '--session', chunk.trim().split(' ')[1], 'external-cli']);
  }
  assert.equal((await exit)[0], 0);
  assert.ok(prefixes.length >= 4);
  assert.equal(prefixes[0], prefixes[1]);
  console.log('Pi ' + version + ' CLI / SDK system + tools SHA-256 ' + prefixes[0]);
} finally {
  close();
}
