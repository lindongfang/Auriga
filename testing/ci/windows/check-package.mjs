// 核验从上一次构建单独保存的 SHA-256 开始。输入、MSI 和反例只读，不执行其程序。
import { mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { current, releases, upgrade, versions } from './family.mjs'
import { equal, json, measure, ps, requireFact, store } from './material.mjs'
import { inspectImage, toolchain } from './image-checks.mjs'
import { verifyPair } from './verify-pair.mjs'
import { header, guardSources, libraries } from './build-guard.mjs'
import { unpack } from './cabinet.mjs'
import { checkExports, verifyTables } from './verify-tables.mjs'
import { installerFileInfo, names } from './make-package.mjs'
import { walk } from './source.mjs'
import { negativeInputs } from './package-controls.mjs'
import { marker, requireWorkbench } from './workbench.mjs'

function verifyEntrypoints(root) {
  const src = name => readFileSync(join(root,'source',name),'utf8')
  requireFact(src('crates/platform/src/installation.rs').includes('.auriga-msi-'+upgrade.slice(1,-1)), 'wrong-family')
  for (const name of ['crates/node/src/bin/auri.rs','clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs']) {
    requireFact(src(name).includes('auriga_platform::installation::guard_current_image()'), 'missing-entry-guard')
  }
  requireFact(src('clients/apps/desktop/src-tauri/build.rs').includes('tauri_build::try_build'), 'desktop-builder')
}

function verifyGuard(root, kind, pair, chain, expected, extracted) {
  const base = join(root,'guards',names(kind).name)
  equal(readFileSync(join(base,'config.h'),'utf8'),header(kind,pair),'wrong-package-header')
  equal(measure(join(base,'config.h')),expected.config,'guard-config')
  const files = guardSources(kind.trial !== 'ordinary')
  const sources = [...files,'guard.h'].map(name => ({ name,...measure(join(root,'source','testing/ci/windows',name)) }))
  equal(sources, expected.sources,'guard-sources')
  const args = expected.args
  const positions = args.indexOf('/I.')+1
  requireFact(positions && args.includes('/MT') && !args.some(a => /^\/MD/i.test(a)) &&
    args.includes('/LD') && args.includes('/WX') && chain.sdk === expected.sdk && chain.msvc === expected.msvc,
  'guard-settings')
  // 构建记录可能在另一份检出上复核，不依赖原工作树盘符。
  equal(args.slice(positions,positions+files.length).map(a => a.split(/[\\/]/).at(-1)),files,'guard-files')
  equal(args.slice(positions+files.length),['/LD','/Fe:guard.dll','/link',...libraries],'guard-link')
  const built = measure(join(base,'guard.dll'))
  equal(built,{bytes:expected.bytes,sha256:expected.sha256},'guard-replaced')
  equal(measure(join(extracted,'guard.dll')),built,'embedded-guard')
  const image = inspectImage(join(extracted,'guard.dll'),'guard',chain)
  for (const [key,value] of Object.entries(image)) equal(expected[key],value,'guard-image')
}

// 在读出的表副本上单独改变一个字段，确认静态检查确实命中原因。
function tableControls(db, kind, pair, info) {
  const controls = [
    ['scope-or-version',t => t.Property.rows.push(['ALLUSERS','1'])],
    ['unsafe-cleanup',t => { t.RemoveFile.rows[0][2] = '*.*' }],
    ['maintenance-order',t => { t.InstallExecuteSequence.rows.find(r => r[0] === 'AuEnter')[2] = 4100 }],
    ['maintenance-action',t => { t.CustomAction.rows.find(r => r[0] === 'AuEnter')[1] |= 2048 }],
    ['inner-commit',t => { t.InstallExecuteSequence.rows.find(r => r[0] === 'AuCommit')[1] = null }],
    ['failure-count',t => t.CustomAction.rows.push(['DebugOnly',19,null,'unexpected',null])],
    ['workbench-link',t => { t.Shortcut.rows[0][4] = '[#NodeExe]' }],
    ['upgrade-bounds',t => { t.Upgrade.rows[0][4] = 512 }],
    ['unexpected-tables',t => { t.ServiceInstall = {} }],
  ]
  return controls.map(([reason,change]) => {
    const copy = structuredClone(db)
    change(copy.tables)
    try { verifyTables(copy,kind,pair,info) }
    catch (error) {
      equal(error.message, reason, 'unexpected-control-'+reason)
      return reason
    }
    throw new Error('accepted-'+reason)
  })
}

export function checkPackages(root, work, anchor, development, { staging = false, vueCandidate = false } = {}) {
  const packages = staging ? join(root,'unverified') : root
  const index = join(root,'assembly.json')
  equal(measure(index).sha256,anchor,'assembly-anchor')
  const assembly = json(index)
  requireFact(assembly.format === 1 && assembly.development === development &&
    typeof assembly.samples === 'boolean', 'wrong-build-mode')
  requireWorkbench(assembly,vueCandidate)
  const chain = toolchain()
  const pair = verifyPair(root,chain,assembly.pair,development,vueCandidate)
  equal(pair.commit,assembly.commit,'source-commit')
  verifyEntrypoints(root)
  const info = installerFileInfo(root,pair)
  const all = versions(assembly.samples)
  equal(assembly.receipts.length,all.length,'package-count')
  const codes = new Set()
  const facts = { anchor, development, ...marker(vueCandidate), commit:pair.commit, pair:assembly.pair, checked:[] }
  for (const [i,variant] of all.entries()) {
    const receipt = assembly.receipts[i]
    const { version, trial, code, timestamp } = receipt
    const kind = { version,trial,code,timestamp }
    equal({version,trial},variant,'wrong-variant')
    requireFact(/^\{[0-9A-F]{8}(?:-[0-9A-F]{4}){3}-[0-9A-F]{12}\}$/.test(code) &&
      !codes.has(code) && /^\d{18}$/.test(timestamp), 'wrong-package-code-or-time')
    codes.add(code)
    const {name,manifest,file} = names(kind)
    const sidecar = join(packages,manifest)
    const msi = join(packages,file)
    equal(measure(sidecar),receipt.manifest,'manifest-replaced')
    equal(json(sidecar),{
      kind,file,development,...marker(vueCandidate),commit:pair.commit,pair:assembly.pair,product:pair.product,upgrade,release:releases[version],
      media:assembly.media,msi:measure(msi),payload:{node:pair.node.sha256,desktop:pair.desktop.sha256,guard:receipt.guard.sha256},
    },'manifest-mismatch')
    console.log('Reading '+name)
    const dest = join(work,name)
    mkdirSync(dest)
    ps('msi-database.ps1',['Read',msi,dest],{err:join(dest,'read.err')})
    const db = json(join(dest,'tables.json'))
    const symbols = verifyTables(db,kind,pair,info)
    verifyGuard(root,kind,pair,chain,receipt.guard,dest)
    checkExports(dest,symbols,kind,chain)
    const extracted = unpack(dest,pair,assembly.media,chain)
    for (const [entry,role] of [['NodeExe','node'],['DesktopExe','desktop']]) {
      const file = join(extracted,entry)
      const image = inspectImage(file,role,chain)
      equal(image.sha256,pair[role].sha256,'unpacked-image')
    }
    if (version === current && trial === 'ordinary') {
      facts.tables = tableControls(db,kind,pair,info)
      facts.inputs = negativeInputs(root,join(work,'controls'),pair,join(dest,'guard.dll'),chain)
    }
    facts.checked.push({kind,sha256:measure(msi).sha256,guard:receipt.guard.sha256,symbols,tables:Object.keys(db.tables).length})
  }
  for (const folder of assembly.samples ? ['dist','lab'] : ['dist']) {
    const contents = all.map(names).flatMap(v => [v.file,v.manifest])
      .filter(f => f.startsWith(folder+'/')).map(f => f.split('/')[1]).sort()
    equal(walk(join(packages,folder)),contents,'extra-package-files')
  }
  store(join(work,'checked.json'),facts)
  return facts
}
