// 正式包只能从当前干净提交导出。开发核对单列，每个文件记录实际字节和 Git 对象。
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { checkPath, digest, equal, invoke, measure, repository, requireFact, store } from './material.mjs'

const git = (...args) => invoke('git.exe', args, { cwd: repository, phase: 'git' })
export const head = () => git('rev-parse', '--verify', 'HEAD')
function entry(name) {
  requireFact(name && !name.includes('\\') && !name.includes(':') &&
    !name.split('/').some(s => !s || s === '..' || s === '.' || s.toLowerCase() === '.git'), 'unsafe-source')
  return name
}
const split = value => value.split('\0').filter(Boolean)
export function tree(commit) {
  return split(git('ls-tree', '-rz', commit)).map(line => {
    const [meta, name, ...extra] = line.split('\t')
    requireFact(/^100(644|755) blob [0-9a-f]{40}$/.test(meta) && !extra.length, 'unsupported-git-entry')
    return { name: entry(name), object: meta.split(' ')[2] }
  })
}

function blob(bytes) {
  // 复算 git hash-object --no-filters 的目录项。清单另对每件文件计算 SHA-256。
  return createHash('sha1').update('blob ' + bytes.length + '\0').update(bytes).digest('hex')
}

function checkFiles(base, entries, exact) {
  return entries.map(({ name, object }) => {
    const path = join(base, name)
    checkPath(path)
    const data = readFileSync(path)
    const actual = blob(data)
    if (exact) equal(actual, object, 'git-object-mismatch')
    return { name, object, actual, sha256: digest(data) }
  })
}

export function walk(root) {
  checkPath(root, true)
  const names = []
  function visit(prefix) {
    for (const file of readdirSync(join(root, prefix), { withFileTypes: true })) {
      const name = entry(prefix + file.name)
      if (file.isDirectory()) { checkPath(join(root, name), true); visit(name + '/') }
      else { requireFact(file.isFile(), 'unexpected-output-type'); names.push(name) }
    }
  }
  visit('')
  return names.sort()
}

function developerCopy(entries, source) {
  const additions = split(git('ls-files', '-oz', '--exclude-standard'))
  for (const file of additions) {
    requireFact(/^(crates\/|clients\/apps\/desktop\/src-tauri\/|testing\/ci\/|testing\/guides\/)/.test(file) &&
      /\.(rs|ps1|cs|c|h|mjs|md|json)$/.test(file), 'unrelated-development-input')
    entries.push({ name: entry(file), object: null })
  }
  for (const { name } of entries) {
    const src = join(repository, name)
    const dest = join(source, name)
    checkPath(src)
    mkdirSync(dirname(dest), { recursive: true })
    writeFileSync(dest, readFileSync(src), { flag: 'wx' })
  }
}

export function exportSource(root, development) {
  const commit = head()
  const entries = tree(commit)
  requireFact(entries.length && new Set(entries.map(e => e.name.toLowerCase())).size === entries.length, 'duplicate-source')
  const source = join(root, 'source')
  mkdirSync(source)
  if (development) developerCopy(entries, source)
  else {
    requireFact(!git('status', '--porcelain', '--untracked-files=all'), 'clean-commit-required')
    const tar = join(root, 'source.tar')
    invoke('git.exe', ['-c','core.autocrlf=input','-c','core.eol=lf','archive','--format=tar',commit],
      { cwd: repository, out: tar, phase: 'source-archive' })
    invoke('tar.exe', ['-xf',tar,'-C',source], { cwd: root, phase: 'source-unpack' })
  }
  equal(walk(source), entries.map(e => e.name).sort(), 'source-file-set')
  requireFact(!existsSync(join(source, 'clients/apps/desktop/dist/web')), 'prebuilt-web')
  const objects = checkFiles(source, entries, !development)
  const provenance = { commit, development, objects }
  store(join(root, 'source.json'), provenance)
  verifySource(root, provenance)
  return provenance
}

export function verifySource(root, { commit, development, objects }) {
  equal(head(), commit, 'different-commit')
  const tracked = tree(commit)
  const refs = objects.map(({ name, object }) => ({ name: entry(name), object }))
  equal(refs.filter(r => r.object), tracked, 'source-tree-drift')
  if (!development) equal(refs, tracked, 'extra-input')
  equal(checkFiles(join(root, 'source'), refs, !development), objects, 'changed-source')
  if (development) equal(checkFiles(repository, refs, false), objects, 'changed-developer-input')
  return measure(join(root, 'source.json'))
}
