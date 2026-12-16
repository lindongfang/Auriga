// 一个干净提交的一次构建，生成一份正常 MSI。旧版与故障试验只写入单独目录。
import { randomUUID } from 'node:crypto'
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { current, releases, upgrade, versions } from './family.mjs'
import { equal, measure, ps, requireFact, store } from './material.mjs'
import { toolchain } from './image-checks.mjs'
import { verifyPair } from './verify-pair.mjs'
import { marker } from './workbench.mjs'
import { buildGuard } from './build-guard.mjs'
import { pack } from './cabinet.mjs'
import { database } from './installer-tables.mjs'

export function names({version,trial}) {
  const live = trial === 'ordinary' && version === current
  const folder = live ? 'dist' : 'lab'
  const name = 'Auriga-'+version+'-x64'+(trial === 'ordinary' ? '' : '-'+trial)
  return { name, file:folder+'/'+name+'.msi', manifest:folder+'/'+name+'.json' }
}

export function installerFileInfo(root, pair) {
  const facts = JSON.parse(ps('installer-file.ps1',[join(root,pair.node.file),join(root,pair.desktop.file)]))
  equal(facts.version,pair.product+'.0','desktop-resource-version')
  requireFact(facts.parts.length === 4 && facts.parts.every(Number.isInteger),'installer-hash')
  return facts
}

function identity(variant) {
  return {
    ...variant, code:'{'+randomUUID().toUpperCase()+'}',
    timestamp:(BigInt(Date.now())*10000n+116444736000000000n).toString(),
  }
}

export function assemble(root, anchor, {samples,development,vueCandidate}) {
  const chain = toolchain()
  const pair = verifyPair(root,chain,anchor,development,vueCandidate)
  const fileInfo = installerFileInfo(root,pair)
  const media = pack(root,pair,chain)
  const cabinet = join(root,'media','auriga.cab')
  // 未完成回读、反例和独立标识对照的文件只留在私有暂存区。
  const pending = join(root,'unverified')
  mkdirSync(pending)
  const receipts = []
  for (const folder of ['dist',...(samples ? ['lab'] : [])]) mkdirSync(join(pending,folder))
  mkdirSync(join(root,'guards'))
  for (const variant of versions(samples)) {
    const kind = identity(variant)
    const {name,file,manifest} = names(kind)
    console.log('Assembling '+name)
    const dir = join(root,'guards',name)
    const guard = buildGuard(dir,chain,kind,pair,join(root,'source','testing','ci','windows'))
    const ddl = join(dir,'database.json')
    store(ddl,database(kind,pair,fileInfo,cabinet,join(dir,'guard.dll')))
    equal(measure(cabinet),media,'media-replaced')
    ps('msi-database.ps1',['Create',join(pending,file),ddl],{err:join(dir,'database.err')})
    const detail = {
      kind, file, development, ...marker(vueCandidate), commit:pair.commit, pair:anchor, product:pair.product, upgrade,
      release:releases[kind.version], media, msi:measure(join(pending,file)),
      payload:{node:pair.node.sha256,desktop:pair.desktop.sha256,guard:guard.sha256},
    }
    store(join(pending,manifest), detail)
    receipts.push({ ...kind, manifest:measure(join(pending,manifest)), guard })
  }
  const index = {format:1,pair:anchor,development,...marker(vueCandidate),samples,commit:pair.commit,media,receipts}
  store(join(root,'assembly.json'),index)
  return measure(join(root,'assembly.json')).sha256
}
