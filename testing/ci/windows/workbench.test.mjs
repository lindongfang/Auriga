import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import test from 'node:test'
import { checkPackages } from './check-package.mjs'
import { measure, store } from './material.mjs'
import { verifyPair } from './verify-pair.mjs'
import { candidateProof, desktopConfig, marker, requireWorkbench, webCommand, webFiles } from './workbench.mjs'

function fixture(t) {
  const parent = realpathSync.native(tmpdir())
  const root = mkdtempSync(join(parent,'auriga workbench-'))
  t.after(() => {
    assert.equal(dirname(root),parent)
    assert.equal(realpathSync.native(root),root)
    rmSync(root,{recursive:true})
  })
  return root
}

test('build、check 显式接受候选开关，缺少独立输出时都在调用工具链前停止', () => {
  for (const mode of ['build','check']) {
    const proc = spawnSync(process.execPath,[join(import.meta.dirname,'package.mjs'),mode,'--vue-candidate'],
      { encoding:'utf8', windowsHide:true })
    assert.equal(proc.status,1)
    assert.match(proc.stderr,/provide-an-absolute-output-root/)
  }
})

test('原网页命令保持不变，只有候选桌面的 Cargo 构建接收入口配置', () => {
  assert.deepEqual(webCommand(false),['run','build:web'])
  assert.deepEqual(webCommand(true),['--prefix','clients','run','build:vue'])
  for (const stage of ['control','node','desktop']) assert.deepEqual(desktopConfig(stage,false),{})
  for (const stage of ['control','node']) assert.deepEqual(desktopConfig(stage,true),{})
  assert.deepEqual(desktopConfig('desktop',true),{TAURI_CONFIG:'{"build":{"frontendDist":"../dist/vue-candidate"}}'})
})

test('旧清单无需补字段，未知入口、双向混验和错误的可信摘要都拒绝', t => {
  assert.deepEqual(marker(false),{})
  assert.deepEqual(marker(true),{workbench:'vue-candidate'})
  for (const vueCandidate of [false,true]) {
    requireWorkbench(marker(vueCandidate),vueCandidate)
    for (const workbench of [null,false,'web','vue-preview']) {
      assert.throws(() => requireWorkbench({workbench},vueCandidate),/wrong-workbench/)
    }
    const root = fixture(t)
    const pair = join(root,'pair.json')
    const assembly = join(root,'assembly.json')
    const other = marker(!vueCandidate)
    store(pair,other)
    store(assembly,{ format:1, development:false, samples:true, ...other })
    assert.throws(() => verifyPair(root,null,measure(pair).sha256,false,vueCandidate),/wrong-workbench/)
    const check = hash => checkPackages(root,null,hash,false,{vueCandidate})
    assert.throws(() => check('0'.repeat(64)),/assembly-anchor/)
    assert.throws(() => check(measure(assembly).sha256),/wrong-workbench/)
  }
})

function assets(root,folder) {
  const app = join(root,'source/clients/apps/desktop')
  const web = join(app,'dist',folder)
  mkdirSync(join(web,'assets'),{recursive:true})
  mkdirSync(join(app,'src-tauri'),{recursive:true})
  store(join(app,'src-tauri/tauri.conf.json'),{build:{frontendDist:'../dist/web'}})
  writeFileSync(join(web,'index.html'),folder === 'web' ? 'old' : '<main id="workbench"></main><script type="module"></script>')
  writeFileSync(join(web,'assets/main.js'),'module')
  writeFileSync(join(web,'assets/main.css'),'styles')
  return app
}

test('普通入口仍只读原资源，候选不接受改过的默认配置、混入预览或旧页面', t => {
  const root = fixture(t)
  const source = join(root,'source')
  const app = assets(root,'web')
  const original = webFiles(source)
  assert.equal(original.length,3)
  assert.throws(() => webFiles(source,true),{ code:'ENOENT' })
  mkdirSync(join(app,'dist/vue-candidate'))
  for (const file of ['index.html','main.js','main.css']) writeFileSync(join(app,'dist/vue-candidate',file),'fixture')
  assert.deepEqual(webFiles(source,false),original)
  assert.throws(() => webFiles(source,true),/mixed-workbench-assets/)

  const isolated = fixture(t)
  const dir = assets(isolated,'vue-candidate')
  const verify = () => webFiles(join(isolated,'source'),true)
  assert.equal(verify().length,3)
  writeFileSync(join(dir,'dist/vue-candidate/index.html'),'old')
  assert.throws(verify,/candidate-entry/)
  mkdirSync(join(dir,'dist/vue-preview'))
  assert.throws(verify,/mixed-workbench-assets/)
  writeFileSync(join(dir,'src-tauri/tauri.conf.json'),'{"build":{"frontendDist":"../dist/vue-candidate"}}')
  assert.throws(verify,/changed-default-entry/)
})

test('从发行目标依赖逐项匹配候选，拒绝错误程序、旧入口、预览、跨目录及增减替换', t => {
  const root = fixture(t)
  const app = assets(root,'vue-candidate')
  const web = webFiles(join(root,'source'),true)
  const executable = 'desktop/x86_64-pc-windows-msvc/release/auri-desktop.exe'
  const deps = join(root,executable.replace('.exe','.d'))
  mkdirSync(dirname(deps),{recursive:true})
  const prefix = join(app,'src-tauri')+'/../dist/vue-candidate/'
  const paths = web.map(entry => prefix+entry.name).reverse()
  const output = join(root,executable)
  function proof(files, target = output) {
    const quote = path => path.replaceAll(' ','\\ ')
    writeFileSync(deps,quote(target)+': '+[...files,join(app,'src-tauri/build.rs')].map(quote).join(' ')+'\r\n')
    return candidateProof(root,executable,web)
  }
  const record = proof(paths)
  assert.equal(record.frontendDist,'../dist/vue-candidate')
  assert.deepEqual(record.depInfo,{name:executable.replace('.exe','.d'),...measure(deps)})
  assert.throws(() => proof(paths,join(root,'auri.exe')),/wrong-desktop-dep-target/)
  for (const alternate of ['web','vue-preview']) {
    assert.throws(() => proof(paths.map(file => file.replace('vue-candidate',alternate))),/wrong-embedded-workbench/)
  }
  for (const other of [paths.slice(1),[...paths,paths[0]],[...paths,prefix+'extra.js'],
    paths.map(file => file.replace('main.js','other.js')),paths.map(file => file.replace('source','elsewhere'))]) {
    assert.throws(() => proof(other),/wrong-embedded-workbench/)
  }
})
