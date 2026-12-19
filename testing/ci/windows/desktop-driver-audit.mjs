// 核对两份替身的全部事件。每个检查点重读完整记录，上一段只允许追加。
import { createHash } from 'node:crypto'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { isDeepStrictEqual } from 'node:util'

const stages = ['node', 'catalog', 'active', 'closed', 'reopened', 'completed', 'stopped',
  'restart', 'reload', 'restored', 'finished']
const args = { agy: ['acp'], codex: ['app-server', '--stdio'] }
const digest = rows => createHash('sha256').update(JSON.stringify(rows)).digest('hex')

function check(ok, reason) {
  if (!ok) throw Object.assign(new Error(reason), { check: reason })
}

function readAll(root) {
  const records = new Map()
  for (const driver of ['agy', 'codex']) {
    const dir = join(root, driver)
    for (const file of readdirSync(dir, { withFileTypes: true })) {
      if (!/^events-.*\.jsonl$/i.test(file.name)) continue
      check(file.isFile(), 'invalid event file')
      const lines = readFileSync(join(dir, file.name), 'utf8').split('\n')
      check(lines.pop() === '' && lines.length > 0, 'incomplete driver records')
      const rows = lines.map(line => JSON.parse(line))
      const launch = rows[0]
      const key = launch.pid + '-' + launch.created
      check(launch.event === 'launch' && launch.driver === driver &&
        Number.isSafeInteger(launch.pid) && launch.pid > 0 &&
        typeof launch.created === 'string' && /^[1-9]\d*$/.test(launch.created) &&
        file.name === 'events-' + key + '.jsonl' && !records.has(key), 'invalid driver identity')
      check(isDeepStrictEqual(launch.args, args[driver]) && launch.noTestOverrides === true &&
        launch.ipcStripped === true && launch.environmentMatches === true, 'driver arguments or environment')
      check(!rows.some(row => row.event === 'failed'), 'driver rejected request')
      records.set(key, rows)
    }
  }
  return records
}

function checkSession(rows, driver, labels, stage, restore, original) {
  const shared = driver === 'codex'
  const end = ['completed', 'stopped', 'restored', 'finished'].includes(stage)
  const steps = ['active', 'closed', 'reopened'].indexOf(stage)
  const opened = new Map()
  let cursor = 0
  function take(method, label, progress) {
    const row = rows[cursor++]
    check(row?.event === method, 'driver method order')
    if (label) {
      const turn = opened.get(label)
      check(row.label === label && row.native === turn.native && row.turn === turn.turn, 'wrong turn')
    }
    if (progress) check(row.stage === progress, 'wrong progress')
    return row
  }
  for (const label of labels) {
    const method = shared ? (restore ? 'thread/resume' : 'thread/start') : (restore ? 'session/resume' : 'session/new')
    const binding = take(method)
    const model = { 'codex-a': 'npkg-first', 'codex-b': 'npkg-second' }[label] ?? 'npkg-default'
    const cwd = shared && label !== 'codex-a' ? 'workspace-b' : 'workspace'
    check(binding.cwd === cwd && binding.noOverrides === true && binding.native &&
      binding.observedModel === (restore ? 'npkg-restored' : model), 'binding mismatch')
    if (restore) check(digest(binding.native) === original, 'different restored session')
    if (shared) take('model/list')
    const request = take(shared ? 'turn/start' : 'session/prompt')
    check(request.label === label && request.native === binding.native && request.turn &&
      request.oneText === true && request.noOverrides === true, 'invalid turn request')
    opened.set(label, request)
    take('delta', label, 'started')
    if (label === 'acp-approval') check(take('permission').native === request.native, 'wrong permission')
  }
  if (!restore) {
    for (const progress of ['closed', 'reopened'].slice(0, end ? 2 : steps)) {
      for (const label of labels) take('delta', label, progress)
    }
    if (shared) {
      const first = opened.get('codex-a')
      const second = opened.get('codex-b')
      check(first.native !== second.native && first.turn !== second.turn, 'shared identity')
      if (end) {
        const interrupt = take('turn/interrupt')
        check(interrupt.native === first.native && interrupt.turn === first.turn, 'wrong interruption')
        check(take('terminal', 'codex-a').cancel === true, 'missing interruption')
        take('delta', 'codex-b', 'sibling-cancelled')
      }
    } else if (end && labels[0] === 'acp-approval') {
      check(take('approved').native === opened.get(labels[0]).native, 'wrong approval')
    }
  }
  const last = labels.at(-1)
  if (end) check(take('terminal', last).cancel === false, 'unexpected cancellation')
  if (shared && ['stopped', 'finished'].includes(stage)) {
    const targets = new Set(Array.from(opened.values(), r => r.native))
    for (const _ of labels) check(targets.delete(take('thread/unsubscribe').native), 'wrong unsubscribe')
  }
  check(cursor === rows.length, 'unexpected driver method')
  return digest(opened.get(last).native)
}

// 每个进程必须同时有系统创建身份和相符的入口记录。只凭替身日志不能判定没有误启动。
function checkProcesses(records, evidence, stage, archived) {
  const { total, received, starts } = evidence ?? {}
  check(Number.isSafeInteger(total) && total === received && Array.isArray(starts) &&
    total > starts.length, 'incomplete creation evidence')
  const seen = new Set()
  for (const start of starts) {
    const { pid, created, driver, exited } = start
    const id = pid + '-' + created
    const launch = records.get(id)?.[0]
    check(launch && !seen.has(id) && launch.pid === pid && launch.created === created &&
      launch.driver === driver && typeof exited === 'boolean', 'unmatched process creation')
    if (archived.includes(id) || ['stopped', 'restart', 'finished'].includes(stage)) {
      check(exited, 'driver still running')
    }
    seen.add(id)
  }
  check(seen.size === records.size, 'missing process creation')
}

export function auditDrivers(root, scenario, stage, evidence) {
  const position = stages.indexOf(stage)
  check(/^npkg-[a-f0-9]{32}$/.test(basename(root)) && position >= 0 &&
    ['active', 'approval', 'shared'].includes(scenario), 'invalid checkpoint')
  const snapshot = name => join(root, 'drivers-' + name + '.json')
  const prior = position ? JSON.parse(readFileSync(snapshot(stages[position - 1]), 'utf8')) :
    { scenario, prefixes: {}, archived: [], catalog: [] }
  check(prior.scenario === scenario, 'wrong checkpoint')
  const records = readAll(root)
  const prefixes = {}
  for (const [id, { count, hash }] of Object.entries(prior.prefixes)) {
    const rows = records.get(id)
    check(rows && digest(rows.slice(0, count)) === hash, 'lost or replaced process')
  }
  const archived = stage === 'restart' ? Object.keys(prior.prefixes) : prior.archived
  checkProcesses(records, evidence, stage, archived)
  const catalog = stage === 'restart' ? [] : prior.catalog
  // 仅用户显式打开新建表单才读取两个就绪驱动。重启后只读历史不得启动任何程序。
  const listing = stage === 'catalog'
  const restore = position >= stages.indexOf('restart')
  const serving = !listing && !['node', 'restart', 'reload'].includes(stage)
  const shared = scenario === 'shared'
  const labels = shared ? ['codex-a', 'codex-b'] : [scenario === 'active' ? 'acp-hold' : 'acp-approval']
  const active = shared ? 'codex' : 'agy'
  const counts = { agy: 0, codex: 0, probes: 0, lists: 0 }
  for (const [id, rows] of records) {
    if (!archived.includes(id)) counts[rows[0].driver]++
  }
  if (stage === 'reload') check(!counts.agy && !counts.codex, 'unexpected history probe')
  check(counts.codex <= 1, 'unexpected shared process')
  check(counts.agy <= (serving && !shared ? 2 : 1), 'unexpected driver count')
  let original = prior.original
  let sessions = 0
  for (const [id, rows] of records) {
    prefixes[id] = { count: rows.length, hash: digest(rows) }
    if (archived.includes(id)) {
      check(prior.prefixes[id].count === rows.length, 'activity after node exit')
      continue
    }
    const { driver, cwd } = rows[0]
    const probe = driver === 'agy' && cwd === 'acp-probe-cwd'
    if (listing) catalog.push(id)
    if (catalog.includes(id)) counts.probes++
    counts.lists += rows.filter(r => r.event === 'model/list').length
    check(rows[1]?.event === 'initialize', 'missing initialize')
    if (driver === 'codex') {
      check(cwd === 'codex-empty-cwd' && rows[2]?.event === 'initialized',
        'unexpected shared process')
      if (catalog.includes(id)) check(rows[3]?.event === 'model/list', 'missing initial list')
    } else if (probe) {
      check(catalog.includes(id) && rows.length === 2, 'unexpected probe')
      continue
    } else check(cwd === 'workspace' && !catalog.includes(id), 'wrong process directory')
    const start = driver === 'agy' ? 2 : (catalog.includes(id) ? 4 : 3)
    if (!serving || driver !== active) {
      check(catalog.includes(id) && rows.length === start, 'unexpected background method')
      continue
    }
    check(++sessions === 1, 'unexpected session process')
    const expected = restore ? [shared ? 'codex-resume' : 'acp-resume'] : labels
    original = checkSession(rows.slice(start), driver, expected, stage, restore, original)
  }
  check((!listing || counts.probes === 2) && sessions === Number(serving), 'unexpected driver count')
  writeFileSync(snapshot(stage), JSON.stringify({ scenario, prefixes, archived, catalog, original }), { flag: 'wx' })
  return counts
}
