// 独立工程对照仅运行从当前源码另行编译的检查程序，不加载 MSI 或嵌入的 DLL。
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { compile, header, libraries } from './build-guard.mjs'
import { invoke, measure, requireFact } from './material.mjs'

export function guardChecks(dir, chain, kind, pair) {
  requireFact(kind.trial === 'ordinary','use-normal-package')
  mkdirSync(dir)
  writeFileSync(join(dir,'config.h'),header(kind,pair),{flag:'wx'})
  compile(chain,dir,['guard-check.c'],['/Fe:guard-check.exe','/link',...libraries])
  const exe = join(dir,'guard-check.exe')
  const id = measure(exe)
  const facts = invoke(exe,[],{ cwd:dir, phase:'guard-check', err:join(dir,'check.err') })
  requireFact(facts.trim() === 'private hive, marker ownership, user routing, occupancy, 11 modeled transactions and 10 journal fault cases passed','missing-guard-proof')
  return { ...id, facts }
}
