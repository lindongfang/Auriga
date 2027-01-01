import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { createInterface } from 'node:readline';

const digest = value => createHash('sha256').update(value).digest('hex');
const base = resolve('target');
mkdirSync(base, { recursive: true });
assert.equal(realpathSync.native(base), base);
const dir = mkdtempSync(join(base, 'cx-status-'));
const home = join(dir, 'home');
const cwd = join(dir, 'ws');
const tmp = join(dir, 'tmp');
for (const path of [home, cwd, tmp]) mkdirSync(path);
const env = { CODEX_HOME: home, TMP: tmp, TEMP: tmp, NO_PROXY: '127.0.0.1,localhost' };
for (const [key, value] of Object.entries(process.env)) {
  if (/^(systemroot|comspec|windir|pathext|userprofile|localappdata|appdata|programfiles|programdata)$/i.test(key)) env[key] = value;
  if (/^path$/i.test(key)) env[key] = value.split(';').filter(p => !/windowsapps/i.test(p)).join(';');
}

function sessionFiles() {
  const folder = join(home, 'sessions');
  if (!existsSync(folder)) return [];
  return readdirSync(folder, { recursive: true }).filter(f => f.endsWith('.jsonl'))
    .sort().map(f => digest(readFileSync(join(folder, f))));
}

function modelAction(s, last) {
  const text = last?.role === 'user' && last.content[0]?.text;
  const tool = (namespace, name, args) => ({ namespace, name, arguments: JSON.stringify(args) });
  const question = () => tool('message_user', 'request_user_input', { questions: [{
    id: 'kind', header: 'Kind', question: 'Select kind', options: [
      { label: 'One', description: 'Pick one' }, { label: 'Two', description: 'Pick two' },
    ],
  }] });
  if (text === 'probe') {
    if (s.mode === 'plan') return question();
    if (s.mode !== 'plain') return tool('multi_agent_v1', 'spawn_agent', { message: 'child-probe' });
  }
  if (text === 'child-probe') {
    if (s.mode === 'child-input') return question();
    if (s.mode === 'ask' || s.mode === 'auto') return tool(undefined, 'exec_command', { cmd: 'Get-Location', login: false });
  }
  if (last?.type === 'function_call_output' && typeof last.output === 'string') {
    if (last.output.includes('"agent_id"')) {
      const id = JSON.parse(last.output).agent_id;
      if (s.mode !== 'background') return tool('multi_agent_v1', 'wait_agent', { targets: [id], timeout_ms: 30000 });
    }
    if (last.output.includes('only be used by the root thread')) s.rootOnly = true;
    if (last.output.includes('rejected by user')) s.declined = true;
    if (last.output.includes('Process exited with code 0')) s.executed = true;
  }
}

async function model(req, res, s) {
  if (!req.url.endsWith('/responses')) return res.writeHead(404).end();
  let body = '';
  req.setEncoding('utf8');
  for await (const chunk of req) body += chunk;
  const { instructions, tools, input } = JSON.parse(body);
  const last = input.at(-1);
  const system = input.filter(x => x.role === 'system' || x.role === 'developer');
  assert.ok((instructions || system.length) && tools.length && input.length);
  const content = input.map(({ id, ...message }) => message);
  const phase = last?.role === 'user' ? last.content[0].text : 'follow-up';
  const hash = value => digest(JSON.stringify(value));
  const prefix = last?.type === 'function_call_output' ? content.slice(0, -1) : content;
  const i = s.requests.push({
    phase, rawInput: hash(input), content: hash(content), prefix: hash(prefix),
    system: hash([instructions, system.map(({ id, ...message }) => message)]), tools: hash(tools),
  });
  assert.ok(i < 9, 'unexpected model loop');
  if (s.mode === 'failure' && phase === 'child-probe') {
    return res.writeHead(400, { 'content-type': 'application/json' })
      .end(JSON.stringify({ error: { message: 'probe error', type: 'invalid_request_error' } }));
  }
  const send = data => res.write('data: ' + JSON.stringify(data) + '\n\n');
  const id = 'resp_' + i;
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  send({ type: 'response.created', response: { id, status: 'in_progress' } });
  if (s.mode === 'background' && last?.role === 'user' && last.content[0]?.text === 'child-probe') {
    s.childHeld.resolve();
    await s.release.promise;
  }
  const action = modelAction(s, last);
  const item = action
    ? { type: 'function_call', id: 'fc_' + i, call_id: 'call_' + i, ...action }
    : { type: 'message', role: 'assistant', id: 'msg_' + i, content: [] };
  send({ type: 'response.output_item.added', item, output_index: 0 });
  if (!action) {
    send({ type: 'response.output_text.delta', delta: 'done', output_index: 0, content_index: 0, item_id: item.id });
    item.content.push({ type: 'output_text', text: 'done', annotations: [] });
  }
  send({ type: 'response.output_item.done', item, output_index: 0 });
  send({ type: 'response.completed', response: {
    id, status: 'completed', output: [item], usage: { input_tokens: 12, output_tokens: 5, total_tokens: 17 },
  } });
  res.end();
}

function observe(s, { method, params: p, id }) {
  if (!s.root || !p?.threadId) return;
  const item = p.item;
  if (method === 'item/completed' && item?.tool === 'spawnAgent' && item.senderThreadId === s.root) {
    s.child = item.receiverThreadIds[0];
    assert.ok(s.child && s.child !== s.root);
  }
  const thread = p.threadId === s.root ? 'main' : p.threadId === s.child ? 'child' : undefined;
  if (!thread) return;
  const record = event => s.events.push(thread + '/' + event);
  if (method === 'thread/status/changed') record([p.status.type, ...(p.status.activeFlags ?? [])].join('/'));
  if (method === 'turn/started') record('start');
  if (method === 'turn/completed') record(p.turn.status);
  if (item?.type === 'collabAgentToolCall') record([item.tool, item.status, item.agentsStates[s.child]?.status].filter(Boolean).join('/'));
  if (item?.type === 'commandExecution') record('command/' + item.status);
  if (id != null) {
    s.pending = { thread: p.threadId, id };
    record([method, p.kind, p.isBlocking].filter(x => x !== undefined).join('/'));
  }
  if (method === 'serverRequest/resolved') {
    assert.deepEqual(s.pending, { thread: p.threadId, id: p.requestId });
    record('resolved');
    s.pending = null;
  }
}

async function snapshot(s, rpc) {
  const atEvent = sessionFiles();
  await sleep(350);
  const before = sessionFiles();
  const { thread } = await rpc('thread/read', { threadId: s.child, includeTurns: false });
  assert.equal(thread.id, s.child);
  assert.equal(thread.parentThreadId, s.root);
  assert.equal(thread.turns.length, 0);
  const list = await rpc('thread/list', { cwd, sourceKinds: ['subAgentThreadSpawn'], useStateDbOnly: true, modelProviders: [] });
  const row = list.data.find(t => t.id === s.child);
  s.queries.push({ read: thread.status.type, list: row?.status.type, listParent: row?.parentThreadId === s.root,
    listSourceParent: row?.source?.subAgent?.thread_spawn?.parent_thread_id === s.root,
    beforeStable: JSON.stringify(atEvent) === JSON.stringify(before),
    duringStable: JSON.stringify(sessionFiles()) === JSON.stringify(before) });
}

let trial, previous;
const server = createServer((req, res) => model(req, res, trial).catch(err => {
  trial.fail(err);
  res.destroy();
}));

async function run(mode, track = true, query = false) {
  const failure = Promise.withResolvers();
  const s = trial = {
    mode, requests: [], events: [], methods: [], queries: [], fail: failure.reject,
    childHeld: Promise.withResolvers(), release: Promise.withResolvers(),
  };
  const proc = spawn('codex.exe', ['app-server'], { env, cwd, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] });
  const exited = once(proc, 'exit');
  const send = msg => proc.stdin.write(JSON.stringify(msg) + '\n');
  const replies = new Map();
  const rpc = (method, params) => new Promise((resolve, reject) => {
    const id = s.methods.push(method);
    replies.set(id, m => m.error ? reject(Error(method + ' ' + m.error.code)) : resolve(m.result));
    send({ method, id, params });
  });
  const finished = new Set();
  const parentDone = Promise.withResolvers(), bothDone = Promise.withResolvers();
  const lines = createInterface({ input: proc.stdout });
  lines.on('line', line => {
    try {
      const msg = JSON.parse(line);
      if (!msg.method) return replies.get(msg.id)?.(msg);
      if (track) observe(s, msg);
      if (msg.id != null) {
        const approval = msg.method === 'item/commandExecution/requestApproval';
        assert.ok(approval || msg.method === 'item/tool/requestUserInput');
        send({ id: msg.id, result: approval ? { decision: 'decline' } : { answers: { kind: { answers: ['One'] } } } });
      }
      if (msg.method !== 'turn/completed') return;
      const childFailure = mode === 'failure' && msg.params.threadId !== s.root;
      assert.equal(msg.params.turn.status, childFailure ? 'failed' : 'completed');
      finished.add(msg.params.threadId);
      if (finished.has(s.root)) parentDone.resolve();
      if (finished.has(s.root) && finished.size === 2) bothDone.resolve();
    } catch (e) { s.fail(e); }
  });
  const timer = setTimeout(() => s.fail(Error('timeout ' + mode + ' ' + s.events.join(','))), 25000);
  const initialFiles = sessionFiles().length;
  async function execute() {
    await rpc('initialize', { clientInfo: { name: 'auriga', title: 'Auriga', version: '0.1.0' },
      capabilities: { experimentalApi: true, requiredHumanApproval: true, requestAttestation: false } });
    send({ method: 'initialized' });
    if (mode === 'cold-read') {
      Object.assign(s, previous);
      await snapshot(s, rpc);
      return;
    }
    const { thread } = await rpc('thread/start', {
      cwd, approvalPolicy: mode === 'auto' ? 'on-request' : 'untrusted', approvalsReviewer: 'user', sandbox: 'read-only',
    });
    s.root = thread.id;
    const collaborationMode = mode === 'plan'
      ? { mode: 'plan', settings: { model: 'gpt-5.4', reasoning_effort: null, developer_instructions: null } } : undefined;
    await rpc('turn/start', { threadId: s.root, input: [{ type: 'text', text: 'probe' }], collaborationMode });
    await parentDone.promise;
    if (mode === 'plain' || mode === 'plan') return;
    if (mode === 'background') {
      await s.childHeld.promise;
      assert.equal(finished.size, 1);
      if (query) await snapshot(s, rpc);
      s.release.resolve();
    }
    await bothDone.promise;
    if (query) {
      await snapshot(s, rpc);
      previous = { root: s.root, child: s.child };
    }
  }
  try {
    await Promise.race([execute(), failure.promise, exited.then(() => { throw Error('app-server exited'); })]);
  } finally {
    clearTimeout(timer);
    s.release.resolve();
    proc.stdin.end();
    const stop = setTimeout(() => proc.kill(), 3000);
    await exited;
    clearTimeout(stop);
    lines.close();
  }
  const { requests, methods, events, queries } = s;
  const files = sessionFiles().length - initialFiles;
  console.log(JSON.stringify({ mode, track, events, queries, files, methods, calls: requests.length,
    rootOnly: s.rootOnly, declined: s.declined, executed: s.executed }));
  assert.ok(!s.pending);
  if (mode === 'cold-read') {
    assert.equal(requests.length, 0);
    return;
  }
  if (track) {
    assert.ok(events.includes('main/completed'));
    if (mode === 'failure') assert.ok(events.includes('child/failed') && events.includes('main/wait/failed/errored'));
    else if (!['plain', 'plan'].includes(mode)) assert.ok(events.includes('child/completed'));
    if (mode === 'background') {
      assert.ok(events.indexOf('main/completed') < events.indexOf('child/completed'));
      if (query) assert.deepEqual(queries.map(q => q.read), ['active', 'idle']);
    }
    if (mode === 'ask') {
      assert.ok(s.declined && events.includes('child/resolved') && events.includes('child/active/waitingOnApproval'));
      assert.ok(events.some(e => e.startsWith('child/item/commandExecution/requestApproval/')));
    }
    if (mode === 'auto') assert.ok(s.executed && events.includes('child/command/completed') &&
      !events.some(e => e.includes('requestApproval')));
    if (mode === 'child-input') assert.ok(s.rootOnly && !events.some(e => e.includes('requestUserInput')));
    if (mode === 'plan') assert.ok(events.includes('main/item/tool/requestUserInput/true') && events.includes('main/resolved'));
  }
  return { requests, methods, files };
}

try {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  writeFileSync(join(home, 'config.toml'), [
    'model_provider = "local"', 'model = "gpt-5.4"', 'check_for_update_on_startup = false',
    '[model_providers.local]', 'name = "Local probe"', 'base_url = "http://127.0.0.1:' + server.address().port + '/v1"',
    'wire_api = "responses"', 'requires_openai_auth = false', '[windows]', 'sandbox = "unelevated"',
  ].join('\n'));
  console.log(execFileSync('codex.exe', ['--version'], { env, cwd, windowsHide: true, encoding: 'utf8' }).trim());
  for (const mode of ['plain', 'background']) {
    const control = await run(mode, false);
    const off = await run(mode, false);
    const on = await run(mode);
    assert.equal(on.requests.length, mode === 'plain' ? 1 : 3);
    assert.equal(on.files, mode === 'plain' ? 1 : 2);
    assert.deepEqual(on.methods, ['initialize', 'thread/start', 'turn/start']);
    for (const [comparison, sample] of [['off/off', control], ['off/on', on]]) {
      assert.equal(sample.requests.length, off.requests.length);
      assert.deepEqual(sample.methods, off.methods);
      assert.equal(sample.files, off.files);
      for (const row of off.requests) {
        const matches = sample.requests.filter(x => x.phase === row.phase);
        assert.equal(matches.length, 1);
        const same = Object.fromEntries(['rawInput', 'content', 'prefix', 'system', 'tools'].map(k => [k, row[k] === matches[0][k]]));
        console.log(JSON.stringify({ mode, comparison, phase: row.phase, same }));
        assert.ok(same.tools && same.system && same.prefix);
        if (row.phase !== 'follow-up') assert.ok(same.content);
      }
    }
  }
  await run('background', true, true);
  await run('cold-read', false);
  for (const mode of ['ask', 'auto', 'child-input', 'failure', 'plan']) await run(mode);
} finally {
  server.closeAllConnections();
  server.close();
  assert.equal(dirname(dir), base);
  assert.match(basename(dir), /^cx-status-[a-zA-Z0-9]{6}$/);
  assert.equal(realpathSync.native(dir), dir);
  rmSync(dir, { recursive: true, maxRetries: 5 });
}
