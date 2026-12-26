// 仅在新建的合成验收根核对回执与展示进度。对外只返回不可逆比较值和计数。
import { createHash } from 'node:crypto'
import { DatabaseSync } from 'node:sqlite'
import { basename, join } from 'node:path'
import { lstatSync, readFileSync } from 'node:fs'
import { auditDrivers } from './desktop-driver-audit.mjs'

function requireCheck(ok, reason) {
  if (!ok) throw Object.assign(new Error(), { check: reason })
}
const digest = value => createHash('sha256').update(JSON.stringify(value)).digest('hex')

function events(db, sessionId, label, resume) {
  const snapshot = db.prepare('SELECT generation,last_event_seq,has_write_gap FROM transcript_sessions WHERE root_session_id=?').get(sessionId)
  if (!snapshot) return null
  requireCheck(snapshot.has_write_gap === 0, 'display gap')
  const rows = db.prepare("SELECT item_kind,event_seq,turn_index,is_complete,payload_json,json_extract(payload_json,'$.itemKey') AS item_key FROM transcript_events WHERE root_session_id=? AND generation=? ORDER BY event_seq").all(sessionId, snapshot.generation)
  const list = type => rows.filter(e => e.item_kind === type)
  const prompt = 'npkg-' + label
  const payload = e => JSON.parse(e.payload_json).textDelta
  const primary = list('user_prompt').filter(e => payload(e) === prompt)
  const follow = list('user_prompt').filter(e => payload(e) === resume)
  if (!primary.length) return null
  requireCheck(primary.length === 1 && follow.length <= 1 && list('user_prompt').length === 1 + follow.length, 'repeated or foreign input')
  const messages = list('assistant_message')
  const ends = rows.filter(e => e.item_key?.endsWith(':turn_end'))
  const prompts = [...primary, ...follow]
  requireCheck(ends.length === prompts.length && messages.filter(e => e.is_complete).length === ends.length,
    'terminal count')
  for (const [index, input] of prompts.entries()) {
    const end = ends[index]
    requireCheck(end.item_kind === 'assistant_message' && end.is_complete === 1 &&
      end.turn_index === input.turn_index && end.item_key === 't' + input.turn_index + ':turn_end' &&
      end.event_seq > input.event_seq && end.event_seq <= snapshot.last_event_seq &&
      (!index || (ends[index - 1].event_seq < input.event_seq && input.turn_index > prompts[index - 1].turn_index)),
    'invalid terminal')
  }
  const answer = messages.filter(e => e.turn_index === primary[0].turn_index).map(payload).join('')
  const stages = ['started', 'closed', 'reopened']
  if (label === 'codex-b') stages.push('sibling-cancelled')
  requireCheck(answer.trim() === stages.map(x => label + '-' + x).join(' '), 'missing or repeated progress')
  return {
    generation: digest(snapshot.generation), seq: snapshot.last_event_seq, inputs: list('user_prompt').length,
    approvals: list('approval_card').length,
    resumeReply: follow.length === 1 && messages.some(e => e.turn_index === follow[0].turn_index && payload(e).includes(resume.slice(5) + '-started')),
    complete: ends.length, primaryTurn: ends[0].turn_index, primaryEndSeq: ends[0].event_seq,
  }
}

function proof(root, label, native) {
  const nonce = basename(root).match(/^npkg-([a-f0-9]{32})$/)?.[1]
  const tag = label.startsWith('acp-') ? 'agy' : 'codex'
  requireCheck(nonce && /^(acp-hold|acp-approval|codex-a|codex-b)$/.test(label), 'wrong fixture')
  requireCheck(native.startsWith('npkg-' + tag + '-' + nonce + '-') && /-[0-9]+-[0-9]+$/.test(native), 'unexpected native session')
  requireCheck(readFileSync(join(root, tag, 'driver.txt'), 'utf8') === 'v1 ' + tag + ' ' + nonce, 'missing guide')
  const data = join(root, 'data')
  for (const file of [root, data, join(data, 'control.db'), join(data, 'transcript.db')]) {
    requireCheck(!lstatSync(file).isSymbolicLink(), 'unexpected link')
  }
  const control = new DatabaseSync(join(data, 'control.db'), { readOnly: true })
  try {
    control.exec('PRAGMA query_only=ON; BEGIN')
    const row = control.prepare('SELECT session_id,canonical_path FROM sessions JOIN workspaces USING(workspace_id) WHERE harness_id=? AND native_session_id=?').get(tag, tag === 'codex' ? 'codex-thread:' + native : native)
    if (!row) return null
    const workspace = join(root, label === 'codex-b' ? 'workspace-b' : 'workspace')
    requireCheck(row.canonical_path.replace(/^\\\\\?\\/, '') === workspace, 'wrong persisted workspace')
    requireCheck(!control.prepare("SELECT 1 FROM command_idempotency WHERE kind='SessionConfigUpdate' LIMIT 1").get(),
      'unexpected configuration change')
    const receipts = control.prepare("SELECT payload FROM command_idempotency WHERE kind='SessionPrompt' ORDER BY created_at_ms,rowid").all()
    const runs = receipts.map(r => JSON.parse(r.payload).SessionPrompt)
      .filter(r => r.session_id === row.session_id).map(r => r.run_id)
    if (!runs.length) return null
    requireCheck(runs.every(x => typeof x === 'string' && x) && new Set(runs).size === runs.length, 'invalid receipts')
    const selected = control.prepare('SELECT selected_option_id FROM approval_audit WHERE session_id=?').all(row.session_id)
    const transcript = new DatabaseSync(join(data, 'transcript.db'), { readOnly: true })
    try {
      transcript.exec('PRAGMA query_only=ON; BEGIN')
      const view = events(transcript, row.session_id, label, tag === 'agy' ? 'npkg-acp-resume' : 'npkg-codex-resume')
      if (!view) return null
      return {
        rootSession: digest(row.session_id), run: digest(runs[0]), receipts: runs.length,
        selectedOnce: selected.length === 1 && selected[0].selected_option_id === 'once',
        ...view,
      }
    } finally { transcript.close() }
  } finally { control.close() }
}

try {
  const [mode, ...args] = process.argv.slice(2)
  let result
  if (mode === '--check-runtime') {
    const sqlite = new DatabaseSync(':memory:')
    try { result = { sqlite: sqlite.prepare('SELECT 1 AS ok').get().ok === 1 } } finally { sqlite.close() }
  } else if (mode === '--drivers' && args.length === 4) {
    result = auditDrivers(args[0], args[1], args[2], JSON.parse(args[3]))
  } else result = proof(mode, ...args)
  if (result) console.log(JSON.stringify({ ...result, runtime: process.version }))
  else process.exitCode = 3
} catch (err) {
  const sqlite = err.code === 'ERR_SQLITE_ERROR' && Number.isInteger(err.errcode)
  const kind = sqlite ? 'SQLite ' + err.errcode : err.check || 'unavailable'
  console.error('Fixture timeline check failed (' + kind + ')')
  process.exitCode = 1
}
