// 只用当前版本的本机 SDK 和 MSVC。按包编入产品族、版本、包标识和两件可信产物摘要。
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { current, previous, releases, trials, upgrade } from './family.mjs'
import { invoke, measure, requireFact, tools } from './material.mjs'
import { inspectImage } from './image-checks.mjs'

const guardFiles = ['guard.c','guard-layout.c','guard-session.c','guard-owner.c','guard-record.c']
const hashList = hash => {
  requireFact(/^[0-9a-f]{64}$/.test(hash),'digest-format')
  return '{ '+hash.match(/../g).map(byte => '0x'+byte).join(', ')+' }'
}
function release(version) {
  const v = releases[version]
  return [version, v.code, v.node, v.desktop].map(value => 'L"'+value+'"').join(', ')
}

export function header({ version, trial, code }, pair) {
  const mode = trials[trial]
  requireFact(mode && releases[version] && /^\{[0-9A-F-]{36}\}$/.test(code), 'unknown-package')
  return [
    '#pragma once',
    '#define AU_FAMILY L"'+upgrade+'"',
    '#define AU_FAMILY_BARE L"'+upgrade.slice(1,-1)+'"',
    '#define AU_VERSION '+(version === current ? 'AU_NEW' : 'AU_OLD'),
    '#define AU_PREVIOUS { '+release(previous)+' }',
    '#define AU_CURRENT { '+release(current)+' }',
    '#define AU_PACKAGE L"'+code+'"',
    '#define AU_NODE_HASH '+hashList(pair.node.sha256),
    '#define AU_DESKTOP_HASH '+hashList(pair.desktop.sha256),
    ...trial === 'ordinary' ? [] : ['#define AU_SAMPLE 1'],
    ...Object.keys(mode).map(name => '#define AU_'+name.toUpperCase()+' 1'),
  ].join('\n')+'\n'
}

export function compile(chain, directory, files, commands, options = {}) {
  const env = {
    Path:dirname(chain.cl)+';'+process.env.SystemRoot+'\\System32', SystemRoot:process.env.SystemRoot,
    TEMP:directory, TMP:directory, VSLANG:'1033', INCLUDE:chain.include.join(';'), LIB:chain.lib.join(';'),
  }
  const args = [
    '/nologo','/TC','/std:c17','/utf-8','/DUNICODE','/D_UNICODE','/D_WIN32_WINNT=0x0A00',
    '/O2','/GS','/guard:cf','/MT','/W4','/WX','/I.',...files.map(name => join(options.sources ?? tools,name)),...commands,
  ]
  invoke(chain.cl, args, { cwd:directory, env, phase:'msvc-guard',
    out:join(directory,(options.label || 'compile')+'.out'),
    err:join(directory,(options.label || 'compile')+'.err') })
  return args
}

export function guardSources(sample) {
  return sample ? [...guardFiles,'guard-trial.c'] : [...guardFiles]
}

export const libraries = [
  'advapi32.lib','bcrypt.lib','msi.lib','ole32.lib','shell32.lib','uuid.lib','rstrtmgr.lib',
  '/DYNAMICBASE','/NXCOMPAT','/guard:cf','/INCREMENTAL:NO','/WX',
]

export function buildGuard(dir, chain, kind, pair, source = tools) {
  mkdirSync(dir)
  const config = join(dir,'config.h')
  writeFileSync(config,header(kind,pair),{flag:'wx'})
  const files = guardSources(kind.trial !== 'ordinary')
  const args = compile(chain,dir,files,['/LD','/Fe:guard.dll','/link',...libraries],{sources:source})
  const image = inspectImage(join(dir,'guard.dll'),'guard',chain)
  const sources = [...files,'guard.h'].map(name => ({name,...measure(join(source,name))}))
  return { ...image, config:measure(config), sources, args, msvc:chain.msvc, sdk:chain.sdk }
}
