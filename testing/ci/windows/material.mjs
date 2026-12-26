// 组包与只读核验共享的小型工具。记录校验值，不转储环境、日志或文件内容。
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { closeSync, lstatSync, openSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { dirname, isAbsolute, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const tools = dirname(fileURLToPath(import.meta.url))
export const repository = resolve(tools, '../../..')
export const target = 'x86_64-pc-windows-msvc'
export const digest = data => createHash('sha256').update(data).digest('hex')
export const json = file => JSON.parse(readFileSync(file, 'utf8').replace(/^\uFEFF/, ''))
export const store = (file, value) => writeFileSync(file, JSON.stringify(value, null, 2) + '\n', { flag: 'wx' })

export function requireFact(value, reason) {
  if (!value) throw new Error(reason)
}

export function contained(parent, child) {
  const path = relative(parent, child)
  return path !== '..' && !path.startsWith('..\\') && !path.startsWith('../') && !isAbsolute(path)
}

export function checkPath(filename, directory = false) {
  const info = lstatSync(filename)
  requireFact(directory ? info.isDirectory() : info.isFile(), 'wrong-file-type')
  requireFact(relative(resolve(filename), realpathSync.native(filename)) === '', 'unexpected-redirect')
  return info
}

export function measure(file) {
  const info = checkPath(file)
  return { bytes: info.size, sha256: digest(readFileSync(file)) }
}

export function equal(actual, expected, reason) {
  requireFact(JSON.stringify(actual) === JSON.stringify(expected), reason)
}

export function invoke(exe, args, { cwd, env, out, err, input, phase, binary = false } = {}) {
  const files = []
  function handle(file) {
    if (!file) return 'pipe'
    files.push(openSync(file, 'wx'))
    return files.at(-1)
  }
  try {
    const result = spawnSync(exe, args, {
      cwd, env, input, stdio: ['pipe', handle(out), handle(err)],
      maxBuffer: 64 * 1024 * 1024, windowsHide: true, shell: false,
    })
    requireFact(result.status === 0 && !result.error, (phase ?? 'tool') + ' failed (' + (result.error?.code || result.status) + ')')
    if (out) return
    return binary ? result.stdout : result.stdout.toString('utf8').trimEnd()
  } finally { for (const fd of files) closeSync(fd) }
}

export function ps(script, args = [], opts = {}) {
  return invoke('pwsh.exe', ['-NoProfile', '-NonInteractive', '-File', join(tools, script), ...args],
    { phase: script, ...opts })
}

export function freshRoot(path) {
  requireFact(process.platform === 'win32' && process.arch === 'x64', 'windows-x64-required')
  requireFact(isAbsolute(path) && !contained(repository, path), 'use-a-fresh-absolute-output-outside-checkout')
  path = resolve(path)
  checkPath(dirname(path), true)
  ps('private-root.ps1', ['-Create', path])
  checkPath(path, true)
  return path
}
