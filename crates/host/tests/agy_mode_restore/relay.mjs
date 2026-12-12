// 测试专用。继承宿主受管进程组，标准输出仅用于逐帧转发。
import { spawn } from 'node:child_process'
import { appendFileSync } from 'node:fs'
import { once } from 'node:events'
import { fileURLToPath } from 'node:url'

const [log, program, turns, ...args] = process.argv.slice(2)
const check = ok => { if (!ok) throw new Error('invalid sample') }
const record = (event, fields = {}) =>
  appendFileSync(log, JSON.stringify({ event, ...fields }) + '\n', { mode: 0o600 })

// 固定脱敏分类仅用于比较，绝不从这里构造候选。
const classify = v => {
  if (v === undefined) return 'missing'
  if (typeof v !== 'string' || !v.trim()) return 'invalid'
  return ['plan', 'default'].includes(v)
    ? v : 'other'
}

function snapshot(value) {
  const modes = value.modes
  const list = modes?.availableModes
  const rows = value.configOptions?.filter?.(r => r?.category === 'mode')
  const row = rows?.[0]
  const a = modes?.currentModeId
  const b = row?.currentValue
  const ids = list?.map?.(m => m?.id)
  const values = row?.options?.map?.(o => o?.value)
  const valid = (items, current) => Array.isArray(items) &&
    items.every(id => typeof id === 'string' && id.trim()) &&
    new Set(items).size === items.length && items.includes(current)
  const mode = modes === undefined ? 'missing' : valid(ids, a) ? classify(a) : 'invalid'
  const config = value.configOptions !== undefined && !rows ? 'invalid'
    : !rows?.length ? 'missing' : rows.length > 1 ? 'ambiguous'
    : valid(values, b) ? classify(b) : 'invalid'
  const agree = typeof a === 'string' && typeof b === 'string' ? a === b : null
  const safe = agree === true && a === 'default' && rows.length === 1 &&
    valid(ids, a) && valid(values, b) && ids.includes('plan') && values.includes('plan') &&
    ids.length === values.length && ids.every(id => values.includes(id))
  return { mode, config, agree, safe, modes: ids?.length ?? 0, choices: values?.length ?? 0 }
}

async function frames(input, output, inspect) {
  let tail = Buffer.alloc(0)
  for await (const chunk of input) {
    let start = 0
    while (start < chunk.length) {
      const end = chunk.indexOf(10, start)
      const part = chunk.subarray(start, end < 0 ? chunk.length : end + 1)
      check(tail.length + part.length <= 8 * 1024 * 1024)
      tail = Buffer.concat([tail, part])
      if (end < 0) break
      inspect(JSON.parse(tail.toString('utf8')))
      if (!output.write(tail)) await once(output, 'drain')
      tail = Buffer.alloc(0)
      start = end + 1
    }
  }
  check(!tail.length)
  output.end()
}

function observer() {
  let sid, safe = false, set = false, accepted = false, prompted = false
  let reply = '', initialized = false, restore, fallback = false
  const pending = new Map()
  const queued = []
  const requests = new Map([
    ['initialize', 'init'], ['session/new', 'new'], ['session/set_mode', 'set'],
    ['session/prompt', 'prompt'], ['session/resume', 'resume'], ['session/load', 'load'],
  ])
  function outbound({method, id, params: p}) {
    const op = requests.get(method)
    check(op && id != null && !pending.has(id))
    const allowed = {
      init: ['protocolVersion', 'clientCapabilities', 'clientInfo', 'info', 'capabilities', '_meta'],
      new: ['cwd', 'mcpServers'], set: ['sessionId', 'modeId'],
      prompt: ['sessionId', 'prompt'], resume: ['sessionId', 'cwd', 'mcpServers'],
      load: ['sessionId', 'cwd', 'mcpServers'],
    }
    check(Object.keys(p).every(k => allowed[op].includes(k) || p[k] === null))
    if (op === 'init') check(!initialized)
    else check(initialized)
    if (op === 'new') check(!sid)
    if (op === 'set') {
      check(safe && !set && !restore && p.sessionId === sid && p.modeId === 'plan')
      set = true
    }
    if (op === 'prompt') {
      check(turns === '1' && accepted && !prompted && p.sessionId === sid &&
        p.prompt.length === 1 && p.prompt[0].type === 'text' &&
        p.prompt[0].text === 'Without using tools, reply with only OK.')
      prompted = true
    }
    if (op === 'resume' || op === 'load') {
      check((!sid || (fallback && op === 'load' && sid === p.sessionId)) && p.sessionId)
      sid = p.sessionId
      restore = op
      fallback = false
    }
    pending.set(id, op)
    record('request', { op })
  }
  function inbound({method, params, id, result, error}) {
    if (method) {
      check(id == null) // 不接受交互、权限请求或工具调用
      if (method !== 'session/update') return
      if (!sid) {
        if ([...pending.values()].includes('new')) {
          check(queued.length < 64)
          queued.push(params)
        }
        return
      }
      if (params.sessionId !== sid) return
      const u = params.update
      const kind = u.sessionUpdate
      if (kind === 'current_mode_update' || kind === 'config_option_update') {
        if (!set && !restore) safe = false
        record('update', kind === 'current_mode_update'
          ? { mode: classify(u.currentModeId) } : snapshot(u))
      }
      if (prompted && kind === 'agent_message_chunk' && u.content?.type === 'text')
        reply = (reply + u.content.text).slice(-256)
      check(kind !== 'tool_call' && kind !== 'tool_call_update')
      return
    }
    const op = pending.get(id)
    check(op)
    pending.delete(id)
    if (error) {
      fallback = op === 'resume' && error.code === -32601
      record('error', { op, fallback })
      return
    }
    if (op === 'init') {
      initialized = true
      const caps = result.agentCapabilities
      record('init', { v1: result.protocolVersion === 1, load: caps?.loadSession === true,
        resume: !!caps?.sessionCapabilities?.resume })
    } else if (op === 'new') {
      sid = result.sessionId
      check(typeof sid === 'string' && sid.trim())
      const state = snapshot(result)
      safe = state.safe
      for (const params of queued) inbound({ method: 'session/update', params })
      queued.length = 0
      record(op, state)
    } else if (op === 'set') {
      accepted = true
      record(op, snapshot(result ?? {}))
    } else if (op === 'prompt') {
      record(op, { ok: result.stopReason === 'end_turn' &&
        reply.trim().split('\n').at(-1)?.trim().toUpperCase() === 'OK' })
    } else {
      const echoed = result.sessionId !== undefined
      record(op, { ...snapshot(result), echoed, same: !echoed || result.sessionId === sid })
      check(!echoed || result.sessionId === sid)
    }
  }
  return { inbound, outbound }
}

async function main() {
  check(args.length === 1 && args[0] === 'acp' && ['0', '1'].includes(turns))
  const mock = program.startsWith('fixture-')
  const child = spawn(mock ? process.execPath : program,
    mock ? [fileURLToPath(new URL('./peer.mjs', import.meta.url)), program, ...args] : args,
    { shell: false, detached: false, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] })
  const closed = once(child, 'close').then(([code]) => {
    if (code !== 0) fail()
    process.stdin.destroy()
  })
  await once(child, 'spawn')
  record('start', { mock })
  const { inbound, outbound } = observer()
  try {
    await Promise.all([frames(process.stdin, child.stdin, outbound),
      frames(child.stdout, process.stdout, inbound), closed])
  } finally {
    child.kill()
  }
}

function fail() {
  record('failed')
  process.exit(1)
}
process.on('uncaughtException', fail)
main().catch(fail)
