import { readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { equal, json, measure, ps, requireFact, target } from './material.mjs'
import { inspectImage } from './image-checks.mjs'
import { verifySource } from './source.mjs'
import { desktopProof, requireWorkbench, webProof } from './workbench.mjs'

const text = path => readFileSync(path, 'utf8')
const item = (root,name) => ({ name, ...measure(join(root,name)) })
export const inputs = root => ['Cargo.lock','package-lock.json','clients/package-lock.json'].map(name => item(root,name))

export function productVersion(source) {
  const manifest = text(join(source, 'Cargo.toml'))
  const version = /\[workspace\.package\]\s+version\s*=\s*"(\d+\.\d+\.\d+)"/.exec(manifest)?.[1]
  requireFact(version && json(join(source,'package.json')).version === version &&
    json(join(source,'clients/apps/desktop/src-tauri/tauri.conf.json')).version === version, 'product-version')
  return version
}

export function requireOrdinary(artifacts) {
  requireFact(artifacts.length && !artifacts.some(row => row.profile.test ||
    row.features.some(f => ['test-support','in-process'].includes(f))), 'test-or-embedded')
}

export function requireSource(pair, provenance, development) {
  requireFact(pair.commit === provenance.commit && pair.development === development &&
    provenance.development === development && pair.target === target, 'source-mode')
}

export function requireImage(path, role, expected, chain) {
  const image = inspectImage(path,role,chain)
  for (const key of Object.keys(image)) equal(expected[key],image[key],'wrong-payload')
}

export function cargoProof(root, stage, version, web) {
  const gui = stage === 'desktop'
  const bin = gui ? 'auri-desktop' : 'auri'
  const manifest = gui ? 'clients/apps/desktop/src-tauri' : 'crates/node'
  const crate = gui ? 'auri_desktop' : 'auri'
  const name = gui ? 'auriga-desktop' : 'auriga-node'
  const base = join(root,'logs',stage)
  const graph = text(base+'.tree')
  const logs = text(base+'.log')
  // -vv 同时转发带包名前缀的构建脚本行，编译产物仅取 Cargo 发出的 JSON 对象。
  const all = text(base+'.jsonl').split(/\r?\n/).filter(line => line.startsWith('{')).map(line => JSON.parse(line))
  const built = all.filter(row => row.reason === 'compiler-artifact')
  const bins = built.filter(row => row.executable && row.target.name === bin)
  requireFact(bins.length === 1 && all.at(-1).reason === 'build-finished' && all.at(-1).success, 'incomplete-build')
  const result = bins[0]
  requireOrdinary(built)
  const prefix = stage === 'control' ? '' : target+'/'
  const file = stage+'/'+prefix+'release/'+bin+'.exe'
  requireFact(relative(join(root,file),result.executable) === '' && !result.fresh &&
    relative(join(root,'source',manifest,'Cargo.toml'),result.manifest_path) === '' &&
    result.target.kind.join() === 'bin' && !result.profile.debug_assertions &&
    graph.startsWith(name+' v'+version+' '), 'wrong-artifact')
  const compile = logs.split(/\r?\n/).filter(line => line.includes(' --crate-name '+crate+' '))
  requireFact(compile.length === 1 && !compile[0].includes(' --test ') &&
    (stage === 'control' || compile[0].includes('--target '+target)), 'compiler-command')
  const flags = compile[0].match(/-C\s?target-feature=[^\s"`]+/g) ?? []
  equal(flags, stage === 'node' ? ['-Ctarget-feature=+crt-static'] : [], 'wrong-runtime-flags')
  const scripts = all.filter(row => row.reason === 'build-script-executed' && row.package_id === result.package_id)
  if (gui) {
    requireFact(result.package_id && scripts.length === 1, 'desktop-build-script')
    requireFact(!graph.includes('auriga-node ') && graph.includes('auriga-client ') &&
      !built.some(r => r.target.name === 'auriga_node') &&
      built.some(r => r.target.name === 'static_vcruntime') &&
      built.some(r => r.target.name === 'tauri_build') &&
      compile[0].includes('/NODEFAULTLIB:vcruntime.lib') && compile[0].includes('/DEFAULTLIB:libcmt.lib'),
    'desktop-closure-or-runtime')
  } else {
    requireFact(!/\b(?:auriga-client|auriga-desktop|tauri|webview2-com|wry) (?:feature|v\d)/.test(graph) &&
      !built.some(r => ['auriga_client','auriga_desktop','tauri','wry'].includes(r.target.name)), 'node-closure')
  }
  return {
    file, features:result.features, rustFlags:flags,
    ...(gui ? desktopProof(root,file,web,scripts[0].out_dir) : {}),
    logs:['.tree','.jsonl','.log'].map(suffix => item(root,'logs/'+stage+suffix)),
  }
}

export function verifyPair(root, chain, anchor, development) {
  const file = join(root,'pair.json')
  equal(measure(file).sha256, anchor, 'pair-anchor')
  const pair = json(file)
  requireWorkbench(pair)
  const source = join(root,'source')
  const provenance = json(join(root,'source.json'))
  requireSource(pair,provenance,development)
  equal(verifySource(root,provenance),pair.source,'wrong-tree')
  equal(inputs(source),pair.locks,'wrong-locks')
  equal(productVersion(source),pair.product,'wrong-product')
  equal(webProof(source),{web:pair.web,webBuild:pair.webBuild},'wrong-web')
  for (const role of ['control','node','desktop']) {
    const expected = pair[role]
    const desktop = role === 'desktop'
    const args = ['build','--locked','--release',...(role === 'control' ? [] : ['--target',target]),
      '-p',desktop ? 'auriga-desktop' : 'auriga-node','--bin',desktop ? 'auri-desktop' : 'auri',
      '--message-format=json-render-diagnostics','-vv']
    equal(expected.args,args,'wrong-cargo-arguments')
    equal(expected.flags,role === 'node' ? '-Ctarget-feature=+crt-static' : null,'wrong-build-flags')
    const receipt = cargoProof(root,role,pair.product,pair.web)
    if (!desktop) {
      requireFact(['frontendDist','depInfo','embedded'].every(key => !Object.hasOwn(expected,key)), 'unexpected-desktop-config')
    }
    for (const key of Object.keys(receipt)) equal(expected[key],receipt[key],'wrong-build-record')
    const path = join(root,receipt.file)
    if (role === 'control') {
      equal(measure(path), { bytes:expected.bytes, sha256:expected.sha256 }, 'wrong-control')
      continue
    }
    requireImage(path,role,expected,chain)
    equal(expected.version,pair.product,'version-mismatch')
    if (role === 'desktop') equal(ps('toolchain.ps1',['-VersionOf',path]),pair.product+'.0','pe-version')
  }
  return pair
}
