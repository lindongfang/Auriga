// Windows, after npm run build. Only the model endpoint is scripted.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { withDrivers } from '../../../crates/auriga-node/tests/driver-fixture.mjs';
import { until } from '../../../crates/auriga-node/tests/edge.mjs';
import { start } from '../../../crates/auriga-node/tests/node-fixture.mjs';
import { pairedClients, web } from './activity-ui.mjs';
import { nativeComplete, records, withDaemon } from './codex-fixture.mjs';

async function respond(req, res, trial) {
  if (!req.url.endsWith('/responses')) return res.writeHead(404).end();
  req.setEncoding('utf8');
  let body = '';
  for await (const chunk of req) body += chunk;
  const last = JSON.parse(body).input.at(-1);
  const step = last.type === 'function_call_output' ? last.call_id : last.content[0].text;
  assert.ok(!trial.seen.has(step), 'Duplicate step ' + step);
  trial.seen.add(step);
  const send = value => res.write('data: ' + JSON.stringify(value) + '\n\n');
  const id = 'resp_' + step;
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  send({ type: 'response.created', response: { id, status: 'in_progress' } });
  const call = (key, name, args, namespace) => ({
    type: 'function_call', id: 'fc_' + key, call_id: key, name, namespace, arguments: JSON.stringify(args),
  });
  let item;
  switch (step) {
    case 'seed':
      break;
    case 'parent':
      item = call('spawn', 'spawn_agent', { message: 'child' }, 'multi_agent_v1');
      break;
    case 'spawn':
      trial.child = JSON.parse(last.output).agent_id;
      assert.ok(trial.child);
      if (trial.first === 'tool_call') await trial.second.promise;
      item = call('question', 'request_user_input', { questions: [{
        id: 'kind', header: 'Kind', question: 'Select kind', options: [
          { label: 'One', description: 'Pick one' }, { label: 'Two', description: 'Pick two' },
        ],
      }] }, 'message_user');
      break;
    case 'child':
      if (trial.first === 'user_input') await trial.second.promise;
      item = call('command', 'exec_command', { cmd: 'Get-Location', login: false });
      break;
    case 'command':
      assert.match(last.output, /rejected by user/);
      trial.denied = true;
      await trial.finish.promise;
      break;
    case 'question':
      assert.deepEqual(JSON.parse(last.output).answers.kind.answers, ['Two']);
      trial.answered = true;
      break;
    default:
      assert.fail('Unexpected model step ' + step);
  }
  item ??= { type: 'message', role: 'assistant', id: 'msg_' + step, content: [] };
  send({ type: 'response.output_item.added', item, output_index: 0 });
  if (item.type === 'message') {
    const text = 'done-' + step;
    send({ type: 'response.output_text.delta', delta: text, output_index: 0, content_index: 0, item_id: item.id });
    item.content.push({ type: 'output_text', text, annotations: [] });
  }
  send({ type: 'response.output_item.done', item, output_index: 0 });
  send({ type: 'response.completed', response: {
    id, status: 'completed', output: [item], usage: { input_tokens: 12, output_tokens: 5, total_tokens: 17 },
  } });
  res.end();
}

async function checkPage(tab, label, scopes) {
  const expected = scopes.map(scope => scope === 'tool_call' ? '工具审批' : '回答问题').sort();
  await until(async () => {
    const view = await tab.read(() => {
      const visible = el => el?.checkVisibility({ visibilityProperty: true, opacityProperty: true });
      const text = el => visible(el) ? el.textContent : null;
      const menu = document.querySelector('#menu');
      if (visible(menu)) menu.click();
      const list = text(document.querySelector('.session[aria-current="true"] .activity'));
      if (menu?.getAttribute('aria-expanded') === 'true') document.querySelector('#shade').click();
      const detail = text(document.querySelector('#turn-status .activity'));
      const result = text(document.querySelector('#turn-status .turn-result'));
      const cards = [...document.querySelectorAll('#approvals .approval')].map(form => {
        if (!visible(form) || !visible(form.querySelector('.eyebrow'))) return 'hidden';
        return form.querySelector('.eyebrow').textContent.split(' · ')[0];
      }).sort();
      return { list, detail, result, cards };
    });
    return view.list === label && view.detail === label && view.cards.join() === expected.join()
      && (scopes.length > 0 || view.result === '主回合已完成');
  }, label + ' with ' + scopes.join());
}

// A pending native request can otherwise keep the isolated daemon alive after a failed assertion.
async function interruptTrial(env, trial) {
  if (!trial.root) return;
  await withDaemon(env, async rpc => {
    let id = 2;
    for (const threadId of [trial.child, trial.root].filter(Boolean)) {
      const { thread } = await rpc(id++, 'thread/read', { threadId, includeTurns: false });
      if (thread.status.type !== 'active') continue;
      const start = records(env.CODEX_HOME, threadId).findLast(row => row.payload.type === 'task_started');
      if (start) await rpc(id++, 'turn/interrupt', { threadId, turnId: start.payload.turn_id });
    }
  });
}

async function exercise(fixture, trial) {
  const node = await start({ ...fixture, web }, join(fixture.temp, 'dual'));
  const device = await node.pair('observer');
  const api = (path, body) => node.api(path, body, device.access_token);
  const { workspace_id } = (await api('snapshot')).workspaces[0];
  const { session_id } = await api('sessions', {
    workspace_id, driver_id: 'builtin.codex', idempotency_key: randomUUID(),
  });
  const session = snap => snap.sessions.find(s => s.session_id === session_id);
  const turn = async text => api('turns', {
    session_id, lease_epoch: session(await api('snapshot')).lease_epoch, text, idempotency_key: randomUUID(),
  });
  const home = fixture.env.CODEX_HOME;
  await pairedClients(node, fixture.temp, async (desktop, phone) => {
    const pages = (label, scopes) => Promise.all([desktop, phone].map(tab => checkPage(tab, label, scopes)));
    assert.deepEqual(await Promise.all([desktop, phone].map(tab => tab.read(() => innerWidth))), [1280, 390]);
    await phone.act('Network.enable');
    await phone.act('Network.emulateNetworkConditions', {
      offline: false, latency: 160, downloadThroughput: -1, uploadThroughput: -1,
    });
    await turn('seed');
    await until(async () => session(await api('snapshot')).state === 'completed', 'seed turn');
    const root = session(await api('snapshot')).native_ref;
    assert.ok(root);
    trial.root = root;
    // Default mode returned isBlocking=false in the 0.180.0 control.
    await withDaemon(fixture.env, rpc => rpc(2, 'thread/settings/update', {
      threadId: root,
      collaborationMode: { mode: 'plan', settings: {
        model: 'gpt-5.4', reasoning_effort: null, developer_instructions: null,
      } },
    }), true);
    await turn('parent');
    const epoch = session(await api('snapshot')).lease_epoch;
    async function check(status, label, scopes, mainDone = false) {
      let snap;
      await until(async () => {
        if (trial.error) throw trial.error;
        snap = await api('snapshot');
        return session(snap).activity.status === status && snap.approvals.length === scopes.length
          && (!mainDone || session(snap).state === 'completed');
      }, status + ' with ' + scopes.join());
      assert.equal(session(snap).native_ref, root);
      assert.deepEqual(session(snap).activity, { status, scope: 'tasks', sync: 'current' });
      assert.deepEqual(snap.approvals.map(p => p.scope).sort(), scopes);
      for (const pending of snap.approvals) {
        assert.equal(pending.session_id, session_id);
        assert.equal(pending.lease_epoch, epoch);
      }
      await pages(label, scopes);
      console.log('PASS', trial.first, 'first', status, scopes.join() || 'no cards', 'node + desktop + mobile');
      return snap.approvals;
    }
    const [first] = trial.first === 'tool_call'
      ? await check('waiting_approval', '待审批', ['tool_call'])
      : await check('waiting_input', '待回复', ['user_input']);
    trial.second.resolve();
    const both = await check('waiting_approval', '待审批', ['tool_call', 'user_input']);
    const tool = both.find(p => p.scope === 'tool_call');
    const input = both.find(p => p.scope === 'user_input');
    assert.notEqual(input.approval_id, tool.approval_id);
    assert.equal(first.approval_id, both.find(p => p.scope === trial.first).approval_id);
    const question = JSON.parse(input.detail_json);
    const command = JSON.parse(tool.detail_json);
    assert.equal(question.isBlocking, true);
    assert.equal(question.threadId, root);
    assert.equal(question.itemId, 'question');
    assert.ok(question.turnId && command.turnId);
    assert.equal(command.threadId, trial.child);
    assert.notEqual(root, trial.child);
    assert.equal(command.itemId, 'command');
    const before = await phone.read(() => performance.timeOrigin);
    await phone.act('Page.reload', { ignoreCache: true });
    await until(async () => await phone.read(() => performance.timeOrigin) > before, 'phone reload');
    await pages('待审批', ['tool_call', 'user_input']);
    await withDaemon(fixture.env, async rpc => {
      const read = async (id, threadId, flag) => {
        const { thread } = await rpc(id, 'thread/read', { threadId, includeTurns: false });
        assert.equal(thread.id, threadId);
        assert.ok(thread.status.activeFlags?.includes(flag), flag);
        return thread;
      };
      await read(2, root, 'waitingOnUserInput');
      const child = await read(3, trial.child, 'waitingOnApproval');
      assert.equal(child.parentThreadId, root);
    });
    console.log('PASS both native waits and mobile reload with 160 ms latency');
    const replay = (item, decision) => node.api('approvals', {
      approval_id: item.approval_id, lease_epoch: epoch, idempotency_key: randomUUID(), ...decision,
    }, device.access_token, 409);
    await phone.read(() => [...document.querySelectorAll('#approvals .danger:enabled')]
      .find(button => button.textContent === '拒绝' &&
        button.checkVisibility({ visibilityProperty: true, opacityProperty: true })).click());
    const [remaining] = await check('waiting_input', '待回复', ['user_input']);
    assert.equal(remaining.approval_id, input.approval_id);
    await until(() => trial.denied, 'native command rejection');
    await replay(tool, { decision: 'deny' });
    await desktop.read(() => {
      const select = document.querySelector('#approvals select');
      select.value = 'Two';
      select.dispatchEvent(new Event('change', { bubbles: true }));
      select.form.querySelector('button.primary:enabled').click();
    });
    await check('running', '运行中', [], true);
    assert.ok(trial.answered);
    await replay(input, { decision: 'input', value: 'One' });
    await until(() => nativeComplete(home, root, 'done-question'), 'native parent completion');
    assert.ok(!nativeComplete(home, trial.child, 'done-command'));
    trial.finish.resolve();
    await check('idle', '空闲', [], true);
    await until(() => nativeComplete(home, trial.child, 'done-command'), 'native child completion');
    for (const detail of [question, command]) {
      const starts = records(home, detail.threadId).filter(r => r.payload.type === 'task_started');
      assert.equal(starts.at(-1).payload.turn_id, detail.turnId);
    }
    assert.deepEqual([...trial.seen].sort(), ['child', 'command', 'parent', 'question', 'seed', 'spawn']);
    console.log('PASS native turn IDs, command denied, answer Two, duplicate decisions rejected (409)');
  });
}

for (const first of ['tool_call', 'user_input']) {
  await withDrivers(async fixture => {
    const trial = { first, second: Promise.withResolvers(), finish: Promise.withResolvers(), seen: new Set() };
    const server = createServer((req, res) => respond(req, res, trial).catch(error => {
      trial.error ??= error;
      res.destroy();
    }));
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    try {
      const path = join(fixture.env.CODEX_HOME, 'config.toml');
      const config = readFileSync(path, 'utf8');
      const local = /^base_url = "http:\/\/127\.0\.0\.1:\d+\/v1"$/m;
      assert.match(config, local);
      writeFileSync(path, config.replace(local, 'base_url = "http://127.0.0.1:' + server.address().port + '/v1"'));
      await exercise(fixture, trial);
      if (trial.error) throw trial.error;
    } catch (error) {
      await interruptTrial(fixture.env, trial).catch(reason => console.error('Fixture interrupt failed', reason));
      throw error;
    } finally {
      trial.second.resolve();
      trial.finish.resolve();
      server.closeAllConnections();
      server.close();
    }
  });
}
