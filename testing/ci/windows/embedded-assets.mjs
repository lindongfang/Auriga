// 仅回读 Windows x64 目标的静态资源表，不加载或执行待核程序。
import { readFileSync } from 'node:fs'
import { dirname, extname, join, relative } from 'node:path'
import { checkPath, digest, equal, requireFact } from './material.mjs'

function imageData(file) {
  checkPath(file)
  const image = readFileSync(file)
  const pe = image.length > 64 ? image.readUInt32LE(60) : 0
  requireFact(image.toString('ascii',0,2) === 'MZ' && pe >= 64 && pe+264 <= image.length &&
    image.readUInt32LE(pe) === 0x4550 && image.readUInt16LE(pe+4) === 0x8664 &&
    image.readUInt16LE(pe+24) === 0x20b, 'wrong-desktop-image')
  const count = image.readUInt16LE(pe+6)
  const start = pe+24+image.readUInt16LE(pe+20)
  requireFact(count > 0 && count <= 96 && start+count*40 <= image.length,'bad-section-count')
  const sections = Array.from({length:count},(_,i) => start+i*40)
    .filter(entry => image.toString('ascii',entry,entry+8) === '.rdata\0\0')
  requireFact(sections.length === 1,'missing-desktop-data')
  const entry = sections[0]
  const offset = image.readUInt32LE(entry+20)
  const size = image.readUInt32LE(entry+16)
  requireFact(size > 0 && offset+size <= image.length,'section-out-of-range')
  const base = image.readBigUInt64LE(pe+48)+BigInt(image.readUInt32LE(entry+12))
  return { bytes:image.subarray(offset,offset+size), base }
}

// tauri-codegen 2.8.0 的 CSP 处理会解析并重新序列化当前唯一的静态 HTML。
// 仅按本页实际用到的标签处理空白与布尔属性，页面结构变化时需要重新核实。
function serializedPage(input) {
  const html = new TextDecoder('utf-8',{fatal:true}).decode(input).replace(/\r\n?/g,'\n')
  return Buffer.from(html.replace(/^<!doctype html>\s*(<html\b[^>]*>)\s*<head>/i,'<!DOCTYPE html>$1<head>')
    .replace(/ crossorigin(?=[\s>])/g,' crossorigin=""')
    .replace(/<\/body>(\s*)<\/html>(\s*)$/,'$1$2</body></html>'))
}

// 当前 x64 静态表的每行是名称和内容两个切片。检查地址、长度和真实内容，
// 避免只在程序中搜字符串而接受同名错配、游离副本或仅改动了一条映射的制品。
function assetRow({bytes,base}, name, data) {
  const key = Buffer.from('/'+name)
  const slice = Buffer.alloc(16)
  slice.writeBigUInt64LE(BigInt(key.length),8)
  const rows = []
  for (let pos = bytes.indexOf(key); pos >= 0; pos = bytes.indexOf(key,pos+1)) {
    slice.writeBigUInt64LE(base+BigInt(pos))
    for (let row = bytes.indexOf(slice); row >= 0; row = bytes.indexOf(slice,row+1)) {
      if (row+32 > bytes.length || bytes.readBigUInt64LE(row+24) !== BigInt(data.length)) continue
      const offset = Number(bytes.readBigUInt64LE(row+16)-base)
      if (offset >= 0 && offset+data.length <= bytes.length &&
          bytes.subarray(offset,offset+data.length).equals(data)) rows.push(row)
    }
  }
  requireFact(rows.length === 1,'wrong-embedded-bytes')
  return rows[0]
}

// 还要核对两端，以免把长表中连续命中的一段误作全部嵌入资源。
function hasAssetRow({bytes,base},row) {
  if (row < 0 || row+32 > bytes.length) return false
  const key = Number(bytes.readBigUInt64LE(row)-base)
  const keySize = Number(bytes.readBigUInt64LE(row+8))
  const data = Number(bytes.readBigUInt64LE(row+16)-base)
  const size = Number(bytes.readBigUInt64LE(row+24))
  return key >= 0 && keySize > 1 && key+keySize <= bytes.length && bytes[key] === 0x2f &&
    (size === 0 || (data >= 0 && data+size <= bytes.length))
}

export function verifyEmbeddedBytes(executable,root,web,cache) {
  // 当前桌面未启用 Tauri 压缩。以实际字节和后缀匹配缓存，不依赖缓存文件名的哈希算法。
  const formats = new Set()
  const directories = new Set()
  for (const file of cache) {
    const path = relative(dirname(executable),file).replaceAll('\\','/')
    requireFact(/^build\/auriga-desktop-[0-9a-f]+\/out\/tauri-codegen-assets\/[0-9a-f]{64}(?:\.[\w-]+)?$/.test(path),
      'wrong-embedded-cache-root')
    directories.add(dirname(file))
    checkPath(file)
    formats.add(digest(readFileSync(file))+extname(file))
  }
  requireFact(directories.size === 1 && formats.size === cache.length, 'wrong-embedded-cache')
  const image = imageData(executable)
  const rows = []
  const expected = new Set()
  const embedded = web.map(({name,bytes,sha256}) => {
    const file = join(root,name)
    checkPath(file)
    const raw = readFileSync(file)
    equal({bytes:raw.length,sha256:digest(raw)},{bytes,sha256},'changed-embedded-source')
    const data = name.endsWith('.html') ? serializedPage(raw) : raw
    const hash = digest(data)
    expected.add(hash+extname(name))
    rows.push(assetRow(image,name,data))
    return {name,bytes:data.length,sha256:hash}
  })
  equal([...formats].sort(),[...expected].sort(),'wrong-embedded-cache')
  rows.sort((a,b) => a-b)
  requireFact(rows.length && rows.every((row,i) => row === rows[0]+i*32),'wrong-embedded-table')
  requireFact(!hasAssetRow(image,rows[0]-32) && !hasAssetRow(image,rows.at(-1)+32),'extra-embedded-asset')
  return embedded
}
