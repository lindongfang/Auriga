// NPKG-007。只验证测试工具及放行顺序。与普通/安装桌面的实收分开计数。
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { copyFileSync, constants, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { isAbsolute, join } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as delay } from 'node:timers/promises'
import { verifyDriverAudit } from './verify-driver-audit.mjs'

const [parent, acp, codex] = process.argv.slice(2)
assert.ok([parent, acp, codex].every(p => isAbsolute(p)))
const publicEnv = {
  PATH: process.env.PATH, PATHEXT: '.EXE;.CMD', OS: 'fixture', PROCESSOR_ARCHITECTURE: 'x64',
}
if (process.platform === 'win32') publicEnv.SystemRoot = process.env.SystemRoot
const environmentHash = nonce => createHash('sha256').update([
  nonce, publicEnv.PATH, publicEnv.PATHEXT, publicEnv.OS, publicEnv.PROCESSOR_ARCHITECTURE,
].join('\0')).digest('hex')

function prepare(tag, source, args) {
  const nonce = randomUUID().replaceAll('-', '')
  const root = join(parent, 'npkg-' + nonce)
  mkdirSync(root, { mode: 0o700 })
  const dir = join(root, tag)
  mkdirSync(dir)
  const workspace = join(root, 'workspace')
  const second = join(root, 'workspace-b')
  const neutral = join(root, 'data', 'runtime', tag === 'agy' ? 'acp-probe-cwd' : 'codex-empty-cwd')
  for (const folder of [workspace, second, neutral]) mkdirSync(folder, { recursive: true })
  writeFileSync(join(dir, 'environment.sha256'), environmentHash(nonce))
  const bin = join(dir, 'npkg-' + tag + (process.platform === 'win32' ? '.exe' : ''))
  copyFileSync(source, bin, constants.COPYFILE_EXCL)
  const guide = join(dir, 'driver.txt')
  const idle = flags => {
    const item = spawnSync(bin, flags, { windowsHide: true, env: publicEnv, cwd: workspace, input: '', timeout: 10000, encoding: 'utf8' })
    assert.equal(item.status, 0)
    assert.ok(!readdirSync(dir).some(f => f.endsWith('.jsonl')))
    if (tag === 'codex') assert.match(item.stdout, /standby/)
  }
  idle(args)
  writeFileSync(guide, 'unrelated')
  idle(args)
  writeFileSync(guide, 'v1 ' + tag + ' ' + nonce)
  idle([])
  return { tag, bin, dir, args, nonce, workspace, second, neutral, cwd: tag === 'agy' ? workspace : neutral }
}

async function controlled(fixture, run, expectedFailure) {
  const { bin, args, tag, dir, nonce } = fixture
  const before = new Set(readdirSync(dir))
  const proc = spawn(bin, args, { windowsHide: true, env: publicEnv, cwd: fixture.cwd, stdio: ['pipe', 'pipe', 'ignore'] })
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
  assert.ok(log[0].ipcStripped && log[0].environmentMatches)
  assert.equal(log[0].cwd, tag === 'agy' ? 'workspace' : 'codex-empty-cwd')
  if (expectedFailure) assert.equal(log.at(-1).reason, expectedFailure)
  else assert.equal(log.filter(row => row.event === 'failed').length, 0)
  return log
}

const agy = prepare('agy', acp, ['acp'])
const shared = prepare('codex', codex, ['app-server', '--stdio'])
const input = text => [{ type: 'text', text }]
for (const label of ['acp-hold', 'acp-approval']) {
  const log = await controlled(agy, async ({ call, event, send, read, step }) => {
    const { sessionId, models } = await call('session/new', { cwd: agy.workspace, mcpServers: [] })
    assert.equal(models.currentModelId, 'npkg-default')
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
async function start(call, event, name, fixture = shared) {
  const second = name === 'npkg-codex-b'
  const { thread: { id: threadId }, model } = await call('thread/start', { cwd: second ? fixture.second : fixture.workspace })
  assert.equal(model, second ? 'npkg-second' : 'npkg-first')
  await call('model/list', {})
  const { turn: { id: turnId } } = await call('turn/start', { threadId, input: input(name) })
  await event('turn/started')
  const delta = await event('item/agentMessage/delta')
  assert.equal(delta.threadId, threadId)
  assert.equal(delta.turnId, turnId)
  return { threadId, turnId }
}
const sharedLog = await controlled(shared, async ({ call, event, step }) => {
  await call('model/list', {})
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
  for (const { threadId } of [a, b]) await call('thread/unsubscribe', { threadId })
})
assert.equal(sharedLog.filter(e => e.event === 'terminal').length, 2)
const wrong = prepare('codex', codex, shared.args)
await controlled(wrong, async ({ call, event, send }) => {
  const target = await start(call, event, 'npkg-codex-a', wrong)
  send({ method: 'turn/interrupt', id: 44, params: { ...target, turnId: 'npkg-private-canary' } })
}, 'wrong-turn')
await controlled(agy, async ({ send }) => {
  send({ method: 'session/new', id: 2, params: { cwd: agy.workspace, model: 'npkg-private-canary' } })
}, 'override-or-extra-fields')

// 独立直连组在子进程中使用合成环境。当前进程和发行程序的环境不变。
function checkLaunch(fixture, cwd, patch, failure) {
  const { dir, bin, args, nonce } = fixture
  const before = new Set(readdirSync(dir))
  const env = { ...publicEnv, ...patch }
  const init = JSON.stringify({ ...(fixture === agy ? { jsonrpc: '2.0' } : {}), method: 'initialize', id: 1 })
  const proc = spawnSync(bin, args, { windowsHide: true, cwd, env, input: init + '\n', timeout: 10000 })
  assert.equal(proc.status, failure ? 1 : 0)
  const files = readdirSync(dir).filter(name => !before.has(name) && name.endsWith('.jsonl'))
  assert.equal(files.length, 1)
  const text = readFileSync(join(dir, files[0]), 'utf8')
  assert.ok(!text.includes('npkg-private-canary') && !text.includes(nonce))
  const entries = text.trim().split('\n').map(s => JSON.parse(s))
  assert.equal(entries[0].pid, proc.pid)
  if (failure) {
    assert.equal(entries.at(-1).reason, failure)
    if (failure === 'environment') assert.ok(!entries[0].ipcStripped || !entries[0].environmentMatches)
  } else {
    assert.deepEqual(entries.map(r => r.event), ['launch', 'initialize'])
    assert.equal(entries[0].cwd, 'acp-probe-cwd')
  }
  return entries
}
const handshake = checkLaunch(agy, agy.neutral, {})
for (const f of [agy, shared]) {
  const acpDriver = f === agy
  checkLaunch(f, acpDriver ? f.second : f.workspace, {}, 'process-directory')
  checkLaunch(f, f.cwd, { PATHEXT: 'npkg-private-canary' }, 'environment')
  checkLaunch(f, f.cwd, { OS: undefined }, 'environment')
  checkLaunch(f, f.cwd, { Auriga_Local_IPC_Extra: 'npkg-private-canary' }, 'environment')
  checkLaunch(f, f.cwd, { AURIGA_OWNER_CHANNEL: 'npkg-private-canary' }, 'environment')
  writeFileSync(join(f.neutral, 'nonempty'), '')
  checkLaunch(f, f.neutral, {}, 'nonempty-neutral-directory')
}
console.log('Fixture launch checks passed. Probe, process directories, public environment differences and internal variables covered.')

for (const f of [prepare('agy', acp, agy.args), prepare('codex', codex, shared.args)]) {
  const acpDriver = f.tag === 'agy'
  const native = 'npkg-' + f.tag + '-' + f.nonce + '-1-1'
  const identity = acpDriver ? { sessionId: native } : { threadId: native }
  const resume = acpDriver ? 'session/resume' : 'thread/resume'
  const create = acpDriver ? 'session/new' : 'thread/start'
  const prompt = acpDriver ? 'session/prompt' : 'turn/start'
  const resumed = { ...identity, cwd: acpDriver ? f.workspace : f.second }
  if (acpDriver) resumed.mcpServers = []
  for (const method of [create, resume]) {
    const fields = method === resume ? identity : {}
    for (const [params, reason] of [
      [fields, 'missing-cwd'], [{ ...fields, cwd: null }, 'missing-cwd'],
      [{ ...fields, cwd: f.neutral }, 'wrong-cwd'],
      [{ ...fields, cwd: !acpDriver && method === resume ? f.workspace : f.second }, 'wrong-cwd'],
    ]) {
      await controlled(f, async ({ send }) => send({ method, id: 2, params }), reason)
    }
  }
  const params = { ...identity, [acpDriver ? 'prompt' : 'input']: input(acpDriver ? 'npkg-acp-resume' : 'npkg-codex-resume') }
  for (const override of [{}, { cwd: resumed.cwd }, { model: 'npkg-restored' }]) {
    const invalid = Object.keys(override).length > 0
    const log = await controlled(f, async ({ call, send, read, event }) => {
      if (!acpDriver) await call('model/list', {})
      const restored = await call(resume, resumed)
      assert.equal(acpDriver ? restored.models.currentModelId : restored.model, 'npkg-restored')
      if (!acpDriver) await call('model/list', {})
      send({ method: prompt, id: 3, params: { ...params, ...override } })
      if (invalid) return
      if (acpDriver) {
        await event('session/update')
        assert.equal((await read()).result.stopReason, 'end_turn')
      } else {
        assert.equal((await read()).id, 3)
        await event('turn/started')
        await event('item/agentMessage/delta')
        assert.equal((await event('turn/completed')).turn.status, 'completed')
        await call('thread/unsubscribe', identity)
      }
    }, invalid ? 'override-or-extra-fields' : undefined)
    if (!invalid && !acpDriver) verifyDriverAudit(parent, handshake, sharedLog, log)
  }
}
console.log('Fixture wire checks passed. Wrong entry/guide, active and approval, shared turns, cancel, missing/wrong cwd and restore overrides covered.')
