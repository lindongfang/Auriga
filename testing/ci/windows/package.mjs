// 仅在 Windows x64 运行。目标必须是工作树外、尚不存在的绝对路径。
import { parseArgs } from 'node:util'
import { join } from 'node:path'
import { renameSync } from 'node:fs'
import { freshRoot, measure, requireFact, store } from './material.mjs'
import { toolchain } from './image-checks.mjs'
import { buildPair } from './build-pair.mjs'
import { assemble } from './make-package.mjs'
import { checkPackages } from './check-package.mjs'
import { current } from './family.mjs'
import { guardChecks } from './guard-checks.mjs'
import { compareBuilds } from './compare-builds.mjs'

const flag = { type:'boolean', default:false }
const value = { type:'string' }

function execute() {
  const mode = process.argv[2]
  requireFact(mode === 'build' || mode === 'check','use-build-or-check')
  const args = mode === 'build' ? {offline:flag, samples:flag, jobs:value} : {sha256:value,scratch:value,repeat:value,'repeat-sha256':value}
  const { values } = parseArgs({
    args:process.argv.slice(3),
    options:{ out:value, development:flag, 'vue-candidate':flag, ...args }, allowPositionals:false,
  })
  const {out,development} = values
  const vueCandidate = values['vue-candidate']
  requireFact(out,'provide-an-absolute-output-root')
  if (vueCandidate) console.log('VUE CANDIDATE FOR ISOLATED TESTS ONLY')
  if (mode === 'check') {
    const {sha256,scratch} = values
    requireFact(scratch && /^[a-f0-9]{64}$/.test(sha256),'provide-trusted-sha256-and-fresh-scratch')
    const repeat = values.repeat
    const second = values['repeat-sha256']
    requireFact((!repeat && !second) || (repeat && /^[a-f0-9]{64}$/.test(second) && second !== sha256),
      'provide-independent-build-and-second-sha256')
    const work = freshRoot(scratch)
    const result = checkPackages(out,work,sha256,development,{vueCandidate})
    if (repeat) {
      const proof = checkPackages(repeat,freshRoot(join(work,'repeat')),second,development,{vueCandidate})
      const match = compareBuilds(work,[{root:out,proof:result},{root:repeat,proof}])
      console.log('Matching inputs, payload SHA-256 equality '+JSON.stringify(match))
    }
    console.log('Verified '+result.checked.length+' MSI, '+result.inputs.length+' input and '+result.tables.length+' table controls.')
    return
  }
  const {jobs,samples,offline} = values
  requireFact(!jobs || /^[1-9][0-9]?$/.test(jobs),'jobs-out-of-range')
  const root = freshRoot(out)
  const options = {jobs,samples,offline,development,vueCandidate}
  const pair = buildPair(root,options)
  const proof = measure(join(root,'pair.json')).sha256
  const anchor = assemble(root,proof,options)
  // 生成与核验分开，两次都按实际字节读回。控制程序另从源编译，禁止运行待核载荷。
  const checked = checkPackages(root,freshRoot(join(root,'readback')),anchor,development,{ staging:true,vueCandidate })
  const primary = checked.checked.find(r => r.kind.version === current && r.kind.trial === 'ordinary')
  const model = guardChecks(join(root,'guard-tests'),toolchain(),primary.kind,pair)
  store(join(root,'model.json'),model)
  if (samples) renameSync(join(root,'unverified','lab'),join(root,'lab'))
  renameSync(join(root,'unverified','dist'),join(root,'dist'))
  console.log(model.facts)
  console.log('Verified '+checked.checked.length+' MSI, '+checked.inputs.length+' input and '+checked.tables.length+' table controls.')
  if (development) console.log('DEVELOPMENT SNAPSHOT ONLY')
  console.log('Assembly SHA-256 '+anchor)
}

try { execute() }
catch (error) {
  // 不回显受检文件内容、外部路径或整个工具异常。
  const reason = error.code || error.message
  console.error('Packaging failed (' + (/^[a-zA-Z0-9_. ()-]{1,96}$/.test(reason) ? reason : 'inspect private diagnostics') + ')')
  process.exitCode = 1
}
