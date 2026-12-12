// 合成对端。故意交错其他会话通知、在恢复响应中省略 ID。
import { createInterface } from 'node:readline'
const [scenario, ...args] = process.argv.slice(2)
if (args.length !== 1 || args[0] !== 'acp') process.exit(1)
const sid = 'SECRET_SENTINEL'
const send = msg => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...msg }) + '\n')
function state(current, restoring = false) {
  const ids = ['default', 'plan']
  const row = { category: 'mode', id: 'mode', type: 'select',
    options: ids.map(value => ({ value, name: value })), currentValue: current }
  if (scenario === 'fixture-conflict') row.currentValue = 'plan'
  const configOptions = [row]
  if (scenario === 'fixture-duplicate') configOptions.push(row)
  if (restoring && scenario === 'fixture-restore-duplicate')
    configOptions.push({ ...row, currentValue: 'plan' })
  if (restoring && scenario === 'fixture-restore-invalid')
    row.options = row.options.filter(o => o.value !== current)
  return {
    modes: { availableModes: ids.map(id => ({ id, name: id })), currentModeId: current },
    configOptions: scenario === 'fixture-missing' ? undefined : configOptions,
  }
}
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line)
  const respond = result => send({ id, result })
  switch (method) {
    case 'initialize':
      respond({ protocolVersion: 1, agentCapabilities: { loadSession: true,
        sessionCapabilities: { resume: {} } } })
      break
    case 'session/new':
      respond({ sessionId: sid, ...state('default') })
      break
    case 'session/set_mode': {
      if (params.sessionId !== sid || params.modeId !== 'plan') process.exit(2)
      if (scenario === 'fixture-break') process.exit(3)
      if (scenario === 'fixture-hang') break
      const update = { sessionUpdate: 'current_mode_update', currentModeId: 'plan' }
      for (const sessionId of ['unrelated', sid]) {
        if (scenario === 'fixture-silent' && sessionId === sid) continue
        send({ method: 'session/update', params: { sessionId, update } })
      }
      respond({})
      break
    }
    case 'session/prompt':
      send({ method: 'session/update', params: { sessionId: sid, update: {
        sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'OK' } } } })
      respond({ stopReason: 'end_turn' })
      break
    case 'session/resume':
    case 'session/load':
      if (params.sessionId !== sid) process.exit(4)
      if (scenario === 'fixture-fallback' && method === 'session/resume')
        send({ id, error: { code: -32601, message: 'unsupported' } })
      else respond(state(scenario === 'fixture-keep' ? 'plan' : 'default', true))
      break
    default: process.exit(5)
  }
}
