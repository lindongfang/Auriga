import { handshake } from './handshake.mjs'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFile, readFile, writeFile, open, lstat, mkdir, mkdtemp, readdir, realpath, readlink, rm, stat } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../../../../', import.meta.url))

const credentialNames = new Set(['auth.json', 'models.json', 'models-store.json'])
const isProtectedCredentialName = name => credentialNames.has(path.basename(name).toLowerCase())

async function inspect(name, fn = stat) {
  try { return await fn(name) } catch (error) {
    if (!['ENOENT', 'ENOTDIR'].includes(error.code)) throw error
    return null
  }
}

export async function resolveState(env, entry) {
  const candidates = [env.PI_CODING_AGENT_DIR?.trim(), env.USERPROFILE && path.join(env.USERPROFILE, '.pi', 'agent'),
    entry && path.basename(path.dirname(entry)).toLowerCase() === 'bin' && path.dirname(path.dirname(entry))]
  const missing = []
  const checked = new Set()
  for (const candidate of candidates.filter(Boolean)) {
    const name = path.resolve(candidate)
    const key = process.platform === 'win32' ? name.toLowerCase() : name
    if (checked.has(key)) continue
    checked.add(key)
    const info = await inspect(name)
    if (info?.isDirectory()) return { resolvedState: name, missing }
    if (!info) missing.push(name)
  }
  return { resolvedState: null, missing }
}

export async function snapshot(state, options = {}) {
  const fsOps = { lstat, stat, realpath, readlink, readdir, open, ...options.fs }
  if (!state || !await inspect(state, fsOps.lstat)) return null
  const rows = []
  const files = []
  const protectedAuthTargets = new Set()
  const normalize = real => process.platform === 'win32' ? real.toLowerCase() : real
  const candidateAuthPaths = new Set([...credentialNames].map(name => path.join(state, name)))
  const discoveredAuthPaths = new Set()
  const visited = new Set()
  async function visit(relative) {
    const name = path.join(state, relative)
    let info = await fsOps.lstat(name)
    const link = info.isSymbolicLink()
    const digest = link && createHash('sha256').update(await fsOps.readlink(name)).digest('hex')
    if (link) info = await inspect(name, fsOps.stat)
    if (!info) rows.push([relative, 'broken-link', digest])
    else if (info.isDirectory()) {
      rows.push(link ? [relative, 'dir-link', digest] : [relative, 'dir'])
      const real = normalize(await fsOps.realpath(name))
      for (const credential of credentialNames) candidateAuthPaths.add(path.join(name, credential))
      if (visited.has(real)) return
      visited.add(real)
      for (const child of (await fsOps.readdir(name)).sort()) await visit(path.join(relative, child))
    } else if (info.isFile()) {
      const row = [relative]
      rows.push(row)
      if (!link && !isProtectedCredentialName(name)) {
        files.push({ knownAuth: false, name, real: null, fileId: null, link, digest, info, row })
        return
      }
      const real = normalize(await fsOps.realpath(name))
      const id = await fsOps.stat(name, { bigint: true })
      const fileId = id.ino !== 0n && id.dev + ':' + id.ino
      const knownAuth = [name, real].some(isProtectedCredentialName)
      if (knownAuth) {
        discoveredAuthPaths.add(name)
        protectedAuthTargets.add(real)
        const fh = await fsOps.open(name, 'r')
        try {
          const identity = await fh.stat({ bigint: true })
          if (identity.ino !== 0n) protectedAuthTargets.add(identity.dev + ':' + identity.ino)
        } finally { await fh.close() }
      }

      files.push({ knownAuth, name, real, fileId, link, digest, info, row })
    } else rows.push([relative, 'other', digest, info.size, info.mtimeMs])
  }
  async function probeAuthCandidate(candidate) {
    const identity = await inspect(candidate, p => fsOps.stat(p, { bigint: true }))
    if (!identity) return
    if (identity.ino !== 0n) protectedAuthTargets.add(identity.dev + ':' + identity.ino)
    const real = await inspect(candidate, fsOps.realpath)
    if (real) protectedAuthTargets.add(normalize(real))
  }
  await visit('')
  for (const candidate of discoveredAuthPaths) await probeAuthCandidate(candidate)
  const buffer = Buffer.alloc(64 * 1024)
  for (const { knownAuth, name, real, fileId, link, digest, info, row } of files) {
    const record = (auth, metadata) => {
      row.push(link ? (auth ? 'file-link-auth' : 'file-link') : (auth ? 'auth-file' : 'file'))
      if (link) row.push(digest)
      row.push(Number(metadata.size), Number(metadata.mtimeMs))
    }
    if (knownAuth || protectedAuthTargets.has(real) || protectedAuthTargets.has(fileId)) {
      record(true, info)
      continue
    }
    const fh = await fsOps.open(name, 'r')
    try {
      const hStat = await fh.stat({ bigint: true })
      const candidates = hStat.nlink > 1n || hStat.ino === 0n || link
        ? new Set([...credentialNames].map(base => path.join(path.dirname(name), base)).concat([...discoveredAuthPaths, ...candidateAuthPaths]))
        : discoveredAuthPaths
      const rootEntries = await fsOps.readdir(state)
      for (const entry of rootEntries) {
        if (isProtectedCredentialName(entry)) discoveredAuthPaths.add(path.join(state, entry))
      }
      const hId = hStat.ino !== 0n && hStat.dev + ':' + hStat.ino
      for (const candidate of candidates) {
        await probeAuthCandidate(candidate)
        if (protectedAuthTargets.has(hId)) break
      }
      for (const credential of credentialNames) {
        const sibling = path.join(path.dirname(name), credential)
        if (!candidates.has(sibling)) await probeAuthCandidate(sibling)
      }
      const nowReal = await fsOps.realpath(name).then(normalize, () => null)
      if (protectedAuthTargets.has(hId) || (nowReal && (protectedAuthTargets.has(nowReal) ||
        isProtectedCredentialName(nowReal)))) {
        record(true, hStat)
        continue
      }
      record(false, hStat)
      const hash = createHash('sha256')
      while (true) {
        const { bytesRead } = await fh.read(buffer, 0, buffer.length, null)
        if (!bytesRead) break
        hash.update(buffer.subarray(0, bytesRead))
      }
      row.push(hash.digest('hex'))
    } finally { await fh.close() }
  }
  return JSON.stringify(rows)
}

export async function compareState({ resolvedState, missing }, before) {
  const after = await snapshot(resolvedState)
  let state = before !== after ? 'changed' : before === null ? 'unverified' : 'unchanged'
  for (const name of missing) if (await inspect(name)) state = 'changed'
  return { state, authComparison: 'metadata-only', authContentIntegrity: 'unverified' }
}

export async function seedLivePiEnvironment(resolvedState, workDir, sourceEnv = process.env) {
  const env = { PI_SKIP_VERSION_CHECK: '1', PI_TELEMETRY: '0' }
  for (const key of ['SystemRoot','ComSpec','PATHEXT','PATH','WINDIR','SystemDrive','ProgramFiles',
    'ProgramFiles(x86)','ProgramData','HTTPS_PROXY','HTTP_PROXY','ALL_PROXY','NO_PROXY',
    'NODE_EXTRA_CA_CERTS','SSL_CERT_FILE','SSL_CERT_DIR']) {
    if (sourceEnv[key]) env[key] = sourceEnv[key]
  }
  for (const key of ['PI_CODING_AGENT_DIR','PI_CODING_AGENT_SESSION_DIR','HOME','USERPROFILE',
    'APPDATA','LOCALAPPDATA','TEMP','TMP']) {
    env[key] = path.resolve(workDir, key)
    await mkdir(env[key], { recursive: true })
  }
  let seeded = false
  const settings = { sessionDir: env.PI_CODING_AGENT_SESSION_DIR, quietStartup: true }
  if (resolvedState) {
    for (const name of credentialNames) {
      try {
        await copyFile(path.join(resolvedState, name), path.join(env.PI_CODING_AGENT_DIR, name))
        if (name !== 'models-store.json') seeded = true
      } catch (error) { if (error.code !== 'ENOENT') throw new Error('Credential isolation failed') }
    }
    let defaults
    try { defaults = JSON.parse(await readFile(path.join(resolvedState, 'settings.json'), 'utf8')) }
    catch (error) { if (error.code !== 'ENOENT') throw new Error('Could not isolate Pi defaults') }
    for (const key of ['defaultProvider','defaultModel','defaultThinkingLevel','thinkingLevel']) {
      if (typeof defaults?.[key] === 'string') settings[key] = defaults[key]
    }
  }
  await writeFile(path.join(env.PI_CODING_AGENT_DIR, 'settings.json'), JSON.stringify(settings))
  return { env, seeded }
}
async function main() {
  const where = spawnSync('where.exe', ['pi.cmd'], { encoding: 'utf8' })
  const entry = where.stdout?.trim().split(/\r?\n/)[0]
  const adapter = fileURLToPath(new URL('node_modules/pi-acp/dist/index.js', import.meta.url))
  if (!entry || !(await stat(adapter).catch(error => {
    if (error.code !== 'ENOENT') throw error
  }))?.isFile()) {
    console.log(JSON.stringify({ status: 'not-run', missing: !entry ? 'pi.cmd' : 'pi-acp' }))
    if (process.argv.includes('--live')) process.exitCode = 1
    return
  }
  const selection = await resolveState(process.env, entry)
  const before = await snapshot(selection.resolvedState)
  const tmp = path.join(root, '.tmp')
  await mkdir(tmp, { recursive: true })
  const work = await mkdtemp(path.join(tmp, 'pi-harness-'))
  try {
    const env = {}
    for (const key of ['SystemRoot', 'ComSpec', 'PATHEXT', 'PATH']) env[key] = process.env[key]
    for (const key of ['PI_CODING_AGENT_DIR', 'PI_CODING_AGENT_SESSION_DIR', 'HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP']) {
      env[key] = path.join(work, key)
      await mkdir(env[key])
    }
    Object.assign(env, { PI_OFFLINE: '1', PI_SKIP_VERSION_CHECK: '1', PI_TELEMETRY: '0' })
    const version = spawnSync(env.ComSpec, ['/d', '/c', 'pi.cmd --version'], {
      env, cwd: work, encoding: 'utf8', timeout: 15000
    })
    const observed = version.stdout?.trim()
    if (version.status !== 0 || !/^\d+\.\d+\.\d+(?:[-+][\w.-]+)?$/.test(observed)) {
      throw new Error('Isolated Pi version query failed')
    }
    console.log(JSON.stringify({ pi: observed }))
    const rpc = spawnSync(env.ComSpec, ['/d', '/c', 'pi.cmd --mode rpc --no-themes'], {
      cwd: work, env, encoding: 'utf8', timeout: 20000,
      input: '{"jsonrpc":"2.0","id":"probe","method":"initialize","params":{"protocolVersion":1}}\n'
    })
    const frames = rpc.stdout?.trim().split(/\r?\n/).filter(Boolean).map(line => JSON.parse(line)) ?? []
    if (rpc.error || !frames.some(frame => frame.type === 'response' && frame.success === false) ||
        frames.some(frame => frame.jsonrpc === '2.0' && frame.id === 'probe' && frame.result)) {
      throw new Error('Pi RPC negative control did not return a non-ACP response')
    }
    console.log(JSON.stringify({ rawPiRpc: 'non-ACP', acpInitialized: false }))
    if (process.argv.includes('--owned')) {
      const result = spawnSync(path.join(root, 'app/target/debug/pi-owned-probe.exe'), [
        path.join(root, 'testing/probes/pi-harness/profiles/windows-node.json'), process.execPath, adapter
      ], { env, cwd: work, stdio: ['ignore', 'inherit', 'inherit'], timeout: 60000 })
      if (result.status !== 0) throw new Error('OwnedProcess acceptance failed')
    }
    if (process.argv.includes('--live')) {
      const { runLive } = await import('./live.mjs')
      await runLive(selection.resolvedState, path.join(work, 'live'), adapter, seedLivePiEnvironment)
    }
    for (const version of [1, 2]) {
      for (const caps of [{}, { _meta: { 'io.github.lindongfang.acp-remote/child-history': { version: 1 } } }]) {
        await handshake(adapter, work, env, version, caps)
      }
    }
    if (process.argv.includes('--browser')) {
      const script = path.join(root, 'testing/probes/pi-harness/acceptance/node-https.ps1')
      const browserEnv = { ...env }
      for (const key of ['ProgramFiles', 'ProgramFiles(x86)', 'ProgramData', 'SystemDrive', 'WINDIR']) {
        if (process.env[key]) browserEnv[key] = process.env[key]
      }
      const modes = process.argv.includes('--controlled') ? ['-Browser', '-Controlled'] : ['-Browser']
      if (process.argv.includes('--live')) modes.push('-Live')
      for (const mode of modes) {
        const childEnv = { ...browserEnv }
        if (mode === '-Live') {
          delete childEnv.PI_OFFLINE
          childEnv.PI_PROBE_REAL_STATE_DIR = selection.resolvedState
          for (const key of ['HTTPS_PROXY','HTTP_PROXY','ALL_PROXY','NO_PROXY','NODE_EXTRA_CA_CERTS','SSL_CERT_FILE','SSL_CERT_DIR']) {
            if (process.env[key]) childEnv[key] = process.env[key]
          }
        }
        const result = spawnSync('pwsh.exe', ['-NoProfile', '-File', script, mode], {
          cwd: work, env: childEnv, stdio: ['ignore', 'inherit', 'inherit']
        })
        if (result.status !== 0) throw new Error('Browser acceptance failed')
      }
    }
    if (!process.argv.includes('--live')) console.log(JSON.stringify({ modelPrompt: 'not-run', modelTool: 'not-run', modelApproval: 'not-run',
      reason: 'No isolated model credentials supplied' }))
  } finally {
    try {
      await rm(work, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 })
    } catch (error) {
      console.log(JSON.stringify({ tempCleanup: 'failed', code: error.code }))
      process.exitCode = 1
    }
    try {
      const report = await compareState(selection, before)
      console.log(JSON.stringify(report))
      if (report.state === 'changed' || (process.argv.includes('--live') && report.state !== 'unchanged')) process.exitCode = 1
    } catch (error) {
      console.log(JSON.stringify({ state: 'unverified', authComparison: 'metadata-only',
        authContentIntegrity: 'unverified', code: error.code }))
      process.exitCode = 1
    }
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { await main() } catch {
    console.error(JSON.stringify({piProbeFailure:true}))
    process.exitCode = 1
  }
}
