// 反例只生成在独占目录。使用正式的来源、导入及内容检查，从不执行反例。
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { invoke, json, requireFact, store } from './material.mjs'
import { inspectImage } from './image-checks.mjs'
import { requireImage, requireOrdinary, requireSource } from './verify-pair.mjs'

function runtimeSample(root, chain, role, debug) {
  const dir = join(root,role + (debug ? '-debug' : '-redist'))
  mkdirSync(dir)
  const source = '#include <stdio.h>\nint main(void) { return puts("not for execution"); }\n'
  writeFileSync(join(dir,'control.c'),source,{flag:'wx'})
  const file = role === 'guard' ? 'rejected.dll' : 'rejected.exe'
  const subsystem = role === 'desktop' ? ['/SUBSYSTEM:WINDOWS','/ENTRY:mainCRTStartup'] : []
  invoke(chain.cl, ['/nologo',debug ? '/MDd' : '/MD','/TC','control.c','/Fe:'+file,
    ...(role === 'guard' ? ['/LD'] : []),'/link',...subsystem], {
    cwd:dir,phase:'compile-negative',out:join(dir,'compile.out'),err:join(dir,'compile.err'),
    env:{
      Path:dirname(chain.cl)+';'+process.env.SystemRoot+'\\System32', SystemRoot:process.env.SystemRoot,
      TEMP:dir, TMP:dir, INCLUDE:chain.include.join(';'), LIB:chain.lib.join(';'),
    },
  })
  return join(dir,file)
}

export function negativeInputs(root, work, pair, guard, chain) {
  const results = []
  function reject(id, reason, test) {
    try { test() }
    catch (error) {
      const kind = error.code ?? error.message
      requireFact(typeof reason === 'string' ? kind === reason : reason.test(kind), id+'-unexpected-'+kind)
      results.push({ id, rejected:kind })
      return
    }
    throw new Error('negative-control-accepted-'+id)
  }
  mkdirSync(work)
  const source = json(join(root,'source.json'))
  const other = (pair.commit.startsWith('0') ? '1' : '0') + pair.commit.slice(1)
  reject('different-commit','source-mode',() => requireSource({...pair,commit:other},source,pair.development))
  reject('target','source-mode',() => requireSource({...pair,target:'aarch64-pc-windows-msvc'},source,pair.development))
  if (pair.control.dynamicRuntime) reject('default-node',/^development-runtime-vcruntime\d+[_\d]*\.dll$/,
    () => inspectImage(join(root,pair.control.file),'node',chain))
  for (const role of ['node','desktop','guard']) {
    const image = role === 'guard' ? guard : join(root,pair[role].file)
    const original = readFileSync(image)
    const pe = original.readUInt32LE(60)
    if (role !== 'guard') {
      const checked = file => requireImage(file,role,pair[role],chain)
      reject('missing-'+role,'ENOENT',() => checked(join(work,'absent-'+role)))
      const artifact = readFileSync(join(root,'logs',role+'.jsonl'),'utf8').split(/\r?\n/)
        .filter(line => line.startsWith('{')).map(line => JSON.parse(line)).find(row => row.executable)
      requireFact(artifact?.profile && !artifact.profile.test,'negative-base')
      reject('test-'+role,'test-or-embedded',() => requireOrdinary([{...artifact,profile:{...artifact.profile,test:true}}]))
      for (const flag of ['in-process','test-support']) {
        reject(flag+'-'+role,'test-or-embedded',() => requireOrdinary([{...artifact,features:[...artifact.features,flag]}]))
      }
      const tampered = join(work,role+'-altered.exe')
      const copy = Buffer.from(original)
      copy[copy.length-1] ^= 1
      writeFileSync(tampered,copy,{flag:'wx'})
      reject('changed-'+role,'wrong-payload',() => checked(tampered))
      reject('replaced-'+role,'wrong-subsystem',() => checked(join(root,pair[role === 'node' ? 'desktop' : 'node'].file)))
    }
    for (const [reason,change] of [
      ['not-x64', b => b.writeUInt16LE(0xaa64,pe+4)],
      ['unreadable-imports', b => b.writeUInt32LE(0,pe+24+120)],
    ]) {
      const bad = Buffer.from(original)
      change(bad)
      const name = join(work,role+'-'+reason+'.bin')
      writeFileSync(name,bad,{flag:'wx'})
      reject(reason+'-'+role,reason,() => inspectImage(name,role,chain))
    }
    for (const debug of [false,true]) {
      const path = runtimeSample(work,chain,role,debug)
      const wanted = debug ? /^development-runtime-(vcruntime\d+(_\d+)?d|ucrtbased)\.dll$/ :
        /^development-runtime-vcruntime\d+(_\d+)?\.dll$/
      reject((debug ? 'debug-' : 'runtime-') +role,wanted,() => inspectImage(path,role,chain))
    }
  }
  store(join(work,'rejections.json'),results)
  return results
}
