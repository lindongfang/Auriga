// HAPI-001 在工作区外分别编译两份 Git 原件。旧例的两项失败必须原样出现。
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, isAbsolute, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = realpathSync(fileURLToPath(new URL('../../../', import.meta.url)))
const api = 'crates/harness-api'
const example = api + '/examples/independent.rs'
const before = 'e20b27c25534d3500cc3c07597b2c573d0615838'
const migration = '45d15eeff264fead09f04bb46744e479a154fb28'
const backend = 'd194c78e0c7833b77e5f92d00fa525caafc313b5'
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex')
const git = (...args) => execFileSync('git', ['--no-replace-objects', ...args], { cwd: root })
const revision = ref => git('rev-parse', '--verify', ref).toString().trim()
const candidate = revision('HEAD')
const lock = git('cat-file', 'blob', candidate + ':Cargo.lock')
const fields = readFileSync(new URL('./hapi-frozen.rs', import.meta.url))
const paths = ['Cargo.toml', 'Cargo.lock', api]

function assertSnapshot() {
  assert.equal(revision('HEAD'), candidate)
  assert.equal(git('status', '--porcelain', '-uall', '--', ...paths).length, 0, '接口或工作区依赖有未提交的修改')
}

function sample(ref, blob) {
  assert.equal(revision(ref + ':' + example), blob)
  const bytes = git('cat-file', 'blob', blob)
  assert.equal(createHash('sha1').update('blob ' + bytes.length + '\0').update(bytes).digest('hex'), blob)
  return { ref, blob, bytes }
}

// 不向受测工作树切换版本，也不把仓库其余 crate 放入外部调用方。
function snapshot(parent, ref) {
  const dir = join(parent, ref)
  const tree = git('ls-tree', '-r', '-z', ref, '--', ...paths).toString()
  for (const entry of tree.split('\0').filter(Boolean)) {
    const match = /^100644 blob ([0-9a-f]{40})\t(Cargo\.(?:toml|lock)|crates\/harness-api\/[a-zA-Z0-9_.\/-]+)$/.exec(entry)
    assert.ok(match, '接口快照含未支持的文件')
    const [, id, name] = match
    assert.ok(name.split('/').every(part => part && part !== '..' && part !== '.'))
    const file = join(dir, name)
    mkdirSync(dirname(file), { recursive: true })
    writeFileSync(file, git('cat-file', 'blob', id), { flag: 'wx' })
  }
  return join(dir, api)
}

const legacy = sample('3150544e8963ed6e79df3bc0e43d0e1e3dd97f84', '6f55accc0639f91fe124e8b4d2e2fdc74335116c')
const migrated = sample(migration, 'e76d05c9f96f8ef49a741cee9f3a981ea6abc415')
assert.equal(revision(migration + '^'), before)
const insertions = migrated.bytes.toString().split('\n')
const additions = ['background: false,', 'display: None,']
for (const index of [151, 100]) {
  assert.deepEqual(insertions.splice(index, 2).map(line => line.trim()), additions)
}
assert.deepEqual(Buffer.from(insertions.join('\n')), legacy.bytes)

function cargo(dir, args) {
  const result = spawnSync('cargo', [
    ...args, '--offline', '--manifest-path', join(dir, 'Cargo.toml'), '--message-format=json',
  ], {
    cwd: root,
    env: { ...process.env, CARGO_TARGET_DIR: join(dir, 'target') },
    encoding: 'utf8', timeout: 600000, maxBuffer: 16 * 1024 * 1024,
  })
  if (result.error) throw result.error
  const output = result.stdout.split(/\r?\n/).filter(Boolean).map(line => JSON.parse(line))
  const errors = output.filter(row => row.reason === 'compiler-message' && row.message.level === 'error')
    .map(({ message: diagnostic, target }) => {
      const primary = diagnostic.spans.filter(span => span.is_primary)
      assert.equal(primary.length, 1)
      const [span] = primary
      return {
        target: target.name, file: span.file_name.replaceAll('\\', '/'),
        line: span.line_start, column: span.column_start,
        code: diagnostic.code?.code, message: diagnostic.message,
      }
    })
  const built = output.filter(row => row.reason === 'build-finished').map(row => row.success)
  assert.deepEqual(built, [result.status === 0], 'Cargo 未完成构建或运行断言失败')
  return { exit: result.status, errors }
}

const expected = [
  {
    line: 100, column: 21, code: 'E0063',
    message: 'missing fields `background` and `display` in initializer of `HarnessStreamEvent`',
  },
  {
    line: 149, column: 9, code: 'E0027',
    message: 'pattern does not mention fields `background`, `display`',
  },
].map(item => ({ ...item, target: 'frozen-driver-client', file: 'src/main.rs' }))

let commonLock
function probe(temp, index, ref, location, source) {
  const dir = join(temp, 'consumer-' + index)
  const main = join(dir, 'src/main.rs')
  mkdirSync(dirname(main), { recursive: true })
  writeFileSync(main, source.bytes)
  writeFileSync(join(dir, 'src/lib.rs'), fields)
  writeFileSync(join(dir, 'Cargo.toml'), `[workspace]
[package]
name = "frozen-driver-client"
version = "0.0.0"
edition = "2024"
publish = false
[dependencies]
auriga-harness-api = { path = ${JSON.stringify(location)} }
`)
  // 先从同一份工作区锁离线裁出外部小包的锁，再锁定检查旧结构体、事件和可执行样例。
  const lockPath = join(dir, 'Cargo.lock')
  writeFileSync(lockPath, lock)
  const success = { exit: 0, errors: [] }
  assert.deepEqual(cargo(dir, ['check', '--lib']), success)
  commonLock ??= sha256(readFileSync(lockPath))
  assert.equal(sha256(readFileSync(lockPath)), commonLock)
  assert.deepEqual(cargo(dir, ['check', '--lib', '--locked']), success)
  const result = cargo(dir, ['run', '--locked'])
  assert.equal(sha256(readFileSync(lockPath)), commonLock)
  assert.deepEqual(readFileSync(main), source.bytes)
  assert.deepEqual(readFileSync(join(dir, 'src/lib.rs')), fields)
  const historical = source === legacy && ref !== before
  console.log(JSON.stringify({
    index, api: ref, tree: revision(ref + ':' + api), source: source.ref, blob: source.blob,
    lock: commonLock, literalsAndVariants: 'passed',
    compile: result.exit === 0 ? 'passed' : 'failed',
    run: result.exit === 0 ? 'passed' : 'not-run',
    ...result,
  }))
  assert.deepEqual(result, historical ? { exit: 101, errors: expected } : success)
}

assertSnapshot()
const tmp = realpathSync(tmpdir())
const rel = relative(root, tmp)
assert.ok(isAbsolute(rel) || rel.split(/[\\/]/)[0] === '..', '临时目录须在工作区外')
const temp = mkdtempSync(join(tmp, 'auriga-api-'))
try {
  console.log(JSON.stringify({
    candidate, checks: sha256(fields),
    rustc: execFileSync('rustc', ['--version'], { cwd: root, encoding: 'utf8' }).trim(),
    cargo: execFileSync('cargo', ['--version'], { cwd: root, encoding: 'utf8' }).trim(),
  }))
  let count = 0
  for (const ref of [before, migration, backend, candidate]) {
    const location = snapshot(temp, ref)
    for (const source of ref === before ? [legacy] : [legacy, migrated]) {
      probe(temp, ++count, ref, location, source)
    }
  }
  assert.equal(count, 7)
  assertSnapshot()
} finally {
  assert.equal(dirname(realpathSync(temp)), tmp)
  rmSync(temp, { recursive: true, force: true })
}
