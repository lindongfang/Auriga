import assert from 'node:assert/strict'
import path from 'node:path'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { createInterface } from 'node:readline'
import { startJob } from './handshake.mjs'


export async function installGate(cwd, agentDir) {
  const extensions = path.join(cwd, '.pi/extensions')
  await mkdir(extensions, {recursive:true})
  await writeFile(path.join(agentDir, 'trust.json'), JSON.stringify({[cwd]:true}))
  await writeFile(path.join(extensions, 'probe-gate.ts'), [
    "import { existsSync, unlinkSync, writeFileSync } from 'node:fs'",
    "import path from 'node:path'",
    "export default function(pi) {",
    "  pi.on('tool_call', async (_, ctx) => {",
    "    const marker = path.join(ctx.cwd, '.trigger-confirm')",
    "    if (!existsSync(marker)) return",
    "    unlinkSync(marker)",
    "    const approved = await ctx.ui.confirm('Pi Probe Gate', 'Approve isolated probe action?')",
    "    writeFileSync(path.join(ctx.cwd, 'gate-result'), approved ? 'approved' : 'denied')",
    "    if (!approved) return {block:true, reason:'Probe denied'}",
    "  })",
    "}"
  ].join('\n'))
}

async function connected(adapter, cwd, env, action) {
  const job = await startJob(process.execPath, [adapter], cwd, env)
  const lines = createInterface({input:job.proc.stdout})
  const replies = lines[Symbol.asyncIterator]()
  let nextId = 0
  const send = frame => job.proc.stdin.write(JSON.stringify({jsonrpc:'2.0', ...frame})+'\n')
  async function request(method, params, observe = () => {}) {
    const id = ++nextId
    send({id,method,params})
    let timer
    const timeout = new Promise((_,reject) => {
      timer = setTimeout(() => reject(new Error(method+' timeout')), 180000)
    })
    try {
      for (;;) {
        const {done,value} = await Promise.race([replies.next(),timeout])
        if (done) throw new Error(method+' disconnected')
        let frame
        try { frame = JSON.parse(value) } catch { throw new Error('Invalid ACP frame') }
        if (frame.method) {
          observe(frame,send)
          if (frame.id !== undefined && frame.method !== 'session/request_permission') throw new Error('Unexpected reverse request')
        } else if (frame.id === id) {
          if (frame.error) throw new Error(method+' failed ('+Number(frame.error.code)+')')
          return frame.result
        }
      }
    } finally { clearTimeout(timer) }
  }
  try {
    await request('initialize',{protocolVersion:1,clientCapabilities:{_meta:{'io.github.lindongfang.acp-remote/child-history':{version:1}}}})
    return await action(request)
  } finally {
    lines.close()
    job.proc.stdin.end()
    assert.equal((await job.shutdown(5000)).active_processes,0)
  }
}

export async function seedPersistedLiveSession(adapter, cwd, env) {
  return connected(adapter, cwd, env, async request => {
    const session = await request('session/new', {cwd, mcpServers: []})
    const id = session.sessionId
    assert.ok(id, 'Missing persisted live session id')
    const response = await request('session/prompt', {
      sessionId: id,
      prompt: [{type: 'text', text: 'Reply PI_SEED_OK.'}],
    })
    assert.equal(response.stopReason, 'end_turn', 'Seed live turn did not finish')
    assert.ok((await request('session/list', {cwd})).sessions.some(s => s.sessionId === id), 'Seeded session missing from session/list')
    return id
  })
}

export async function runLive(state, work, adapter, seedLivePiEnvironment) {
  const {env,seeded} = await seedLivePiEnvironment(state,work)
  assert.ok(seeded,'Missing isolated model configuration')
  const cwd = path.join(work,'workspace')
  await installGate(cwd,env.PI_CODING_AGENT_DIR)
  const params = {cwd,mcpServers:[]}
  const note = path.join(cwd,'probe-note.txt')
  await writeFile(note,'ORIGINAL_LINE\n')
  const sessionId = await connected(adapter,cwd,env,async request => {
    const session = await request('session/new',params)
    const id = session.sessionId
    const modelCount = session.models?.availableModels?.length
    assert.ok(id && modelCount > 0,'Missing live session or models')
    const events = new Set()
    let diff = false, completed = false
    const response = await request('session/prompt',{sessionId:id,prompt:[
      {type:'resource',resource:{uri:'file:///probe/spec.txt',mimeType:'text/plain',text:'PI_LIVE_TOKEN_901'}},
      {type:'text',text:'Use the edit tool to replace ORIGINAL_LINE in probe-note.txt with the token from the attached resource. Reply PI_LIVE_DONE_901.'}
    ]},frame => {
      assert.ok(frame.id === undefined,'Unexpected built-in permission request')
      const u = frame.params?.update
      if (!u) return
      events.add(u.sessionUpdate)
      completed ||= u.sessionUpdate === 'tool_call_update' && u.status === 'completed'
      diff ||= Array.isArray(u.content) && u.content.some(x => x.type === 'diff')
    })
    assert.ok(response.stopReason === 'end_turn' && completed && events.has('tool_call') && events.has('agent_message_chunk'),'Incomplete live edit events')
    assert.ok((await readFile(note,'utf8')).includes('PI_LIVE_TOKEN_901'),'Live edit missing')
    assert.ok((await request('session/list',{cwd})).sessions.some(s => s.sessionId === id))
    console.log(JSON.stringify({liveEdit:true,modelCount,diff,reverseFs:0,reverseTerminal:0,builtinPermissions:0}))
    return id
  })
  await connected(adapter,cwd,env,async request => {
    const replay = new Set()
    await request('session/load',{...params,sessionId},f => replay.add(f.params?.update?.sessionUpdate))
    assert.ok(replay.has('user_message_chunk') && replay.has('agent_message_chunk') && (replay.has('tool_call') || replay.has('tool_call_update')),'Incomplete replay')
    const prompt = (text,observe) => request('session/prompt',{sessionId,prompt:[{type:'text',text}]},observe)
    let cancelled = false
    const stopped = await prompt('Use the shell tool to sleep 20 seconds before replying.',(f,send) => {
      if (!cancelled && ['tool_call','agent_message_chunk','agent_thought_chunk'].includes(f.params?.update?.sessionUpdate)) {
        cancelled = true
        send({method:'session/cancel',params:{sessionId}})
      }
    })
    assert.ok(cancelled && stopped.stopReason === 'cancelled','Cancellation failed')
    assert.ok((await prompt('/session')).stopReason === 'end_turn')
    assert.ok((await request('session/new',params)).sessionId !== sessionId)
    await writeFile(path.join(cwd,'.trigger-confirm'),'1')
    let approved = false
    const gated = await prompt('Use the read tool to read probe-note.txt and reply DONE.',(f,send) => {
      if (f.method !== 'session/request_permission') return
      const {toolCall,options} = f.params
      assert.ok(toolCall.toolCallId.startsWith('pi-ui-') && options.some(o => o.kind === 'allow_once' && o.optionId === 'yes') && options.some(o => o.kind === 'reject_once' && o.optionId === 'no'))
      approved = true
      send({id:f.id,result:{outcome:{outcome:'selected',optionId:'yes'}}})
    })
    assert.ok(approved && gated.stopReason === 'end_turn' && await readFile(path.join(cwd,'gate-result'),'utf8') === 'approved')
  })
  console.log(JSON.stringify({liveReplay:true,cancelled:true,recovered:true,restoredAfterSecondSession:true,extensionApproved:true,activeProcesses:0}))
}
