// 按 Windows Installer 的列定义建空表，再用原生记录接口写入数据。
// https://learn.microsoft.com/windows/win32/msi/column-definition-format
import { current, releases, trials, upgrade } from './family.mjs'
import { requireFact } from './material.mjs'

const quote = value => '`' + value + '`'
const schemas = {
  Property: '*Property:s72 Value:l0',
  Directory: '*Directory:s72 Directory_Parent:S72 DefaultDir:l255',
  Component: '*Component:s72 ComponentId:S38 Directory_:s72 Attributes:i2 Condition:S255 KeyPath:S72',
  Feature: '*Feature:s38 Feature_Parent:S38 Title:L64 Description:L255 Display:I2 Level:i2 Directory_:S72 Attributes:i2',
  FeatureComponents: '*Feature_:s38 *Component_:s72',
  File: '*File:s72 Component_:s72 FileName:l255 FileSize:i4 Version:S72 Language:S20 Attributes:I2 Sequence:i2',
  MsiFileHash: '*File_:s72 Options:i2 HashPart1:i4 HashPart2:i4 HashPart3:i4 HashPart4:i4',
  Registry: '*Registry:s72 Root:i2 Key:l255 Name:L255 Value:L0 Component_:s72',
  RemoveFile: '*FileKey:s72 Component_:s72 FileName:L255 DirProperty:s72 InstallMode:i2',
  Shortcut: '*Shortcut:s72 Directory_:s72 Name:l128 Component_:s72 Target:s72 Arguments:S255 Description:L255 Hotkey:I2 Icon_:S72 IconIndex:I2 ShowCmd:I2 WkDir:S72 DisplayResourceDLL:S255 DisplayResourceId:I2 DescriptionResourceDLL:S255 DescriptionResourceId:I2',
  Media: '*DiskId:i2 LastSequence:i2 DiskPrompt:L64 Cabinet:S255 VolumeLabel:S32 Source:S72',
  Upgrade: '*UpgradeCode:s38 *VersionMin:S20 *VersionMax:S20 *Language:S255 *Attributes:i4 Remove:S255 ActionProperty:s72',
  LaunchCondition: '*Condition:s255 Description:l255',
  CustomAction: '*Action:s72 Type:i2 Source:S72 Target:S255 ExtendedType:I4',
  Binary: '*Name:s72 Data:v0',
  InstallExecuteSequence: '*Action:s72 Condition:S255 Sequence:I2',
  InstallUISequence: '*Action:s72 Condition:S255 Sequence:I2',
}

function definition(name, rows) {
  const fields = schemas[name].split(' ').map(s => s.split(':'))
  const keys = fields.filter(([field]) => field.startsWith('*')).map(([field]) => quote(field.slice(1)))
  const columns = fields.map(([field,type]) => {
    const base = type.toLowerCase()
    const kind = { i2:'SHORT', i4:'LONG', v0:'OBJECT', l0:'LONGCHAR', s0:'LONGCHAR' }[base] || 'CHAR(' + type.slice(1) + ')'
    return quote(field.replace(/^\*/,'')) + ' ' + kind + (type === base ? ' NOT NULL' : '') +
      (base.startsWith('l') ? ' LOCALIZABLE' : '')
  })
  requireFact(rows.every(r => r.length === fields.length), 'invalid-row-'+name)
  return { create: 'CREATE TABLE ' + quote(name) + ' (' + columns.join(', ') + ' PRIMARY KEY ' + keys.join(', ') + ')', rows }
}

function sequence(sample) {
  // 类型 1 使用调用用户。脚本内三类操作都隐藏数据，不设置异步、忽略错误或 NoImpersonate。
  const deferred = 1 | 1024 | 8192
  const actions = [
    ['AuRecover',1,10,'AURIGARECOVER'],
    ['AuCheck',1,1250],
    ['AuPrepare',1,1420],
    ['AuRollback',deferred | 256,1501],
    ['AuEnter',deferred,1502],
    ['AuFiles',deferred,6490],
    ['AuWritten',1,6520],
    ['AuRetired',1,6650],
    ['AuCommit',deferred | 512,6680,'NOT UPGRADINGPRODUCTCODE'],
    ['AuFinish',1,6700],
  ]
  if (sample.pause) actions.push(['AuBeforeEnter',1,1450],['AuBeforeRetire',1,6530],['AuBeforeCommit',1,6660])
  const custom = actions.map(([action,type]) => [action,type,'Maintenance',action,null])
  const steps = actions.map(([action,,order,condition]) => [action,condition ?? null,order])
  if (sample.fail) {
    const early = sample.fail === 'written'
    const name = early ? 'AuFailBeforeRemoval' : 'AuFailAfterRemoval'
    custom.push([name,19,null,'Auriga isolated rollback test.',null])
    steps.push([name,null,early ? 6540 : 6670])
  }
  const standard = [
    ['FindRelatedProducts',25], ['LaunchConditions',100],
    ['CostInitialize',800], ['FileCost',900], ['CostFinalize',1000],
    ['InstallValidate',1400], ['InstallInitialize',1500],
    ['ProcessComponents',1600], ['UnpublishFeatures',1800],
    ['RemoveRegistryValues',2600], ['RemoveShortcuts',3200], ['RemoveFiles',3500], ['RemoveFolders',3600],
    ['CreateFolders',3700], ['InstallFiles',4000], ['CreateShortcuts',4500], ['WriteRegistryValues',5000],
    ['RegisterUser',6000], ['RegisterProduct',6100], ['PublishFeatures',6300], ['PublishProduct',6400],
    ['InstallExecute',6500], ['RemoveExistingProducts',6600,'NOT Installed AND AURIGAOLD'],
    ['InstallFinalize',6690],
  ]
  for (const [name,order,condition] of standard) steps.push([name,condition ?? null,order])
  return { CustomAction:custom, InstallExecuteSequence:steps, InstallUISequence:[['ExecuteAction',null,1300]] }
}

export function database({ version, trial, code, timestamp }, pair, fileInfo, cabinet, guard) {
  const product = releases[version]
  const sample = trials[trial]
  requireFact(product && sample && (version === current || trial === 'ordinary') && pair.product === current, 'version')
  const registry = 'Software\\Auriga\\Packages\\' + version
  const family = 'Auriga ' + version
  const values = {
    Property: Object.entries({
      ProductName:family, ProductCode:product.code, ProductVersion:version, ProductLanguage:'1033',
      Manufacturer:'Auriga', UpgradeCode:upgrade, INSTALLLEVEL:'1',
      MSIRESTARTMANAGERCONTROL:'DisableShutdown',
      SecureCustomProperties:'AURIGAOLD;AURIGANEWER;AURIGARECOVER',
      MsiHiddenProperties:'AuContext;AuEnter;AuRollback;AuFiles;AuCommit',
    }),
    Directory: [
      ['TARGETDIR',null,'SourceDir'],
      ['LocalAppDataFolder','TARGETDIR','.'],
      ['AuPrograms','LocalAppDataFolder','Programs'],
      ['AuRoot','AuPrograms','Auriga'],
      ['AuVersion','AuRoot',product.short+'|'+version],
      ['ProgramMenuFolder','TARGETDIR','.'],
    ],
    Feature: [['Pair',null,'Auriga',null,1,1,null,24]],
    FeatureComponents: [['Pair','NodeComponent'],['Pair','DesktopComponent']],
    Component: [
      ['NodeComponent',product.node,'AuVersion',260,null,'NodeLocation'],
      ['DesktopComponent',product.desktop,'AuVersion',260,null,'DesktopLocation'],
    ],
    Registry: [
      ['NodeLocation',1,registry,'Node','[#NodeExe]','NodeComponent'],
      ['DesktopLocation',1,registry,'Desktop','[#DesktopExe]','DesktopComponent'],
    ],
    File: [
      ['NodeExe','NodeComponent','auri.exe',pair.node.bytes,null,null,16384,1],
      ['DesktopExe','DesktopComponent','AURIDESK.EXE|auri-desktop.exe',pair.desktop.bytes,fileInfo.version,fileInfo.language,16384,2],
    ],
    MsiFileHash: [['NodeExe',0,...fileInfo.parts]],
    Media: [[1,2,null,'#auriga.cab',null,null]],
    RemoveFile: [['EmptyVersion','NodeComponent',null,'AuVersion',2],['EmptyRoot','NodeComponent',null,'AuRoot',2]],
    Shortcut: [['Workbench','ProgramMenuFolder',product.short+'|'+family,'DesktopComponent',
      '[#DesktopExe]',null,'Auriga Workbench',null,null,null,1,'AuVersion',null,null,null,null]],
    Upgrade: [
      [upgrade,null,version,null,0,null,'AURIGAOLD'],
      [upgrade,version,null,null,2,null,'AURIGANEWER'],
    ],
    LaunchCondition: [
      ['VersionNT64 AND NOT ALLUSERS','Use a 64-bit Windows system and install for the current user.'],
      ['Installed OR NOT AURIGANEWER','A newer version of Auriga is already installed.'],
      ['NOT RollbackDisabled AND NOT DISABLEROLLBACK','Windows Installer rollback must be enabled.'],
    ],
    Binary: [['Maintenance',{stream:guard}]],
    ...sequence(sample),
  }
  const tables = Object.fromEntries(Object.entries(values).map(([name,rows]) => [name,definition(name,rows)]))
  tables._Streams = { rows:[['auriga.cab',{stream:cabinet}]] }
  return {
    summary: {
      1:1252, 2:'Installation Database', 3:family, 4:'Auriga', 7:'x64;1033', 9:code,
      12:timestamp, 13:timestamp, 14:500, 15:10, 18:'Auriga packaging', 19:2,
    },
    tables,
  }
}
