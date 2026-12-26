// 只读 PE 文件头和工具输出。禁止在核验或反例分支加载待核 DLL、运行待核程序。
// https://learn.microsoft.com/windows/win32/debug/pe-format
import { readFileSync } from 'node:fs'
import { dirname } from 'node:path'
import { equal, invoke, measure, ps, requireFact } from './material.mjs'

export const toolchain = () => JSON.parse(ps('toolchain.ps1'))
const systemLibraries = new Set([
  'advapi32','bcrypt','bcryptprimitives','combase','comctl32','crypt32','dwmapi','gdi32','imm32',
  'iphlpapi','kernel32','msimg32','ncrypt','ntdll','ole32','oleaut32','shell32','shlwapi','user32',
  'ws2_32','ucrtbase','msvcrt','msi','rstrtmgr','rpcrt4','version','userenv','secur32','psapi',
].map(name => name + '.dll'))

function libraries(table) {
  const dlls = [...table.matchAll(/^\s+([\w.+-]+\.dll)\s*$/gim)].map(m => m[1].toLowerCase())
  requireFact(dlls.length && dlls.includes('kernel32.dll'), 'unreadable-imports')
  return [...new Set(dlls)].sort()
}

export function inspectImage(file, role, chain) {
  const measured = measure(file)
  const bytes = readFileSync(file)
  const pe = bytes.length > 64 ? bytes.readUInt32LE(0x3c) : 0
  requireFact(bytes.toString('ascii',0,2) === 'MZ' && pe >= 64 && pe + 264 <= bytes.length &&
    bytes.readUInt32LE(pe) === 0x4550, 'bad-pe')
  requireFact(bytes.readUInt16LE(pe+4) === 0x8664 && bytes.readUInt16LE(pe+24) === 0x20b, 'not-x64')
  const dll = !!(bytes.readUInt16LE(pe+22) & 0x2000)
  requireFact(dll === (role === 'guard'), 'wrong-image-kind')
  const subsystem = bytes.readUInt16LE(pe+24+68)
  if (!dll) requireFact(subsystem === (role === 'desktop' ? 2 : 3), 'wrong-subsystem')
  requireFact(bytes.readUInt32LE(pe+24+120) && bytes.readUInt32LE(pe+24+124), 'unreadable-imports')
  const dump = what => invoke(chain.dumpbin, ['/nologo','/' + what, file], {
    cwd: dirname(file), phase: 'dumpbin-' + what, env: { ...process.env, VSLANG: '1033' },
  })
  requireFact(/\b8664\s+[^\r\n]*\(x64\)/i.test(dump('headers')), 'unreadable-headers')
  const imports = libraries(dump('imports'))
  equal(libraries(dump('dependents')), imports, 'inconsistent-imports')
  for (const name of imports) {
    if (/^(?:(?:vcruntime|msvcp|msvcr|vcomp|concrt|vcamp|vccorlib|mfc|mfcm)\d|ucrtbased\.|msvcrtd\.)/i.test(name))
      throw new Error('development-runtime-' + name)
    requireFact(systemLibraries.has(name) || /^api-ms-win-(?:core|crt)-[a-z0-9-]+\.dll$/.test(name), 'unapproved-import')
  }
  return { ...measured, role, machine: 'x64', subsystem, imports }
}
