// NPKG-002/003。只接触本次新建的数据根。需要真实终端确认的操作在这里仅测拒绝。
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { createHash, generateKeyPairSync } from 'node:crypto'
import { once } from 'node:events'
import { copyFileSync, constants, mkdtempSync, readFileSync, realpathSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

const [auri, out] = process.argv.slice(2).map(p => realpathSync(p))
const info = JSON.parse(readFileSync(join(out, 'clients.json'), 'utf8')).programs.local
const exe = join(out, info.bin)
const hash = p => createHash('sha256').update(readFileSync(p)).digest('hex')
assert.equal(hash(exe), info.sha256)
assert.notEqual(dirname(realpathSync(exe)), dirname(auri))
const root = mkdtempSync(join(out, 'ordinary-'))
const second = join(root, 'second')
const data = join(root, 'first')
const sameName = join(root, 'auri-desktop' + (process.platform === 'win32' ? '.exe' : ''))
copyFileSync(exe, sameName, constants.COPYFILE_EXCL)
assert.equal(hash(sameName), info.sha256)

function cli(dir, args) {
  const result = spawnSync(auri, [...args, '--data-dir', dir, '--log-dir', join(dir, 'logs')], {
    windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], encoding: 'utf8', timeout: 15_000,
  })
  if (result.error) throw result.error
  assert.notEqual(result.status, null)
  return result
}
function query(dir, ...args) {
  const result = cli(dir, [...args, '--json'])
  assert.equal(result.status, 0, args[0] + ' failed')
  try { return JSON.parse(result.stdout) } catch { throw new Error('missing JSON response') }
}
function rejected(dir, args, code) {
  const result = cli(dir, args)
  assert.equal(result.status, code, args.slice(0, 2).join(' ') + ' refusal')
}
const { publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
const publicPart = publicKey.export({ type: 'spki', format: 'der' }).toString('base64')
const approve = ['device', 'approve', '--device-id', 'npkg-refusal', '--role', 'client', '--pubkey', publicPart]
const online = ['device', 'approve', '--request-id', 'npkg-only-online']
rejected(data, online, 1)
rejected(data, approve, 1)
rejected(data, ['device', 'approve'], 2)
rejected(data, [...approve, '--request-id', 'npkg-conflicting-input'], 2)
for (const flag of ['--force', '--yes']) rejected(data, [...approve, flag], 2)
console.log('offline and conflicting inputs rejected')

async function foreground(dir, run) {
  const child = spawn(auri, ['daemon', 'start', '--foreground', '--data-dir', dir, '--log-dir', join(dir, 'logs')], {
    windowsHide: true, stdio: 'ignore',
  })
  await once(child, 'spawn')
  const exit = once(child, 'exit')
  try {
    const started = performance.now()
    let ready = false
    do {
      assert.equal(child.exitCode, null, 'node exited before ready')
      ready = cli(dir, ['status', '--json']).status === 0
      if (!ready) await delay(25)
    } while (!ready && performance.now() - started < 15_000)
    assert.ok(ready, 'node readiness timeout')
    const status = query(dir, 'status')
    assert.ok(status.nodeId && status.identityFingerprint && !status.remoteGatewayEnabled)
    console.log('node pid=' + child.pid + ' protected=' + status.keyProtection + ' remote=false')
    await run(status)
  } finally {
    if (child.exitCode === null && child.signalCode === null) {
      try {
        assert.equal(cli(dir, ['stop']).status, 0, 'orderly stop')
      } finally {
        const result = await Promise.race([exit, delay(15_000, null, { ref: false })])
        if (result === null) {
          // 只回收刚刚在独占新根创建的前台进程，超时始终判失败。
          if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL')
          if (!await Promise.race([exit, delay(5_000, null, { ref: false })])) child.unref()
          assert.fail('foreground stop timed out')
        }
      }
    }
    const [code] = await exit
    assert.equal(code, 0, 'node exit')
    assert.notEqual(cli(dir, ['status', '--json']).status, 0)
  }
}
await foreground(data, async first => {
  assert.equal(cli(data, ['daemon', 'start']).status, 0)
  rejected(data, ['daemon', 'start', '--foreground'], 1)
  query(data, 'doctor')
  await foreground(second, async other => {
    assert.ok(first.nodeId !== other.nodeId && first.identityFingerprint !== other.identityFingerprint)
    for (const bin of [exe, sameName]) {
      const run = spawnSync(bin, [data], { input: first.nodeId + '\n', encoding: 'utf8', windowsHide: true, timeout: 30_000 })
      if (run.error) throw run.error
      if (run.status !== 0) throw new Error(run.stderr.match(/local check failed at line \d+/)?.[0] ?? 'external consumer failed')
      assert.match(run.stdout, /^local pid=\d+ status=matched scope=LocalAdmin /)
      console.log('same-name=' + (bin === sameName) + ' ' + run.stdout.trim())
    }
    assert.ok(query(second, 'status').nodeId === other.nodeId)
  })
  rejected(data, ['remote', 'enable', '--listen', '127.0.0.1:0'], 1)
  rejected(data, approve, 1)
  rejected(data, online, 1)
  assert.equal(query(data, 'remote', 'status').enabled, false)
  assert.equal(query(data, 'device', 'list').devices.length, 0)
  assert.ok(query(data, 'status').nodeId === first.nodeId)
  console.log('same root unique, distinct root isolated, noninteractive denied, remote=false devices=0')
})
console.log('ordinary node and local client passed, both processes stopped')
