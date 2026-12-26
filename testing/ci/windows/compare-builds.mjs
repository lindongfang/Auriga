// 在两个独立核验都完成后比较来源与实际产物。保留全部原始摘要，不归一化程序。
import { join } from 'node:path'
import { readFileSync } from 'node:fs'
import { equal, digest, json, measure, requireFact, store } from './material.mjs'

function binary(root, record) {
  const file = join(root, record.file)
  const bytes = readFileSync(file)
  equal(digest(bytes),record.sha256,'changed-comparison-input')
  const pe = bytes.readUInt32LE(0x3c)
  const sections = []
  const count = bytes.readUInt16LE(pe+6)
  const start = pe+24+bytes.readUInt16LE(pe+20)
  requireFact(count > 0 && count <= 96 && start+count*40 <= bytes.length,'bad-section-count')
  for (let n = 0; n < count; n++) {
    const entry = start + n*40
    const size = bytes.readUInt32LE(entry+16)
    const offset = bytes.readUInt32LE(entry+20)
    requireFact(offset+size <= bytes.length,'section-out-of-range')
    sections.push({ index:n, size, sha256:digest(bytes.subarray(offset,offset+size)) })
  }
  return { sha256:record.sha256, bytes:record.bytes, timeDateStamp:bytes.readUInt32LE(pe+8), sections }
}

export function compareBuilds(work, inputs) {
  const [a,b] = inputs.map(({root,proof}) => {
    equal(measure(join(root,'assembly.json')).sha256,proof.anchor,'changed-assembly')
    const path = join(root,'pair.json')
    equal(measure(path).sha256,proof.pair,'changed-pair')
    const pair = json(path)
    const {commit,development,workbench,source,product,target,versions,locks,web,webBuild} = pair
    const stages = {}
    for (const role of ['control','node','desktop']) {
      const {file,features,rustFlags,args,flags,imports,frontendDist,embedded} = pair[role]
      stages[role] = {file,features,rustFlags,args,flags,imports,frontendDist,embedded}
    }
    return {
      inputs:{commit,development,workbench,source,product,target,versions,locks,web,webBuild,stages},
      anchor:proof.anchor, pair:proof.pair, packages:proof.checked,
      node:binary(root,pair.node), desktop:binary(root,pair.desktop),
    }
  })
  equal(a.inputs,b.inputs,'different-build-inputs')
  const codes = new Set(a.packages.map(p => p.kind.code))
  requireFact(a.anchor !== b.anchor && b.packages.every(p => !codes.has(p.kind.code)), 'reused-assembly')
  const variants = p => p.packages.map(({kind,symbols,tables}) => [kind.version,kind.trial,symbols,tables])
  equal(variants(a),variants(b),'different-package-sets')
  const hashesEqual = { node:a.node.sha256 === b.node.sha256, desktop:a.desktop.sha256 === b.desktop.sha256 }
  store(join(work,'comparison.json'),{hashesEqual,builds:[a,b]})
  return hashesEqual
}
