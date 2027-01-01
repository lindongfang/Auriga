import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';

/**
 * 真 SDK 测试使用临时资料目录与仅绑定回环的本地模型替身。
 * @param {{base?: string, onRequest?: (request: any) => object[] | undefined}} [options]
 */
export async function createPiFixture({ base = 'target', onRequest } = {}) {
  const root = process.env.PI_MANAGED_INSTALL_ROOT || join(homedir(), '.pi', 'agent', 'install');
  mkdirSync(base, { recursive: true });
  const dir = mkdtempSync(join(resolve(base), 'pi-roundtrip-'));
  const cwd = join(dir, 'app', 'one');
  const agent = join(dir, 'agent');
  const env = { ...process.env, PI_MANAGED_INSTALL_ROOT: root, PI_OFFLINE: '1',
    PI_CODING_AGENT_DIR: agent, PI_CODING_AGENT_SESSION_DIR: '', AURIGA_PI_TEST_CWD: cwd };
  /** @type {string[]} */
  const prefixes = [];
  const server = createServer((req, res) => {
    let body = '';
    req.setEncoding('utf8');
    req.on('data', part => { body += part; });
    req.on('end', () => {
      const request = JSON.parse(body);
      const { messages, tools } = request;
      const prefix = JSON.stringify([messages[0], tools]);
      assert.ok(messages[0].content.length > 100 && tools.length > 0);
      prefixes.push(createHash('sha256').update(prefix).digest('hex'));
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      const common = { id: 'local', object: 'chat.completion.chunk', model: 'fixture', created: 1 };
      const parts = onRequest?.(request) ?? [
        { choices: [{ index: 0, delta: { role: 'assistant', content: 'answer\u2028\u2029' }, finish_reason: null }] },
        { choices: [{ index: 0, delta: {}, finish_reason: 'stop' }] },
        { choices: [], usage: { prompt_tokens: 23, completion_tokens: 2, total_tokens: 25 } },
      ];
      for (const part of parts) res.write('data: ' + JSON.stringify({ ...common, ...part }) + '\n\n');
      res.end('data: [DONE]\n\n');
    });
  });
  function close() {
    server.close();
    rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
  }
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    const address = server.address();
    assert.ok(address && typeof address !== 'string');
    mkdirSync(cwd, { recursive: true });
    mkdirSync(join(agent, 'extensions'), { recursive: true });
    writeFileSync(join(agent, 'models.json'), JSON.stringify({ providers: { loopback: {
      api: 'openai-completions', baseUrl: 'http://127.0.0.1:' + address.port + '/v1',
      apiKey: randomUUID(), models: [{ id: 'fixture' }],
    } } }));
    writeFileSync(join(agent, 'settings.json'), JSON.stringify({ defaultProvider: 'loopback', defaultModel: 'fixture' }));
    const skill = join(agent, 'skills', 'fixture');
    mkdirSync(skill, { recursive: true });
    writeFileSync(join(skill, 'SKILL.md'), '---\nname: fixture\ndescription: Offline integration test\n---\nLocal skill body');
    writeFileSync(join(agent, 'extensions', 'dialog.ts'), [
      'export default function(pi) {',
      'pi.registerCommand("dialog", {handler: async (_,ctx) => {',
      '  if (await ctx.ui.confirm("title","body")) ctx.ui.notify(await ctx.ui.editor("edit","before"));',
      '}});',
      'pi.registerCommand("expire", {handler: async (_,ctx) => {',
      '  await ctx.ui.confirm("timeout","body",{ timeout: 40 });',
      '}});',
      '}',
    ].join('\n'));
    return { dir, cwd, agent, env, root, prefixes, close, model: 'loopback/fixture' };
  } catch (error) {
    close();
    throw error;
  }
}
