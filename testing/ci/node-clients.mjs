// 与 client-consumers.mjs 的六组编译边界分开，生成可实际连接的两个独立程序。
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const ci = dirname(fileURLToPath(import.meta.url))
const root = realpathSync(resolve(ci, '../..'))
const suffix = process.platform === 'win32' ? '.exe' : ''
const hash = file => createHash('sha256').update(readFileSync(file)).digest('hex')
const workspace = readFileSync(join(root, 'Cargo.toml'), 'utf8')
const manifest = join(root, 'crates/client/Cargo.toml')
const external = process.argv[2]
const kind = process.argv[3] ?? 'both'
assert.ok(external && isAbsolute(external), 'provide a new absolute output path outside the repository')
assert.ok(['local', 'remote', 'both'].includes(kind))
const out = join(realpathSync(dirname(resolve(external))), relative(dirname(resolve(external)), resolve(external)))
const rel = relative(root, out)
assert.ok(rel.startsWith('..' + sep) || isAbsolute(rel), 'output must be outside workspace')
mkdirSync(out, { mode: 0o700 })
const cargo = (cwd, ...args) => {
  const result = spawnSync('cargo', [...args, '--offline', '--manifest-path', join(cwd, 'Cargo.toml')], {
    cwd: root, encoding: 'utf8', timeout: 900_000, maxBuffer: 64 * 1024 * 1024,
    env: { ...process.env, CARGO_TARGET_DIR: join(out, 'target') },
  })
  if (result.error) throw result.error
  assert.equal(result.status, 0, result.stderr)
  return result.stdout
}
const lock = join(root, 'Cargo.lock')
const locked = new Set(readFileSync(lock, 'utf8').split('[[package]]').slice(1).map(key))
function key(block) {
  return ['name', 'version', 'source', 'checksum'].map(field =>
    block.match(new RegExp('^' + field + ' = "([^"]+)"', 'm'))?.[1] ?? '').join('|')
}
const provenance = { lock: hash(lock), clientManifest: hash(manifest), programs: {} }
for (const feature of (kind === 'both' ? ['local', 'remote'] : [kind])) {
  const name = 'npkg-' + feature
  const cwd = join(out, name)
  const source = join(ci, 'node-clients', feature + '.rs')
  mkdirSync(join(cwd, 'src'), { recursive: true })
  const sources = { 'main.rs': source }
  if (feature === 'remote') {
    for (const file of ['access.rs', 'session.rs', 'witness.rs']) sources[file] = join(ci, 'node-clients', file)
  }
  for (const [file, path] of Object.entries(sources)) copyFileSync(path, join(cwd, 'src', file))
  copyFileSync(lock, join(cwd, 'Cargo.lock'))
  const deps = feature === 'local' ? [] : ['base64', 'getrandom', 'p256', 'serde_json', 'sha2', 'tokio', 'zeroize']
  const lines = deps.map(dep => {
    const expression = workspace.match(new RegExp('^' + dep + ' = \\{[^\\n]+\\}$', 'm'))
    assert.ok(expression, 'workspace dependency ' + dep)
    return expression[0]
  })
  writeFileSync(join(cwd, 'Cargo.toml'), [
    '[workspace]', '[package]', 'name = "' + name + '"', 'edition = "2024"', 'version = "0.0.0"',
    '[dependencies]', 'auriga-client = { path = ' + JSON.stringify(dirname(manifest)) +
      ', default-features = false, features = ["' + feature + '"] }', ...lines, '',
  ].join('\n'))
  // 独立根换掉顶层 package 后先离线解析，再逐项比对锁定的来源、版本和摘要。
  const metadata = JSON.parse(cargo(cwd, 'metadata', '--format-version', '1'))
  assert.deepEqual(metadata.workspace_members, [metadata.resolve.root])
  const packages = readFileSync(join(cwd, 'Cargo.lock'), 'utf8').split('[[package]]').slice(1).map(key)
  assert.ok(packages.every(p => locked.has(p) || p === name + '|0.0.0||'), 'dependency diverged from repository lock')
  const client = metadata.packages.find(p => p.name === 'auriga-client')
  assert.equal(realpathSync(client.manifest_path), manifest)
  const enabled = metadata.resolve.nodes.find(n => n.id === client.id).features
  assert.deepEqual(enabled, [feature])
  const graph = cargo(cwd, 'tree', '--locked', '-e', 'normal', '--prefix', 'none')
  const localDeps = [...new Set(graph.match(/^auriga-[a-z-]+/gm))].sort()
  const expected = ['auriga-client', 'auriga-protocol']
  if (feature === 'local') expected.push('auriga-platform')
  assert.deepEqual(localDeps, expected.sort())
  writeFileSync(join(cwd, 'dependencies.txt'), graph)
  cargo(cwd, 'build', '--locked', '--release')
  const bin = name + suffix
  copyFileSync(join(out, 'target/release', bin), join(out, bin))
  provenance.programs[feature] = { bin, enabled, localDeps, sha256: hash(join(out, bin)), source: Object.fromEntries(Object.entries(sources).map(([name, path]) => [name, hash(path)])), packages: packages.length }
  console.log(JSON.stringify(provenance.programs[feature]))
}
assert.equal(hash(lock), provenance.lock)
writeFileSync(join(out, 'clients.json'), JSON.stringify(provenance, null, 2) + '\n')
