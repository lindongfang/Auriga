import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { subscribe } from 'node:diagnostics_channel';
import { readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join, resolve, sep } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { createHost, defaultDirectory, loadSdk } from '../../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs';
import { createPiFixture } from '../../../crates/plugins/auriga-plugin-pi/host/fixture.mjs';
import { configure, discovery, environment, readJson } from './pi-profile.mjs';

const repo = process.cwd();
const cache = process.argv.includes('--cache');
let meter;
const fixture = await createPiFixture({ base: resolve('target/tmp'), onRequest });
const { dir, cwd, agent } = fixture;
const hash = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');
let trial;
let canClean = true;

subscribe('http.server.request.start', ({ request }) => {
  const log = trial;
  const parts = [];
  // The fixture sets UTF-8 on its reader. Copy bytes at the input to the
  // stream, before decoding, without disturbing the reader's backpressure.
  const push = request.push;
  request.push = function(bytes, encoding) {
    if (bytes) parts.push(Buffer.from(bytes));
    return push.call(this, bytes, encoding);
  };
  request.on('end', () => log.bodies.push(Buffer.concat(parts)));
});

function call(name, args) {
  const item = { index: 0, id: 'probe_' + name, type: 'function', function: { name, arguments: JSON.stringify(args) } };
  return [
    { choices: [{ index: 0, delta: { role: 'assistant', tool_calls: [item] }, finish_reason: null }] },
    { choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }] },
    { choices: [], usage: { prompt_tokens: 23, completion_tokens: 2, total_tokens: 25 } },
  ];
}

function onRequest({ messages, tools }) {
  const s = trial;
  const names = tools.map(t => t.function.name);
  const parent = names.includes('subagent');
  const last = messages.at(-1);
  const role = parent || !s.requests.length ? 'main' : 'child';
  const toolAt = messages.findIndex(msg => msg.role === 'tool');
  s.requests.push({
    role, system: hash(messages[0]), tools: hash(tools), history: hash(messages.slice(1)),
    prefix: hash(toolAt < 0 ? messages : messages.slice(0, toolAt)),
  });
  if (s.requests.length === 1) {
    s.tools = names;
    if (parent && s.job) {
      return call('subagent', { agent: 'scout', model: 'loopback/fixture', task: 'Return probe-only',
        output: false, async: s.mode !== 'foreground', timeoutMs: 18000 });
    }
  }
  if (last.role === 'tool') {
    if (JSON.stringify(last.content).includes('Background children require a supported')) s.noRunner = true;
  }
  if (s.mode !== 'question') return;
  if (!parent && !s.asked) {
    s.asked = true;
    return call('contact_supervisor', { reason: 'need_decision', message: 'probe-question' });
  }
  if (parent && s.questionId && !s.answered) {
    s.answered = true;
    return call('subagent_reply', { replyTo: s.questionId, message: 'probe-answer' });
  }
  if (!parent && last.role === 'tool' && JSON.stringify(last.content).includes('probe-answer')) s.received = true;
}

function watch(s, e) {
  if (e.type === 'message_end' && e.message.customType === 'subagent_supervisor_request') {
    s.questionId = e.message.details.requestId;
    s.needsReply = e.message.details.expectsReply;
  }
  if (e.type !== 'tool_execution_end' || e.toolName !== 'subagent') return;
  const d = e.result.details;
  s.toolEnded = !e.isError;
  if (s.mode === 'foreground') {
    s.foregroundIds = Boolean(d?.runId && d.results?.some(row => Number.isInteger(row.index)));
  }
  s.toolAsync = d?.asyncId;
}

function widget(s, detail) {
  const [name, lines] = detail;
  const prefix = 'PI_SUBAGENT_ASYNC_JSON:';
  if (name !== 'subagent-async' || !lines?.[0]?.startsWith(prefix)) return;
  const snapshot = JSON.parse(lines[0].slice(prefix.length));
  for (const run of snapshot.runs) {
    if (!s.runId && ['queued', 'running'].includes(run.state)) s.runId = run.id;
    if (run.id !== s.runId) continue;
    const state = (s.finished ? 'after/' : 'before/') + run.state;
    if (state !== s.states.at(-1)) s.states.push(state);
  }
}

async function waitFor(label, ready) {
  const end = Date.now() + 30000;
  while (Date.now() < end) {
    if (ready()) return;
    await delay(70);
  }
  throw Error('Timeout waiting for ' + label);
}

async function awaitTerminal(s) {
  await waitFor('background result and parent wake', () =>
    s.states.includes('after/complete') && s.requests.length >= (s.mode === 'question' ? 7 : 4) && s.wakes > 0);
  await delay(900);
  assert.match(s.runId, /^[\da-f-]{36}$/);
  const files = readdirSync(dir, { recursive: true });
  const name = files.find(file => file.endsWith(join(s.runId, 'process-terminal.json')));
  assert.ok(name, 'missing runner exit record');
  const path = realpathSync.native(join(dir, name));
  assert.ok(path.startsWith(dir + sep));
  await waitFor('runner close', () => readJson(path).state !== 'pending');
  const proof = readJson(path);
  const runner = proof.instances?.find(i => i.kind === 'runner');
  assert.equal(proof.runId, s.runId);
  assert.equal(proof.state, 'observed');
  assert.equal(runner.processInstanceId, proof.runnerProcessInstanceId);
  assert.equal(runner.exitCode, 0);
  s.runnerExit = runner.exitCode;
  canClean = true;
}

async function readOnlyViews(dispatch, state, session) {
  const native = state.native;
  const counts = () => [state.requests.length, state.runtimes, state.sessions, state.creates, state.opens, meter.samples().length];
  const baseline = counts();
  const view = (command, slot = session) =>
    dispatch({ command, native, session: slot, workspace: { cwd, trusted: true } });
  assert.ok((await view('list')).some(row => row.native === native));
  await view('observe');
  await view('observe', 'second');
  const [first, second] = await Promise.all([view('history'), view('history', 'second')]);
  assert.ok(first.length);
  assert.deepEqual(first, second);
  await view('unobserve', 'second');
  await view('unobserve');
  await view('observe');
  assert.deepEqual(await view('history'), first);
  await delay(600);
  const current = counts();
  assert.deepEqual(current, baseline, 'read-only access caused host, model, process or file activity');
  state.readOnlyChanges = current.reduce((sum, count, i) => sum + count - baseline[i], 0);
}

async function run(sdk, mode, track, enabled = true) {
  const start = meter?.samples().length;
  const s = trial = {
    activities: [], streams: [], messages: [], runtimes: 0, sessions: 0,
    mode, track, requests: [], states: [], bus: [], bodies: [], interactions: [], creates: 0, opens: 0, wakes: 0,
    job: ['foreground', 'background', 'question', 'discovery', 'continuation'].includes(mode),
  };
  const session = 'parent';
  const bus = sdk.createEventBus();
  if (track || cache) {
    for (const name of ['task:subagent:lifecycle', 'subagent:async-started', 'subagent:async-complete', 'subagent:child-status']) {
      bus.on(name, payload => s.bus.push([name, payload?.status ?? payload?.phase].filter(Boolean).join('/')));
    }
  }
  configure(agent, enabled);

  const dispatch = await createHost({
    ...sdk,
    ModelRuntime: { create: (...args) => { s.runtimes++; return sdk.ModelRuntime.create(...args); } },
    SessionManager: class extends sdk.SessionManager {
      static create(...args) { s.creates++; return sdk.SessionManager.create(...args); }
      static open(...args) { s.opens++; return sdk.SessionManager.open(...args); }
    },
    createEventBus: track ? () => bus : undefined,
    createAgentSessionServices(opts) {
      // Hold the SDK and probe subscriptions constant. Only the host gets
      // access to the bus in the tracking arm.
      if (cache) opts.resourceLoaderOptions.eventBus = bus;
      return sdk.createAgentSessionServices(opts);
    },
    async createAgentSessionFromServices(opts) {
      s.sessions++;
      const out = await sdk.createAgentSessionFromServices(opts);
      if (track || cache) out.session.subscribe(e => watch(s, e));
      return out;
    },
  }, ({ event, task_id, turn }) => {
    if (turn === 'followup') {
      if (event.type === 'finished') s.followup = event;
      return;
    }
    if (turn === 'tree' && event.type === 'finished') {
      s.tree = event;
      return;
    }
    if (turn === 'tree' && event.type === 'task_started' && event.task_id === s.runId) {
      s.reconfirmed = true;
      return;
    }
    if (event.type === 'tracking') s.tracking = true;
    if (event.type.startsWith('task_')) s.activities.push([event.type, event.task_id, Boolean(s.finished)]);
    if (s.finished && event.type === 'text') s.streams.push(task_id);
    if (event.type === 'finished') s.finished = event;
    if (event.type === 'bound') s.native = event.native;
    if (event.type === 'interaction') {
      s.interactions.push(event.kind);
      s.interactionTask = task_id;
      void dispatch({ command: 'respond', session, interaction: event.request_id, reply: false });
    }
    if (event.name === 'setWidget') widget(s, event.detail);
    if (s.finished && event.name === 'agent_settled') s.wakes++;
  });
  try {
    if (s.job && mode !== 'foreground') canClean = false;
    await dispatch({
      session, command: 'start', turn: 'probe', workspace: { cwd, trusted: mode !== 'untrusted' },
      text: mode === 'confirm' ? '/dialog' : 'probe', attachments: [], config: {},
    });
    await waitFor('host finish', () => s.finished);
    assert.ok(!s.finished.error && !s.finished.cancelled, 'host error ' + mode);
    if (s.noRunner) {
      canClean = true;
      assert.fail('plugin did not locate host SDK');
    }
    if (mode === 'continuation') {
      await dispatch({
        session, command: 'start', turn: 'tree', native: s.native, workspace: { cwd, trusted: true },
        text: '', attachments: [], config: { action: 'get_tree' },
      });
      await waitFor('read-only tree', () => s.tree);
      assert.ok(!s.tree.error && !s.tree.cancelled);
    }
    if (!canClean) await awaitTerminal(s);
    if (mode !== 'confirm') assert.ok(s.native);
    if (cache) await readOnlyViews(dispatch, s, session);
    if (mode === 'continuation' || mode === 'history') {
      await dispatch({
        session, command: 'start', turn: 'followup', native: s.native, workspace: { cwd, trusted: true },
        text: 'followup', attachments: [], config: {},
      });
      await waitFor('next user turn', () => s.followup);
      assert.ok(!s.followup.error && !s.followup.cancelled);
    }
    if (s.native) {
      s.path = sdk.SessionManager.findById(cwd, s.native, defaultDirectory(agent, cwd));
      s.entries = readFileSync(s.path, 'utf8').trim().split('\n').map(line => JSON.parse(line).type);
    }
    console.log(JSON.stringify({
      mode, track, enabled, roles: s.requests.map(x => x.role), tools: mode === 'plain' ? s.tools : undefined,
      creates: s.creates, opens: s.opens, states: s.states, bus: s.bus, wakes: s.wakes, interactions: s.interactions,
      noRunner: s.noRunner, foregroundIds: s.foregroundIds, runnerExit: s.runnerExit,
      questionAnswered: s.received, entries: s.entries?.length, tracking: s.tracking,
      reconfirmed: s.reconfirmed,
      tasks: s.activities.map(([type, , after]) => (after ? 'after/' : 'before/') + type),
    }));
    assert.equal(s.bodies.length, s.requests.length);
    s.bodies = s.bodies.map((bytes, i) => {
      const parsed = JSON.parse(bytes);
      // Only use per-field hashes if reserialization reproduces the exact wire bytes.
      assert.ok(bytes.equals(Buffer.from(JSON.stringify(parsed))), 'noncanonical wire serialization');
      const { messages, tools, ...other } = parsed;
      assert.equal(hash(tools), s.requests[i].tools);
      assert.equal(hash(messages[0]), s.requests[i].system);
      assert.equal(hash(messages.slice(1)), s.requests[i].history);
      if (cache && mode === 'background' && i === 3) {
        assert.ok(JSON.stringify(messages.at(-1).content).includes('answer'), 'missing plugin wake with child result');
      }
      s.requests[i].other = hash(other);
      s.messages.push(messages.map(m => [m.role, hash(m)]));
      return createHash('sha256').update(bytes).digest('hex');
    });
    assert.equal(Boolean(s.tracking), enabled && track && mode !== 'untrusted');
    if (!track) assert.deepEqual(s.activities, []);
    if (track && s.job) {
      const started = s.activities.filter(([type]) => type === 'task_started').map(([, id]) => id);
      const ended = s.activities.filter(([type]) => type === 'task_ended').map(([, id]) => id);
      assert.ok(started.length > 0);
      assert.equal(new Set(started).size, started.length);
      assert.deepEqual(started.sort(), ended.sort());
      if (s.runnerExit === 0) {
        assert.ok(s.activities.some(([type, id, after]) => type === 'task_started' && id === s.runId && !after));
        assert.ok(s.activities.some(([type, id, after]) => type === 'task_ended' && id === s.runId && after));
        assert.ok(s.streams.length && s.streams.every(id => started.includes(id)));
      }
    }
    if (mode === 'plain' || mode === 'untrusted') assert.equal(s.requests.length, 1);
    if (mode === 'history') assert.equal(s.requests.length, 2);
    assert.deepEqual(s.interactions, ['confirm', 'continuation'].includes(mode) ? ['confirm'] : []);
    if (mode === 'continuation') {
      assert.ok(s.reconfirmed, 'read-only tree action lost the in-flight child');
      assert.ok(s.activities.some(([type, id, after]) => type === 'task_started' && id === s.interactionTask && after));
      assert.equal(s.requests.length, 5);
      assert.equal(s.creates, 1);
      assert.equal(s.opens, 0);
    }
    if (mode !== 'confirm') assert.equal(s.tools.includes('subagent'), enabled && mode !== 'untrusted');
    if (mode === 'foreground') {
      assert.deepEqual(s.requests.map(x => x.role), ['main', 'child', 'main']);
      if (track) {
        assert.ok(s.toolEnded && s.foregroundIds);
        assert.ok(s.bus.includes('task:subagent:lifecycle/started') && s.bus.includes('task:subagent:lifecycle/completed'));
      }
    }
    if (mode === 'background') {
      assert.equal(s.requests.length, 4);
      assert.equal(s.requests.filter(r => r.role === 'child').length, 1);
      if (track) assert.ok(s.toolAsync && s.toolAsync === s.runId);
    }
    if (mode === 'question') {
      assert.ok(s.asked && s.needsReply && s.answered && s.received);
      assert.equal(s.requests.length, 7);
    }
    if (s.runnerExit === 0 && track) {
      assert.ok(s.bus.includes('subagent:async-started') && s.bus.includes('subagent:async-complete'));
    }
    return s;
  } finally {
    await dispatch({ session, command: 'close' });
    if (cache && s.path) {
      const metrics = s.metrics = meter.measure(meter.samples().slice(start), s.path);
      assert.deepEqual([s.runtimes, s.sessions, s.creates, s.opens], [1, 1, 1, 0]);
      assert.equal(metrics.runners, Number(mode === 'background'));
      assert.deepEqual(metrics.sessions.main.entries, s.entries);
      assert.equal(Boolean(metrics.sessions.child), s.job);
      const writes = Object.fromEntries(Object.entries(metrics.sessions).map(([role, value]) => [role, value.writes.length]));
      console.log(JSON.stringify({ mode, track, runtimes: s.runtimes, sessions: s.sessions, runners: metrics.runners, writes,
        readOnlyChanges: s.readOnlyChanges, bodyHashes: s.bodies, prefixHashes: s.requests.map(row => row.prefix) }));
    }
  }
}

async function pair(sdk, mode) {
  const off = await run(sdk, mode, false);
  const control = mode !== 'plain' ? compare(mode, 'off/off', off, await run(sdk, mode, false)) : undefined;
  const tracked = compare(mode, 'off/on', off, await run(sdk, mode, true));
  if (cache) assert.deepEqual(tracked, control, 'message difference positions changed with tracking');
  return off;
}

function compare(mode, comparison, off, on) {
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const equal = Object.fromEntries(['system', 'tools', 'prefix', 'history'].map(key =>
    [key, on.requests.map((r, i) => r[key] === off.requests[i]?.[key])]));
  console.log(JSON.stringify({ mode, comparison, equal, raw: on.bodies.map((h, i) => h === off.bodies[i]),
    entryTypesEqual: same(on.entries, off.entries) }));
  assert.deepEqual(on.requests.map(r => r.role), off.requests.map(r => r.role));
  assert.deepEqual([on.creates, on.opens], [off.creates, off.opens]);
  assert.deepEqual(on.entries, off.entries);
  assert.ok(equal.tools.every(Boolean) && equal.system.every(Boolean) && equal.prefix.every(Boolean));
  assert.equal(on.bodies[0], off.bodies[0]);
  if (cache) {
    assert.deepEqual(on.metrics, off.metrics);
    assert.deepEqual(on.requests.map(r => r.other), off.requests.map(r => r.other));
    const changed = [];
    for (const [i, messages] of on.messages.entries()) {
      const baseline = off.messages[i];
      assert.deepEqual(messages.map(([role]) => role), baseline.map(([role]) => role));
      for (const [j, [role, h]] of messages.entries()) {
        if (h === baseline[j][1]) continue;
        const wake = mode === 'background' && i === 3 && j === messages.length - 1 && role === 'user';
        assert.ok(wake || (role === 'tool' && mode !== 'history'), 'unexpected changed message');
        changed.push([i + 1, j + 1, role]);
      }
      if (!changed.some(([n]) => n === i + 1)) assert.equal(on.bodies[i], off.bodies[i]);
    }
    console.log(JSON.stringify({ mode, comparison, changed }));
    return changed;
  }
}

try {
  const env = environment(fixture);
  for (const k of Object.keys(process.env)) if (!(k in env)) delete process.env[k];
  Object.assign(process.env, env, { PI_INTERCOM_ASK_TIMEOUT_MS: '8000' });
  process.chdir(cwd);
  if (cache) {
    const preload = new URL('./pi-cache-meter.mjs', import.meta.url);
    process.env.AURIGA_PI_PROBE = dir;
    process.env.NODE_OPTIONS = '--import=' + preload.href;
    meter = await import(preload);
  }
  const sdk = await loadSdk();
  assert.equal(sdk.VERSION, '1.12.0');
  if (cache) {
    for (const mode of ['history', 'foreground', 'background']) await pair(sdk, mode);
  } else if (process.argv.includes('--continuation')) {
    writeFileSync(join(agent, 'extensions', 'wake.ts'), [
      'export default function(pi) {',
      '  let count = 0;',
      '  pi.on("agent_start", async (_,ctx) => {',
      '    if (++count === 2) await ctx.ui.confirm("wake", "confirm");',
      '  });',
      '}',
    ].join('\n'));
    await run(sdk, 'continuation', true);
  } else if (discovery) await run(sdk, 'discovery', true);
  else {
    const plain = await run(sdk, 'plain', false, false);
    const installed = await pair(sdk, 'plain');
    const first = plain.requests[0], second = installed.requests[0];
    console.log(JSON.stringify({ comparison: 'plugin off/on', equalSystem: first.system === second.system,
      equalTools: first.tools === second.tools, toolCounts: [plain.tools.length, installed.tools.length] }));
    await run(sdk, 'untrusted', true);
    await pair(sdk, 'foreground');
    await pair(sdk, 'background');
    await run(sdk, 'question', true);
    await run(sdk, 'confirm', true);
  }
} catch (error) {
  console.error(trial?.states, trial?.bus, trial?.wakes, trial?.requests.map(x => x.role), error);
  process.exitCode = 1;
} finally {
  process.chdir(repo);
  if (canClean) {
    // Let Windows release the extension's working directory between cleanup attempts.
    for (let attempt = 0; ; attempt++) {
      try {
        fixture.close();
        break;
      } catch (error) {
        if (error.code !== 'EBUSY' || attempt === 2) throw error;
        await delay(500);
      }
    }
  } else console.error('Runner not verified. Fixture retained at', dir);
}
process.exit(process.exitCode ?? 0);
