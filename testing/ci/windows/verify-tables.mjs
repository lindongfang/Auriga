// 审核读回的实际表、执行顺序与 DLL 导出，不执行任何包内动作。
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { database } from './installer-tables.mjs'
import { current, releases, trials, upgrade } from './family.mjs'
import { equal, invoke, measure, requireFact } from './material.mjs'

const expectedTables = [
  'Property','Directory','Feature','FeatureComponents','Component','Registry','File','MsiFileHash','Media',
  'RemoveFile','Shortcut','Upgrade','LaunchCondition','Binary','CustomAction',
  'InstallExecuteSequence','InstallUISequence','_Streams',
].sort()
const sorted = rows => rows.map(row => JSON.stringify(row)).sort()
const equivalent = (rows, expected, label) => equal(sorted(rows),sorted(expected),label)
const records = table => table.rows.map(row =>
  Object.fromEntries(table.names.map((name,i) => [name,row[i]])))

function sequence(tables, sample) {
  const steps = records(tables.InstallExecuteSequence)
  const at = Object.fromEntries(steps.map(v => [v.Action,v.Sequence]))
  const names = [
    'AuRecover','FindRelatedProducts','LaunchConditions','CostInitialize','CostFinalize','AuCheck','InstallValidate',
    'AuPrepare','InstallInitialize','AuRollback','AuEnter','ProcessComponents','RemoveRegistryValues','RemoveShortcuts',
    'RemoveFiles','InstallFiles','CreateShortcuts','WriteRegistryValues','RegisterProduct','PublishProduct',
    'AuFiles','InstallExecute','AuWritten','RemoveExistingProducts','AuRetired','AuCommit','InstallFinalize','AuFinish',
  ]
  requireFact(names.every((name,i) => at[name] > (i ? at[names[i-1]] : 0)) &&
    new Set(Object.values(at)).size === steps.length, 'maintenance-order')
  requireFact(steps.find(v => v.Action === 'AuCommit').Condition === 'NOT UPGRADINGPRODUCTCODE', 'inner-commit')
  const actions = records(tables.CustomAction)
  const exports = []
  for (const row of actions) {
    if (row.Type === 19) continue
    const base = {AuRollback:1281,AuEnter:1025,AuFiles:1025,AuCommit:1537}[row.Action]
    requireFact(row.Source === 'Maintenance' && row.Target === row.Action && at[row.Action] &&
      row.Type === (base ? base + 8192 : 1), 'maintenance-action')
    exports.push(row.Target)
  }
  const faults = actions.filter(row => row.Type === 19)
  equal(faults.length,sample.fail ? 1 : 0,'failure-count')
  if (sample.fail) {
    const position = at[faults[0].Action]
    requireFact(sample.fail === 'written' ?
      position > at.AuWritten && position < at.RemoveExistingProducts :
      position > at.AuRetired && position < at.AuCommit, 'failure-position')
  }
  if (sample.pause && sample.fail) {
    const barrier = sample.fail === 'written' ? at.AuBeforeRetire : at.AuBeforeCommit
    requireFact(barrier < at[faults[0].Action], 'failure-before-observation')
  }
  if (sample.pause) requireFact(at.AuPrepare < at.AuBeforeEnter && at.AuBeforeEnter < at.InstallInitialize &&
    at.AuWritten < at.AuBeforeRetire && at.AuBeforeRetire < at.RemoveExistingProducts &&
    at.AuRetired < at.AuBeforeCommit && at.AuBeforeCommit < at.AuCommit, 'trial-pause')
  return exports.sort()
}

function compareSchema(actual, create) {
  const names = [], types = []
  for (const [,name,kind,width,required,localized] of create.matchAll(
    /`(\w+)` (LONGCHAR|LONG|SHORT|OBJECT|CHAR\((\d+)\))( NOT NULL)?( LOCALIZABLE)?/g)) {
    names.push(name)
    const expected = { LONG:'i4', SHORT:'i2', OBJECT:'v0' }[kind] ?? ((localized ? 'l' : 's')+(width || '0'))
    types.push(required ? expected : expected.toUpperCase())
  }
  equal(actual.names,names,'unexpected-columns')
  equal(actual.types,types,'unexpected-column-types')
}

export function verifyTables({summary,tables}, kind, pair, fileInfo) {
  const {version,trial,code} = kind
  const product = releases[version]
  const sample = trials[trial]
  const reference = database(kind,pair,fileInfo,'','')
  equal(Object.keys(tables).sort(),expectedTables,'unexpected-tables')
  equal(summary,reference.summary,'summary')
  requireFact(summary[7] === 'x64;1033' && summary[9] === code && summary[14] >= 500 &&
    summary[15] === 10 && summary[19] === 2, 'installer-context')
  const props = Object.fromEntries(tables.Property.rows)
  requireFact(!('ALLUSERS' in props) && !('MSIINSTALLPERUSER' in props) &&
    props.MSIRESTARTMANAGERCONTROL === 'DisableShutdown' && props.UpgradeCode === upgrade &&
    props.ProductVersion === version && props.ProductCode === product.code, 'scope-or-version')
  const dirs = Object.fromEntries(tables.Directory.rows.map(([id,parent,value]) => [id,{parent,value}]))
  equal([dirs.AuVersion.parent,dirs.AuRoot.parent,dirs.AuPrograms.parent],['AuRoot','AuPrograms','LocalAppDataFolder'],'local-path')
  equal([dirs.AuPrograms.value, dirs.AuRoot.value, dirs.AuVersion.value.split('|')[1]],['Programs','Auriga',version],'version-path')
  const registry = records(tables.Registry)
  requireFact(registry.every(r => r.Root === 1 && r.Key === 'Software\\Auriga\\Packages\\'+version) &&
    records(tables.Component).every(c => c.Attributes === 260 && c.Directory_ === 'AuVersion' &&
      registry.some(r => r.Registry === c.KeyPath && r.Component_ === c.Component)), 'user-component')
  requireFact(records(tables.RemoveFile).every(r => r.FileName === null && r.InstallMode === 2 &&
    ['AuVersion','AuRoot'].includes(r.DirProperty)), 'unsafe-cleanup')
  const [link] = records(tables.Shortcut)
  requireFact(link.Name.endsWith('|Auriga '+version) && link.Directory_ === 'ProgramMenuFolder' &&
    link.Target === '[#DesktopExe]' && link.Arguments === null && link.WkDir === 'AuVersion','workbench-link')
  equal(tables.Media.rows,[[1,2,null,'#auriga.cab',null,null]],'media')
  equivalent(tables.Upgrade.rows,[[upgrade,null,version,null,0,null,'AURIGAOLD'],
    [upgrade,version,null,null,2,null,'AURIGANEWER']],'upgrade-bounds')
  equal(tables.Binary.rows,[['Maintenance','guard.dll']],'binary')
  equivalent(tables._Streams.rows,[
    ['auriga.cab','payload.cab'],['Binary.Maintenance','binary-stream.dll'],['\u0005SummaryInformation','summary'],
  ],'streams')
  const symbols = sequence(tables,sample)
  for (const [name,expected] of Object.entries(reference.tables)) {
    if (name === '_Streams') continue
    compareSchema(tables[name],expected.create)
    if (name !== 'Binary') equivalent(tables[name].rows,expected.rows,'table-'+name)
  }
  return symbols
}

export function checkExports(folder, symbols, kind, chain) {
  const dll = join(folder,'guard.dll')
  equal(measure(join(folder,'binary-stream.dll')),measure(dll),'inconsistent-streams')
  const report = invoke(chain.dumpbin,['/nologo','/exports',dll],{phase:'exports'})
  const names = [...report.matchAll(/^\s*\d+\s+[0-9a-f]+\s+[0-9a-f]{8}\s+(\S+)/gim)].map(m => m[1]).sort()
  equal(names,symbols,'wrong-exports')
  const bytes = readFileSync(dll)
  if (kind.trial === 'ordinary') {
    for (const term of ['PackageTrials','BeforeCleanup','AuBeforeEnter','AuFailBeforeRemoval','AuFailAfterRemoval']) {
      requireFact(!bytes.includes(Buffer.from(term,'utf16le')) && !bytes.includes(Buffer.from(term)), 'trial-in-ordinary')
    }
  } else requireFact(kind.version === current,'old-trial')
}
