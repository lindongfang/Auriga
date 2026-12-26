import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { equal, invoke, measure, requireFact } from './material.mjs'
import { walk } from './source.mjs'

const order = [['NodeExe','node'],['DesktopExe','desktop']]

// 只接受本流程的一卷、无扩展头 CAB。先核实固定文件标识，再向空目录展开。
// https://learn.microsoft.com/previous-versions/bb417343(v=msdn.10)
function checkNames(file, pair) {
  const data = readFileSync(file)
  requireFact(data.length >= 44 && data.toString('latin1',0,4) === 'MSCF' &&
    data.readUInt32LE(8) === data.length && data.readUInt16LE(28) === order.length &&
    data.readUInt16LE(30) === 0 && data.readUInt16LE(34) === 0, 'cabinet-header')
  let offset = data.readUInt32LE(16)
  for (const [name,role] of order) {
    requireFact(offset >= 44 && offset+16+name.length < data.length &&
      data.readUInt32LE(offset) === pair[role].bytes &&
      data.toString('latin1',offset+16,offset+17+name.length) === name+'\0', 'cabinet-files')
    offset += 17 + name.length
  }
}

function compare(copy, item) {
  equal(measure(copy), {bytes:item.bytes,sha256:item.sha256}, 'cabinet-content')
}

export function pack(root, pair, chain) {
  const media = join(root, 'media')
  mkdirSync(media)
  for (const [name,role] of order) {
    const path = join(media,name)
    copyFileSync(join(root,pair[role].file),path)
    compare(path,pair[role])
  }
  const lines = [
    '.OPTION EXPLICIT','.Set CabinetNameTemplate=auriga.cab','.Set DiskDirectoryTemplate=.',
    '.Set MaxDiskSize=0','.Set Cabinet=ON','.Set Compress=ON','.Set CompressionType=MSZIP',
    ...order.map(([name]) => name),
  ]
  writeFileSync(join(media,'pair.ddf'),lines.join('\r\n') + '\r\n', {encoding:'ascii',flag:'wx'})
  invoke(chain.makecab,['/F','pair.ddf'],{ cwd:media,phase:'cabinet',out:join(media,'create.log') })
  const file = join(media,'auriga.cab')
  checkNames(file,pair)
  return measure(file)
}

export function unpack(folder, pair, expected, chain) {
  const file = join(folder,'payload.cab')
  equal(measure(file),expected,'cabinet-anchor')
  checkNames(file,pair)
  const dest = join(folder,'unpacked')
  mkdirSync(dest)
  invoke(chain.expand,[file,'-F:*',dest],{ cwd:folder,phase:'expand' })
  equal(walk(dest),order.map(([name]) => name).sort(),'unexpected-cabinet-output')
  for (const [name,role] of order) compare(join(dest,name),pair[role])
  return dest
}
