import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import assert from 'node:assert/strict'
import { connect } from 'node:net'
import { access, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { setTimeout as delay } from 'node:timers/promises'

async function bounded(promise, ms, label) {
  let timer
  try {
    return await Promise.race([promise, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(label)), ms)
    })])
  } finally { clearTimeout(timer) }
}

export async function startJob(executable, args, cwd, env, inheritStdio = true, hooks = {}) {
  const root = fileURLToPath(new URL('../../../../', import.meta.url))
  const binary = path.join(root, 'app/target/debug/pi-owned-probe.exe')
  try { await access(binary) } catch {
    const build = spawnSync('cargo', ['build','--locked','--manifest-path','testing/probes/pi-harness/acceptance/Cargo.toml',
      '--bin','pi-owned-probe','--target-dir','app/target'], {cwd:root, stdio:'inherit'})
    if (build.status !== 0) throw new Error('supervisor build failed')
  }
  const base = path.join(root, '.tmp')
  await mkdir(base, {recursive:true})
  const dir = await mkdtemp(path.join(base, 'pi-job-'))
  const ready = path.join(dir, 'ready.json')
  const spec = path.join(dir, 'spec.json')
  let proc, closed
  async function forceStop() {
    if (proc?.pid && proc.exitCode === null) {
      spawnSync('taskkill.exe', ['/PID',String(proc.pid),'/T','/F'], {stdio:'ignore', timeout:3000})
    }
    if (closed) await bounded(closed, 3000, 'supervisor exit timeout')
  }
  const defaultClean = () => rm(dir, {recursive:true,force:true,maxRetries:5,retryDelay:100})
  const clean = hooks.clean ?? defaultClean
  try {
    // The supervisor inherits the selected environment. Avoid persisting its values.
    await writeFile(spec, JSON.stringify({executable,args,cwd,env:{},inheritStdio}))
    proc = spawn(binary, ['supervise',spec,ready], {cwd,env,windowsHide:true,stdio:['pipe','pipe','ignore']})
    closed = once(proc,'close')
    closed.catch(() => {})
    proc.stdin.on('error', () => {})
    let port
    const deadline = Date.now()+18000
    while (!port) {
      try { port = JSON.parse(await readFile(ready,'utf8')).controlPort } catch (error) {
        if (error.code !== 'ENOENT') throw error
        if (proc.exitCode !== null || Date.now() >= deadline) throw new Error('supervisor failed to start')
        await delay(20)
      }
    }
    await rm(spec)
    let stopping
    async function stop(timeoutMs) {
      let socket, stopError, report
      const cleanupErrors = []
      try {
        let response = ''
        if (proc.exitCode === null) {
          socket = connect(port,'127.0.0.1')
          socket.on('error', () => {})
          socket.end(JSON.stringify({timeoutMs})+'\n')
          socket.setEncoding('utf8')
          socket.on('data', chunk => { response += chunk })
        }
        await bounded(closed, timeoutMs+2500, 'supervisor shutdown timeout')
        // Natural completion can close the listener before the control connection.
        report = JSON.parse(response.trim() || await readFile(path.join(dir,'ready.report'),'utf8'))
        if (proc.exitCode !== 0 || report.active_processes !== 0) throw new Error('incomplete Job shutdown')
      } catch (error) { stopError = error }
      try { if (stopError) await forceStop() } catch (error) { cleanupErrors.push(error) }
      try { socket?.destroy() } catch (error) { cleanupErrors.push(error) }
      try { await clean(dir, defaultClean) } catch (error) { cleanupErrors.push(error) }
      if (stopError) {
        if (cleanupErrors.length) stopError.cleanupErrors = [...(stopError.cleanupErrors ?? []), ...cleanupErrors]
        throw stopError
      }
      if (cleanupErrors.length) {
        const error = new AggregateError(cleanupErrors, 'supervisor cleanup failed')
        error.shutdownReport = report
        throw error
      }
      return report
    }
    return {proc, closed, shutdown:ms => stopping ??= stop(ms)}
  } catch (error) {
    const cleanupErrors = []
    try { await forceStop() } catch (failure) { cleanupErrors.push(failure) }
    try { await clean(dir, defaultClean) } catch (failure) { cleanupErrors.push(failure) }
    if (cleanupErrors.length) error.cleanupErrors = [...(error.cleanupErrors ?? []), ...cleanupErrors]
    throw error
  }
}

export async function handshake(adapter, cwd, env, protocolVersion, capabilities, options = {}) {
  const job = await startJob(options.executable ?? process.execPath, options.args ?? [adapter], cwd, env, true, options.jobHooks)
  const child = job.proc
  const lines = createInterface({input:child.stdout})
  const replies = lines[Symbol.asyncIterator]()
  let timer
  const deadline = new Promise((_,reject) => {
    timer = setTimeout(() => reject(new Error('handshake timeout')), options.timeoutMs ?? 30000)
  })
  let primary
  const reverse = []
  let id = 0
  async function request(method, params) {
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }) + '\n')
    for (;;) {
      const { value, done } = await Promise.race([replies.next(), deadline])
      if (done) throw new Error('Adapter exited before ' + method + ' response')
      const msg = JSON.parse(value)
      if (msg.method && msg.id !== undefined) {
        reverse.push({ family: msg.method.startsWith('fs/') ? 'fs' : msg.method.startsWith('terminal/') ? 'terminal' : 'other', code: -32601 })
        child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, error: { code: -32601, message: 'Method not found' } }) + '\n')
      } else if (msg.id === id) return msg
    }
  }
  try {
    const params = { protocolVersion, [protocolVersion === 1 ? 'clientCapabilities' : 'capabilities']: capabilities }
    const init = await request('initialize', params)
    assert.equal(init.result?.protocolVersion, 1)
    const advertised = init.result.agentCapabilities
    assert.equal(advertised.promptCapabilities.audio, false)
    assert.deepEqual(advertised.mcpCapabilities, { http: false, sse: false })
    assert.equal(advertised.sessionCapabilities.resume, undefined)
    assert.equal(advertised.sessionCapabilities.close, undefined)
    const list = await request('session/list', { cwd })
    assert.deepEqual(list.result?.sessions, [])
    assert.equal(list.result.nextCursor, null)
    const load = await request('session/load', { cwd, sessionId: 'missing-probe-session', mcpServers: [] })
    assert.equal(load.error?.code, -32602)
    const session = await request('session/new', { cwd, mcpServers: [] })
    assert.equal(session.error?.code, -32000)
    const finalList = await request('session/list', { cwd })
    assert.deepEqual(finalList.result?.sessions, [])
    console.log(JSON.stringify({ offer: protocolVersion, capabilities, initialize: init.result,
      list: list.result, loadError: load.error.code, newError: session.error.code, finalList: finalList.result, reverse }))
  } catch (error) {
    primary = error
    throw error
  } finally {
    const errors = []
    try { clearTimeout(timer) } catch (error) { errors.push(error) }
    try { lines.close() } catch (error) { errors.push(error) }
    try { child.stdin.end() } catch (error) { errors.push(error) }
    try {
      const report = await job.shutdown(5000)
      assert.equal(report.active_processes, 0)
      if (primary) primary.shutdownReport = report
    } catch (error) {
      if (primary && error.shutdownReport) primary.shutdownReport = error.shutdownReport
      errors.push(...(error instanceof AggregateError ? error.errors : [error]))
    }
    if (errors.length && !primary) throw new AggregateError(errors, 'handshake cleanup failed')
    if (errors.length) primary.cleanupErrors = [...(primary.cleanupErrors ?? []), ...errors]
  }
}
