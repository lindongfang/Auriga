// Windows 普通构建与核验只接受同一份 Vue 正式资源，不从待核包选择入口。
import { readdirSync, readFileSync } from 'node:fs'
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path'
import { checkPath, equal, json, measure, requireFact } from './material.mjs'
import { walk } from './source.mjs'
import { verifyEmbeddedBytes } from './embedded-assets.mjs'

const desktop = 'clients/apps/desktop'
const frontendDist = '../dist/web'
const requiredModules = [
  'apps/desktop/vue/index.html', 'apps/desktop/vue/main.ts', 'apps/desktop/vue/App.vue',
  ...['core','event','window'].map(api => 'node_modules/@tauri-apps/api/'+api+'.js'),
]
export const workbench = 'vue'

export function requireWorkbench(record) {
  requireFact(Object.hasOwn(record,'workbench') && record.workbench === workbench, 'wrong-workbench')
}

function requireGraph(source, modules) {
  requireFact(Array.isArray(modules) && requiredModules.every(name => modules.includes(name)), 'missing-workbench-module')
  equal(modules,[...new Set(modules)].sort(),'unordered-workbench-modules')
  for (const name of modules) {
    requireFact(typeof name === 'string' && !/[\\:?#\0]/.test(name) && !name.split('/').some(p => !p || p === '.' || p === '..') &&
      /^(?:apps\/desktop\/(?:vue|code|markdown)\/|packages\/contract-client\/(?:dist|src)\/|node_modules\/)/.test(name) &&
      !/(?:^|\/)(?:preview|dev|tests?|__mocks__|solid-js|@kobalte|@solid-primitives|vite-plugin-solid)(?:\/|$)/i.test(name),
    'unexpected-workbench-module')
    checkPath(join(source,'clients',name))
  }
}

// 先按 Vite 留在网页目录外的正式图验全部文件。首次记录 pair 前也必须有独立的原始字节依据。
export function webProof(source, {isolated = true} = {}) {
  const app = join(source,desktop)
  const dist = join(app,'dist')
  equal(json(join(app,'src-tauri/tauri.conf.json')).build.frontendDist,frontendDist,'changed-default-entry')
  checkPath(dist,true)
  if (isolated) equal(readdirSync(dist).sort(),['web','web-build.json'],'mixed-workbench-assets')
  const name = desktop+'/dist/web-build.json'
  const record = join(source,name)
  const webBuild = { name,...measure(record) }
  const graph = json(record)
  requireWorkbench(graph)
  requireFact(graph.format === 1 && /^assets\/index-[\w-]+\.js$/.test(graph.entry),'wrong-web-build')
  requireGraph(source,graph.modules)
  const root = join(dist,'web')
  const paths = walk(root)
  requireFact(paths.includes('index.html') && paths.includes(graph.entry) && paths.some(f => f.endsWith('.css')),'web-assets')
  const web = paths.map(name => ({name,...measure(join(root,name))}))
  equal(web,graph.assets,'wrong-vite-assets')
  const html = readFileSync(join(root,'index.html'),'utf8')
  const scripts = html.match(/<script\b[^>]*>/gi) ?? []
  requireFact(/<main\s+id="workbench">/.test(html) && scripts.length === 1 &&
    /\stype="module"/.test(scripts[0]) && scripts[0].includes(' src="/'+graph.entry+'"'),'wrong-web-entry')
  return {web,webBuild}
}

// Cargo 的依赖行可混用分隔符、含 ../ 或转义的空格。观察程序仅可指向自己的隔离测试目录。
export function requireAssetPaths(line, executable, source, web, {observerDir} = {}) {
  const boundary = line.indexOf(': ')
  const unescape = value => value.replaceAll('\\ ',' ')
  const output = unescape(line.slice(0,boundary))
  requireFact(boundary > 0 && !/[\r\n]/.test(line) &&
    isAbsolute(output) && relative(executable,output) === '', 'wrong-desktop-dep-target')
  const dist = join(source,desktop,'dist')
  if (observerDir !== undefined) {
    requireFact(isAbsolute(observerDir) && relative(dist,dirname(observerDir)) === '' &&
      /^qa-[a-z0-9-]+-[a-zA-Z0-9]{6}$/.test(basename(observerDir)), 'wrong-observer-directory')
  }
  const expected = observerDir ?? join(dist,'web')
  const dependencies = line.slice(boundary+2).split(/(?<!\\) +/).map(unescape).map(path => {
    requireFact(isAbsolute(path),'relative-desktop-dependency')
    return resolve(path).replaceAll('\\','/')
  })
  const assets = dependencies.filter(path => path.toLowerCase().includes('/'+desktop+'/dist/'))
    .map(path => relative(expected,path).replaceAll('\\','/')).sort()
  equal(assets,web.map(entry => entry.name),'wrong-embedded-workbench')
  return { expected, cache:dependencies.filter(path => /\/tauri-codegen-assets\//i.test(path)) }
}

export function requireEmbeddedAssets(line, executable, source, web, options) {
  const {expected,cache} = requireAssetPaths(line,executable,source,web,options)
  if (options?.outDir) {
    const generated = join(options.outDir,'tauri-codegen-assets')
    requireFact(cache.every(path => relative(generated,dirname(path)) === ''),'wrong-embedded-cache-root')
  }
  return verifyEmbeddedBytes(executable,expected,web,cache)
}

export function desktopProof(root, executable, web, outDir) {
  requireFact(typeof outDir === 'string' && isAbsolute(outDir),'desktop-build-script')
  const name = executable.replace(/\.exe$/,'.d')
  const file = join(root,name)
  const depInfo = { name,...measure(file) }
  const embedded = requireEmbeddedAssets(readFileSync(file,'utf8').trimEnd(),join(root,executable),join(root,'source'),web,{outDir})
  return { frontendDist,depInfo,embedded }
}
