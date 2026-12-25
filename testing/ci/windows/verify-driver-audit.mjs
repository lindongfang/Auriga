// 用直连替身的合成记录重放检查点。每项反例仅修改本次独立副本，原件保持不变。
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { auditDrivers } from './desktop-driver-audit.mjs'

function sample(parent, groups) {
  const root = join(parent, 'npkg-' + randomUUID().replaceAll('-', ''))
  mkdirSync(root, { mode: 0o700 })
  for (const driver of ['agy', 'codex']) mkdirSync(join(root, driver))
  for (const rows of groups) {
    const { driver, pid, created } = rows[0]
    const file = join(root, driver, 'events-' + pid + '-' + created + '.jsonl')
    writeFileSync(file, rows.map(row => JSON.stringify(row) + '\n').join(''), { flag: 'wx' })
  }
  return root
}

export function verifyDriverAudit(parent, probe, shared, resumed) {
  const until = match => shared.slice(0, shared.findIndex(match))
  const native = shared.find(row => row.label === 'codex-b').native
  const restart = resumed.map(row => row.native ? { ...row, native } : row)
  const checkpoints = {
    node: [],
    catalog: [probe, shared.slice(0, 4)],
    active: [probe, until(row => row.stage === 'closed')],
    closed: [probe, until(row => row.stage === 'reopened')],
    reopened: [probe, until(row => row.event === 'turn/interrupt')],
    completed: [probe, until(row => row.event === 'thread/unsubscribe')],
    stopped: [probe, shared],
    restart: [probe, shared],
    reload: [probe, shared],
    restored: [probe, shared, restart.slice(0, -1)],
    finished: [probe, shared, restart],
  }
  const stages = Object.keys(checkpoints)
  const successful = new Map()
  function replay(stage, groups, alterEvidence) {
    const root = sample(parent, groups)
    const index = stages.indexOf(stage)
    if (index > 0) {
      const prior = stages[index - 1]
      const file = 'drivers-' + prior + '.json'
      copyFileSync(join(successful.get(prior), file), join(root, file))
    }
    const starts = groups.map(([{ driver, pid, created }]) => ({ driver, pid, created, exited: true }))
    const evidence = { total: starts.length + 1, received: starts.length + 1, starts }
    alterEvidence?.(evidence)
    const counts = auditDrivers(root, 'shared', stage, evidence)
    successful.set(stage, root)
    return counts
  }
  for (const stage of stages) {
    const counts = replay(stage, checkpoints[stage])
    if (stage === 'reopened') assert.deepEqual(counts, { agy: 1, codex: 1, probes: 2, lists: 3 })
    if (stage === 'reload') assert.deepEqual(counts, { agy: 0, codex: 0, probes: 0, lists: 0 })
    if (stage === 'restored') assert.deepEqual(counts, { agy: 0, codex: 1, probes: 0, lists: 1 })
  }
  let rejected = 0
  function reject(stage, mutate, reason) {
    const groups = structuredClone(checkpoints[stage])
    mutate(groups)
    assert.throws(() => replay(stage, groups), reason, stage + ' rejection ' + (rejected + 1))
    rejected++
  }
  function refuseProcess(stage, alterEvidence, reason) {
    assert.throws(() => replay(stage, checkpoints[stage], alterEvidence), reason)
    rejected++
  }
  for (const stage of ['closed', 'reopened']) {
    for (const driver of ['agy', 'codex']) {
      refuseProcess(stage, evidence => {
        evidence.total++
        evidence.received++
        evidence.starts.push({ driver, pid: 1000003, created: '1', exited: true })
      }, /unmatched process creation/)
    }
    refuseProcess(stage, ({ starts }) => starts.pop(), /missing process creation/)
    refuseProcess(stage, proof => proof.received--, /incomplete creation evidence/)
    refuseProcess(stage, ({ starts }) => { starts[0].created += '1' }, /unmatched process creation/)
    refuseProcess(stage, ({ starts }) => { starts[1] = starts[0] }, /unmatched process creation/)
  }
  for (const stage of ['stopped', 'restart', 'finished']) {
    refuseProcess(stage, ({ starts }) => { starts.at(-1).exited = false }, /driver still running/)
  }
  refuseProcess('restored', ({ starts }) => { starts[1].exited = false }, /driver still running/)
  const extraList = { event: 'model/list' }
  for (const stage of ['closed', 'reopened', 'restored']) {
    reject(stage, groups => groups.at(-1).push(extraList), /unexpected (background|driver) method/)
    reject(stage, groups => {
      groups.push([{ ...probe[0], pid: 1000001 }, probe[1]])
    },
      /unexpected (probe|driver count)/)
    reject(stage, groups => groups.push([{ ...shared[0], pid: 1000002 }, ...shared.slice(1, 4)]),
      /unexpected shared process/)
  }
  reject('catalog', groups => groups[1].push(extraList), /unexpected background method/)
  reject('active', groups => groups[1].splice(5, 0, extraList), /driver method order/)
  reject('closed', groups => groups[0].push({ event: 'session/list' }), /unexpected probe/)
  reject('reopened', groups => groups[1].push({ event: 'thread/list' }), /unexpected driver method/)
  reject('reopened', groups => groups[1][0].created += '1', /lost or replaced process/)
  reject('reopened', groups => groups[0].push(...groups[1].splice(-2)), /unexpected probe/)
  for (const index of [0,1]) reject('catalog', groups => groups.splice(index,1), /unexpected driver count/)
  reject('reload', groups => groups[1].push(extraList), /activity after node exit/)
  reject('reload', groups => groups.push([{ ...probe[0], pid: 1000000 }, probe[1]]), /unexpected history probe/)
  reject('reload', groups => groups.push([...restart.slice(0, 3), extraList]), /unexpected history probe/)
  reject('reload', groups => groups.push(restart.slice(0, 4)), /unexpected history probe/)
  reject('restored', groups => groups[2].splice(3, 0, extraList), /driver method order/)
  reject('restored', groups => groups[2].splice(4, 1), /driver method order/)
  reject('restored', groups => { groups[2][3].native = 'other' }, /different restored session/)
  reject('restored', groups => { groups[2][3].observedModel = 'npkg-first' }, /binding mismatch/)
  reject('restored', groups => { delete groups[2][3].observedModel }, /binding mismatch/)
  reject('restored', groups => { groups[2][3].cwd = 'workspace' }, /binding mismatch/)
  reject('restored', groups => { groups[2][5].noOverrides = false }, /invalid turn request/)
  reject('catalog', groups => { groups[1][0].environmentMatches = false }, /arguments or environment/)
  reject('catalog', groups => { delete groups[0][0].ipcStripped }, /arguments or environment/)
  reject('catalog', groups => { groups[1][0].cwd = 'workspace' }, /unexpected shared process/)
  console.log('Fixture audit passed. All ' + stages.length + ' checkpoints and ' + rejected + ' refusals exercised.')
}
