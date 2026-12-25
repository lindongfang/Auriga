import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, extname, join } from 'node:path'
import test from 'node:test'
import { checkPackages } from './check-package.mjs'
import { digest, measure, store } from './material.mjs'
import { cargoProof, verifyPair } from './verify-pair.mjs'
import { desktopProof, requireAssetPaths, requireWorkbench, webProof, workbench } from './workbench.mjs'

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

test('build 和 check 都在启动工具链前拒绝撤销的选包参数', () => {
  for (const mode of ['build','check']) {
    const proc = spawnSync(process.execPath,[join(import.meta.dirname,'package.mjs'),mode,'--vue-candidate'],
      {encoding:'utf8',windowsHide:true})
    assert.equal(proc.status,1)
    assert.match(proc.stderr,/ERR_PARSE_ARGS_UNKNOWN_OPTION/)
  }
})

test('默认与解包清单只认 vue，旧清单和错摘要在启动工具链前拒绝', t => {
  assert.equal(workbench,'vue')
  requireWorkbench({workbench})
  for (const other of [{},...['web','vue-preview','vue-candidate',false,null].map(workbench => ({workbench}))]) {
    const root = fixture(t)
    const pair = join(root,'pair.json')
    const assembly = join(root,'assembly.json')
    store(pair,other)
    store(assembly,{format:1,development:false,samples:true,...other})
    assert.throws(() => verifyPair(root,null,'0'.repeat(64),false),/pair-anchor/)
    assert.throws(() => verifyPair(root,null,measure(pair).sha256,false),/wrong-workbench/)
    const check = hash => checkPackages(root,null,hash,false)
    assert.throws(() => check('0'.repeat(64)),/assembly-anchor/)
    assert.throws(() => check(measure(assembly).sha256),/wrong-workbench/)
  }
})

function assets(t) {
  const root = fixture(t)
  const source = join(root,'source')
  const app = join(source,'clients/apps/desktop')
  const dist = join(app,'dist')
  const web = join(dist,'web')
  const record = join(dist,'web-build.json')
  const config = join(app,'src-tauri/tauri.conf.json')
  mkdirSync(dirname(config),{recursive:true})
  store(config,{build:{frontendDist:'../dist/web'}})
  const modules = [
    'apps/desktop/vue/App.vue','apps/desktop/vue/index.html','apps/desktop/vue/main.ts',
    'node_modules/@tauri-apps/api/core.js','node_modules/@tauri-apps/api/event.js','node_modules/@tauri-apps/api/window.js',
  ]
  for (const name of modules) {
    const file = join(source,'clients',name)
    mkdirSync(dirname(file),{recursive:true})
    writeFileSync(file,'source')
  }
  const entry = 'assets/index-B3z_E.js'
  const page = '<!doctype html>\n<html>\n  <head><script type="module" crossorigin src="/'+entry+'"></script></head>' +
    '<body><main id="workbench"></main></body>\n</html>\n'
  const files = new Map([
    ['index.html',page], [entry,'real bridge'], ['assets/lazy.js','lazy module'],
    ['assets/logo.png',Buffer.from([0,128,255])], ['assets/page.css','main{display:flex}'],
  ])
  mkdirSync(join(web,'assets'),{recursive:true})
  for (const [name,data] of files) writeFileSync(join(web,name),data)
  const graph = {format:1,workbench:'vue',entry,modules,
    assets:[...files.keys()].sort().map(name => ({name,...measure(join(web,name))}))}
  store(record,graph)
  return {root,source,app,dist,web,record,config,graph,verify:() => webProof(source)}
}

test('Vite 外部记录关联完整资源，首次取证前同 HTML 与同名等长 JS 换成预览也拒绝', t => {
  const {source,record,web,graph,verify} = assets(t)
  const script = join(web,graph.entry)
  const original = readFileSync(script)
  writeFileSync(script,'fake bridge')
  assert.equal(original.length,readFileSync(script).length)
  assert.throws(verify,/wrong-vite-assets/)
  writeFileSync(script,original)
  const expected = {web:graph.assets,webBuild:{name:'clients/apps/desktop/dist/web-build.json',...measure(record)}}
  assert.deepEqual(verify(),expected)
  assert.deepEqual(webProof(source,{isolated:false}),expected)
  for (const {name} of graph.assets) {
    const path = join(web,name)
    const original = readFileSync(path)
    writeFileSync(path,'other')
    assert.throws(verify,/wrong-vite-assets/)
    rmSync(path)
    assert.throws(verify,/web-assets|wrong-vite-assets/)
    writeFileSync(path,original)
  }
  writeFileSync(join(web,'assets/extra.js'),'unrecorded')
  assert.throws(verify,/wrong-vite-assets/)
})

test('普通组包只能有 web 和 web-build.json，额外目录、缺记录和改壳配置都拒绝', t => {
  const {dist,source,record,config,verify} = assets(t)
  for (const extra of ['vue-preview','vue-candidate','qa-refresh-abcdef','old']) {
    const path = join(dist,extra)
    mkdirSync(path)
    assert.throws(verify,/mixed-workbench-assets/)
    webProof(source,{isolated:false})
    rmdirSync(path)
  }
  rmSync(record)
  assert.throws(verify,/mixed-workbench-assets/)
  writeFileSync(config,'{"build":{"frontendDist":"../dist/vue-preview"}}')
  assert.throws(verify,/changed-default-entry/)
})

test('旧图、缺入口、缺原生桥、混入旁路、错分块和指向别的脚本均拒绝', t => {
  const {record,graph,web,verify} = assets(t)
  function reject(change, reason) {
    const altered = structuredClone(graph)
    change(altered)
    writeFileSync(record,JSON.stringify(altered))
    assert.throws(verify,reason)
  }
  for (const name of graph.modules) {
    reject(g => { g.modules = g.modules.filter(m => m !== name) },/missing-workbench-module/)
  }
  for (const name of ['apps/desktop/preview/bridge.ts','apps/desktop/src/app.tsx','apps/desktop/dev/mock.ts',
    'apps/desktop/vue/../preview/bridge.ts','node_modules/solid-js/index.js','apps/desktop/vue/demo.ts?vue']) {
    reject(g => { g.modules.push(name); g.modules.sort() },/unexpected-workbench-module/)
  }
  reject(g => { g.modules.reverse() },/unordered-workbench-modules/)
  reject(g => { g.modules.push(g.modules.at(-1)) },/unordered-workbench-modules/)
  reject(g => { g.modules.push('node_modules/absent.js') },{code:'ENOENT'})
  reject(g => { g.workbench = 'vue-preview' },/wrong-workbench/)
  reject(g => { g.format = 0 },/wrong-web-build/)
  reject(g => { g.entry = 'assets/index-other.js' },/web-assets/)
  reject(g => { g.assets[0].sha256 = 'f'.repeat(64) },/wrong-vite-assets/)
  reject(g => { g.assets.push(g.assets[0]) },/wrong-vite-assets/)
  const page = join(web,'index.html')
  const html = readFileSync(page,'utf8')
  for (const text of [html.replace('workbench','root'),html.replace(graph.entry,'assets/lazy.js'),
    html+'<script src="/qa-observer.js"></script>']) {
    writeFileSync(page,text)
    reject(g => Object.assign(g.assets.at(-1),measure(page)),/wrong-web-entry/)
  }
})

// 只生成映像读取器所需的表头、名称、内容与切片，样本不是可执行程序。
function build(t) {
  const {root,source,app,web,graph,verify} = assets(t)
  const before = verify()
  const file = 'desktop/x86_64-pc-windows-msvc/release/auri-desktop.exe'
  const output = join(root,file)
  const dep = file.replace('.exe','.d')
  const deps = join(root,dep)
  const gen = join(dirname(output),'build/auriga-desktop-0123456789abcdef/out/tauri-codegen-assets')
  mkdirSync(gen,{recursive:true})
  const image = Buffer.alloc(4096)
  const section = 64+24+240
  image.write('MZ')
  image.writeUInt32LE(64,60)
  image.write('PE',64)
  image.writeUInt16LE(0x8664,68)
  image.writeUInt16LE(1,70)
  image.writeUInt16LE(240,84)
  image.writeUInt16LE(0x20b,88)
  image.writeBigUInt64LE(0x140000000n,112)
  image.write('.rdata',section)
  image.writeUInt32LE(4096,section+12)
  image.writeUInt32LE(image.length-512,section+16)
  image.writeUInt32LE(512,section+20)
  let pos = 1024
  const contents = []
  const cache = []
  const embedded = []
  function slice(offset,bytes) {
    image.writeBigUInt64LE(0x140001000n+BigInt(pos-512),offset)
    image.writeBigUInt64LE(BigInt(bytes.length),offset+8)
    pos += bytes.copy(image,pos)
  }
  for (const [i,{name}] of before.web.entries()) {
    const body = name === 'index.html' ?
      Buffer.from('<!DOCTYPE html><html><head><script type="module" crossorigin="" src="/'+graph.entry+
        '"></script></head><body><main id="workbench"></main>\n\n</body></html>') : readFileSync(join(web,name))
    const file = join(gen,digest(body)+extname(name))
    writeFileSync(file,body)
    cache.push(file)
    embedded.push({name,bytes:body.length,sha256:digest(body)})
    slice(512+32*i,Buffer.from('/'+name))
    contents.push(pos)
    slice(528+32*i,body)
  }
  writeFileSync(output,image)
  const prefix = join(app,'src-tauri')+'/../dist/web/'
  const paths = before.web.map(entry => prefix+entry.name).reverse()
  const quote = path => path.replaceAll(' ','\\ ')
  function line(files = paths, target = output, generated = cache) {
    return quote(target)+': '+[...files,join(app,'src-tauri/build.rs'),...generated].map(quote).join(' ')
  }
  function proof(...args) {
    writeFileSync(deps,line(...args)+'\r\n')
    return desktopProof(root,file,before.web,dirname(gen))
  }
  return {root,file,source,outDir:dirname(gen),dist:join(app,'dist'),web:before.web,dep,deps,output,paths,line,proof,image,contents,cache,embedded}
}

test('实际 Cargo 目标和原始路径须全等，拒绝错程序、同名异根、增删、相对路径、混装', t => {
  const {dep,deps,paths,output,proof,embedded} = build(t)
  const record = proof()
  assert.deepEqual(record,{frontendDist:'../dist/web',depInfo:{name:dep,...measure(deps)},embedded})
  assert.throws(() => proof(paths,join(dirname(output),'auri.exe')),/wrong-desktop-dep-target/)
  assert.throws(() => proof([...paths,'relative.rs']),/relative-desktop-dependency/)
  for (const path of ['vue-preview','vue-candidate','backup']) {
    assert.throws(() => proof(paths.map(f => f.replace('/web/','/'+path+'/'))),/wrong-embedded-workbench/)
  }
  for (const other of [paths.slice(1),[...paths,paths[0]],[...paths,paths[0]+'extra.js'],
    paths.map(f => f.replace('lazy.js','other.js')),paths.map(f => f.replace('source','elsewhere'))]) {
    assert.throws(() => proof(other),/wrong-embedded-workbench/)
  }
})

test('Cargo 目标及同包构建脚本须与缓存目录和实际桌面程序一致', t => {
  const {root,source,web,file,output,proof,outDir} = build(t)
  const expected = proof()
  const logs = join(root,'logs')
  mkdirSync(logs)
  const base = join(logs,'desktop')
  const target = 'x86_64-pc-windows-msvc'
  writeFileSync(base+'.tree','auriga-desktop v0.1.0 (fixture)\nauriga-client v0.1.0')
  writeFileSync(base+'.log','rustc --crate-name auri_desktop --target '+target+' /NODEFAULTLIB:vcruntime.lib /DEFAULTLIB:libcmt.lib')
  const artifact = name => ({reason:'compiler-artifact',target:{name,kind:['bin']},features:[],profile:{test:false,debug_assertions:false}})
  const binary = {...artifact('auri-desktop'),executable:output,package_id:'gui',fresh:false,
    manifest_path:join(source,'clients/apps/desktop/src-tauri/Cargo.toml')}
  const script = {reason:'build-script-executed',package_id:'gui',out_dir:outDir}
  function verify(bin, ...scripts) {
    const records = [artifact('static_vcruntime'),artifact('tauri_build'),...scripts,bin,{reason:'build-finished',success:true}]
    writeFileSync(base+'.jsonl',records.map(record => JSON.stringify(record)).join('\n'))
    return cargoProof(root,'desktop','0.1.0',web)
  }
  const receipt = verify(binary,script)
  assert.equal(receipt.file,file)
  assert.deepEqual(receipt.depInfo,expected.depInfo)
  assert.deepEqual(receipt.embedded,expected.embedded)
  assert.throws(() => verify({...binary,executable:join(root,'elsewhere','auri-desktop.exe')},script),/wrong-artifact/)
  assert.throws(() => verify({...binary,features:['in-process']},script),/test-or-embedded/)
  assert.throws(() => verify({...binary,fresh:true},script),/wrong-artifact/)
  assert.throws(() => verify(binary),/desktop-build-script/)
  assert.throws(() => verify(binary,script,script),/desktop-build-script/)
  assert.throws(() => verify(binary,{...script,package_id:'other'}),/desktop-build-script/)
  assert.throws(() => verify(binary,{...script,out_dir:join(root,'elsewhere','out')}),/wrong-embedded-cache-root/)
})

test('观察副本也只能核对指定目录，不能充当正式产物', t => {
  const {dist,source,web,output,paths,line} = build(t)
  const observerDir = join(dist,'qa-refresh-abcdef')
  const observed = line(paths.map(f => f.replace('/web/','/qa-refresh-abcdef/')))
  requireAssetPaths(observed,output,source,web,{observerDir})
  assert.throws(() => requireAssetPaths(observed,output,source,web),/wrong-embedded-workbench/)
  assert.throws(() => requireAssetPaths(line(),output,source,web,{observerDir}),/wrong-embedded-workbench/)
  assert.throws(() => requireAssetPaths(line(),output,source,web,{observerDir:join(dist,'web')}),/wrong-observer-directory/)
})

test('已列出的编译缓存和程序内每条名称、长度、内容映射逐一核验', t => {
  const {cache,proof,output,image,contents} = build(t)
  assert.throws(() => proof(undefined,undefined,cache.slice(1)),/wrong-embedded-cache/)
  assert.throws(() => proof(undefined,undefined,cache.concat(cache[0])),/wrong-embedded-cache/)
  assert.throws(() => proof(undefined,undefined,cache.map(f => f.replace('release','debug'))),/wrong-embedded-cache-root/)
  for (const [i,file] of cache.entries()) {
    const saved = readFileSync(file)
    writeFileSync(file,'stale')
    assert.throws(() => proof(),/wrong-embedded-cache/)
    writeFileSync(file,saved)
    for (const code of [contents[i],512+32*i,528+32*i,536+32*i]) {
      const changed = Buffer.from(image)
      changed[code] ^= 1
      writeFileSync(output,changed)
      assert.throws(() => proof(),/wrong-embedded-bytes/)
    }
    writeFileSync(output,image)
  }
  for (const extraFirst of [true,false]) {
    const changed = Buffer.from(image)
    const last = 512+32*contents.length
    if (extraFirst) changed.copy(changed,544,512,last)
    const row = extraFirst ? 512 : last
    const path = Buffer.from('/qa-observer.js')
    path.copy(changed,900)
    image.copy(changed,row,512,544)
    changed.writeBigUInt64LE(0x140001000n+BigInt(900-512),row)
    changed.writeBigUInt64LE(BigInt(path.length),row+8)
    writeFileSync(output,changed)
    assert.throws(() => proof(),/extra-embedded-asset/)
  }
  writeFileSync(output,image)
  proof()
})
