// 入口只能由组包或验包命令显式选择。旧清单没有 workbench 字段，不能从待核内容猜测入口。
import { existsSync, readFileSync } from 'node:fs'
import { isAbsolute, join, relative, resolve } from 'node:path'
import { equal, json, measure, requireFact } from './material.mjs'
import { walk } from './source.mjs'

const desktop = 'clients/apps/desktop'
const candidate = 'vue-candidate'
const frontendDist = '../dist/' + candidate

export const marker = vueCandidate => vueCandidate ? { workbench:candidate } : {}
export function requireWorkbench(record, vueCandidate) {
  const marked = Object.hasOwn(record,'workbench')
  requireFact(vueCandidate ? marked && record.workbench === candidate : !marked, 'wrong-workbench')
}

export const webCommand = vueCandidate => vueCandidate ? ['--prefix','clients','run','build:vue'] : ['run','build:web']
export function desktopConfig(stage, vueCandidate) {
  return stage === 'desktop' && vueCandidate ? { TAURI_CONFIG:JSON.stringify({build:{frontendDist}}) } : {}
}

export function webFiles(source, vueCandidate) {
  const app = join(source,desktop)
  const web = join(app,'dist',vueCandidate ? candidate : 'web')
  const paths = walk(web)
  requireFact(paths.includes('index.html') && paths.some(f => f.endsWith('.js')) && paths.some(f => f.endsWith('.css')), 'web-assets')
  if (vueCandidate) {
    equal(json(join(app,'src-tauri/tauri.conf.json')).build.frontendDist,'../dist/web','changed-default-entry')
    requireFact(!existsSync(join(app,'dist/web')) && !existsSync(join(app,'dist/vue-preview')), 'mixed-workbench-assets')
    const html = readFileSync(join(web,'index.html'),'utf8')
    requireFact(/id="workbench"/.test(html) && /<script[^>]*type="module"/.test(html), 'candidate-entry')
  }
  return paths.map(name => ({ name, ...measure(join(web,name)) }))
}

// 用 Cargo 的发行目标依赖清单核对实际编入的资源。路径可能混用分隔符、含 ../ 或转义的空格。
export function requireEmbeddedAssets(line, executable, source, web) {
  const boundary = line.indexOf(': ')
  const unescape = value => value.replaceAll('\\ ',' ')
  const output = unescape(line.slice(0,boundary))
  requireFact(boundary > 0 && !/[\r\n]/.test(line) &&
    isAbsolute(output) && relative(executable,output) === '', 'wrong-desktop-dep-target')
  const expected = join(source,desktop,'dist',candidate)
  const assets = line.slice(boundary+2).split(/(?<!\\) +/).map(unescape)
    .map(path => {
      requireFact(isAbsolute(path),'relative-desktop-dependency')
      return resolve(path).replaceAll('\\','/')
    })
    .filter(path => path.toLowerCase().includes('/'+desktop+'/dist/'))
    .map(path => relative(expected,path).replaceAll('\\','/')).sort()
  equal(assets,web.map(entry => entry.name),'wrong-embedded-workbench')
}

export function candidateProof(root, executable, web) {
  const name = executable.replace(/\.exe$/,'.d')
  const file = join(root,name)
  const info = { name,...measure(file) }
  requireEmbeddedAssets(readFileSync(file,'utf8').trimEnd(), join(root,executable), join(root,'source'), web)
  return { frontendDist, depInfo:info }
}
