// NPKG-007。只验证测试工具及放行顺序。与普通/安装桌面的实收分开计数。
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { copyFileSync, constants, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { isAbsolute, join } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as delay } from 'node:timers/promises'

const [parent, acp, codex] = process.argv.slice(2)
assert.ok([parent, acp, codex].every(p => isAbsolute(p)))
const root = parent
function prepare(tag, source, args) {
  const nonce = randomUUID().replaceAll('-', '')
  const root = join(parent, 'npkg-' + nonce)
  mkdirSync(root, { mode: 0o700 })
  const dir = join(root, tag)
  mkdirSync(dir)
  const bin = join(dir, 'npkg-' + tag + (process.platform === 'win32' ? '.exe' : ''))
  copyFileSync(source, bin, constants.COPYFILE_EXCL)
  const guide = join(dir, 'driver.txt')
  const idle = flags => {
    const item = spawnSync(bin, flags, { windowsHide: true, input: '', timeout: 10000, encoding: 'utf8' })
    assert.equal(item.status, 0)
    assert.ok(!readdirSync(dir).some(f => f.endsWith('.jsonl')))
    if (tag === 'codex') assert.match(item.stdout, /standby/)
  }
  idle(args)
  writeFileSync(guide, 'unrelated')
  idle(args)
  writeFileSync(guide, 'v1 ' + tag + ' ' + nonce)
  idle([])
  return { tag, bin, dir, args, nonce }
}

async function controlled(fixture, run, expectedFailure) {
  const { bin, args, tag, dir, nonce } = fixture
  const before = new Set(readdirSync(dir))
  const proc = spawn(bin, args, { windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] })
  await once(proc, 'spawn')
  const exited = once(proc, 'exit')
  const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]()
  const timeout = setTimeout(() => proc.kill(), 20000)
  let sequence = 0
  const send = message => proc.stdin.write(JSON.stringify(tag === 'agy' ? { jsonrpc: '2.0', ...message } : message) + '\n')
  const read = async () => {
    const line = await lines.next()
    assert.ok(!line.done, 'premature EOF')
    return JSON.parse(line.value)
  }
  const call = async (method, params) => {
    const id = ++sequence
    send({ method, params, id })
    const reply = await read()
    assert.equal(reply.id, id)
    assert.ok(reply.result)
    return reply.result
  }
  const event = async name => {
    const evt = await read()
    assert.equal(evt.method, name)
    return evt.params
  }
  const step = (label, stage) => writeFileSync(join(dir, label + '-' + stage), nonce, { flag: 'wx' })
  try {
    await call('initialize', tag === 'agy' ? { protocolVersion: 2 } : { clientInfo: { name: 'test', version: '1' } })
    if (tag === 'codex') send({ method: 'initialized' })
    await run({ call, event, send, read, step })
    proc.stdin.end()
    const [status] = await exited
    assert.equal(status, expectedFailure ? 1 : 0)
  } finally {
    clearTimeout(timeout)
    if (proc.exitCode === null && proc.signalCode === null) {
      proc.kill()
      await exited
    }
  }
  const files = readdirSync(dir).filter(name => !before.has(name) && name.endsWith('.jsonl'))
  assert.equal(files.length, 1)
  const text = readFileSync(join(dir, files[0]), 'utf8')
  assert.ok(!text.includes('npkg-private-canary'))
  const log = text.trim().split('\n').map(line => JSON.parse(line))
  assert.equal(log[0].pid, proc.pid)
  assert.deepEqual(log[0].args, args)
  assert.ok(log[0].noTestOverrides)
  if (expectedFailure) assert.equal(log.at(-1).reason, expectedFailure)
  else assert.equal(log.filter(row => row.event === 'failed').length, 0)
  return log
}

const agy = prepare('agy', acp, ['acp'])
const shared = prepare('codex', codex, ['app-server', '--stdio'])
const input = text => [{ type: 'text', text }]
for (const label of ['acp-hold', 'acp-approval']) {
  const log = await controlled(agy, async ({ call, event, send, read, step }) => {
    const { sessionId } = await call('session/new', { cwd: root, mcpServers: [] })
    send({ method: 'session/prompt', id: 90, params: { sessionId, prompt: input('npkg-' + label) } })
    await event('session/update')
    if (label === 'acp-approval') await event('session/request_permission')
    for (const stage of ['closed', 'reopened']) {
      step(label, stage)
      assert.equal((await event('session/update')).update.content.text, label + '-' + stage + ' ')
    }
    if (label === 'acp-approval') {
      send({ id: 7001, result: { outcome: { outcome: 'selected', optionId: 'once' } } })
      await delay(100)
    }
    step(label, 'finish')
    assert.equal((await read()).result.stopReason, 'end_turn')
  })
  assert.equal(log.filter(e => e.event === 'terminal' && !e.cancel).length, 1)
}
async function start(call, event, name) {
  const { thread: { id: threadId } } = await call('thread/start', { cwd: root })
  const { turn: { id: turnId } } = await call('turn/start', { threadId, input: input(name) })
  await event('turn/started')
  const delta = await event('item/agentMessage/delta')
  assert.equal(delta.threadId, threadId)
  assert.equal(delta.turnId, turnId)
  return { threadId, turnId }
}
const sharedLog = await controlled(shared, async ({ call, event, step }) => {
  const a = await start(call, event, 'npkg-codex-a')
  const b = await start(call, event, 'npkg-codex-b')
  assert.notEqual(a.threadId, b.threadId)
  assert.notEqual(a.turnId, b.turnId)
  for (const phase of ['closed', 'reopened']) {
    for (const [suffix, target] of [['a', a], ['b', b]]) {
      step('codex-' + suffix, phase)
      assert.equal((await event('item/agentMessage/delta')).turnId, target.turnId)
    }
  }
  await call('turn/interrupt', a)
  const interrupted = await event('turn/completed')
  assert.equal(interrupted.turn.id, a.turnId)
  assert.equal(interrupted.turn.status, 'interrupted')
  step('codex-b', 'sibling-cancelled')
  assert.equal((await event('item/agentMessage/delta')).threadId, b.threadId)
  step('codex-b', 'finish')
  const done = await event('turn/completed')
  assert.equal(done.turn.id, b.turnId)
  assert.equal(done.turn.status, 'completed')
})
assert.equal(sharedLog.filter(e => e.event === 'terminal').length, 2)
await controlled(prepare('codex', codex, shared.args), async ({ call, event, send }) => {
  const target = await start(call, event, 'npkg-codex-a')
  send({ method: 'turn/interrupt', id: 44, params: { ...target, turnId: 'npkg-private-canary' } })
}, 'wrong-turn')
await controlled(agy, async ({ send }) => {
  send({ method: 'session/new', id: 2, params: { cwd: root, model: 'npkg-private-canary' } })
}, 'override-or-extra-fields')
console.log('Fixture checks passed. Wrong entry/guide, ACP active and approval, shared turns, exact cancel, extra field and wrong turn all observed.')
