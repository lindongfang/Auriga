// 从单个、已核对的源码副本依次产生对照节点、交付节点、工作台资源和普通桌面。
import { existsSync, mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { equal, invoke, measure, ps, requireFact, store, target } from './material.mjs'
import { inspectImage, toolchain } from './image-checks.mjs'
import { exportSource, verifySource } from './source.mjs'
import { cargoProof, inputs, productVersion } from './verify-pair.mjs'
import { desktopConfig, marker, webCommand, webFiles } from './workbench.mjs'

function toolEnvironment(offline, jobs) {
  const env = {}
  const keep = /^(?:appdata|localappdata|programdata|programfiles(?:\(x86\))?|programw6432|userprofile|homedrive|homepath|home|cargo_home|rustup_home|path|pathext|systemroot|windir|temp|tmp|comspec|number_of_processors|processor_architecture|os|systemdrive|public)$/i
  for (const [key, value] of Object.entries(process.env)) if (keep.test(key)) env[key] = value
  return Object.assign(env, {
    HUSKY: '0', npm_config_ignore_scripts: 'true', VSLANG: '1033',
    ...(offline ? { CARGO_NET_OFFLINE: 'true', npm_config_offline: 'true' } : {}),
    ...(jobs ? { CARGO_BUILD_JOBS: String(jobs) } : {}),
  })
}

export function buildPair(root, options) {
  const { offline, jobs, development, vueCandidate } = options
  console.log('Checking Git source and toolchain')
  const env = toolEnvironment(offline, jobs)
  const chain = toolchain()
  const provenance = exportSource(root, development)
  const source = join(root, 'source')
  const logs = join(root, 'logs')
  mkdirSync(logs)
  const cargo = (args, extra) => invoke('cargo.exe', args, { cwd: source, env, phase: 'cargo', ...extra })
  const runNode = (args, extra) => invoke(process.execPath, args, { cwd: source, env, phase: 'npm', ...extra })
  const record = {
    commit: provenance.commit, development, ...marker(vueCandidate), target, offline,
    product: productVersion(source), locks: inputs(source),
    versions: {
      node: process.version, npm: runNode([chain.npm, '--version']), msvc: chain.msvc, sdk: chain.sdk,
      rustc: invoke('rustc.exe', ['--version','--verbose'], { env, cwd: source }), cargo: cargo(['--version']),
      dumpbin: measure(chain.dumpbin), makecab: measure(chain.makecab),
    },
  }
  requireFact(record.versions.rustc.includes('host: ' + target), 'wrong-toolchain')
  const metadata = JSON.parse(cargo(['metadata','--locked','--no-deps','--format-version=1']))
  requireFact(metadata.workspace_members.length === 12 &&
    metadata.packages.every(p => p.version === record.product), 'workspace-version')
  store(join(logs, 'workspace.json'), metadata)
  for (const [stage, role] of [['control','node'],['node','node'],['desktop','desktop']]) {
    const gui = role === 'desktop'
    const bin = gui ? 'auri-desktop' : 'auri'
    const pkg = 'auriga-' + role
    if (gui) {
      console.log('Installing locked web dependencies without lifecycle scripts and building embedded assets')
      for (const [label, args] of [
        ['root', ['ci','--ignore-scripts','--no-fund','--no-audit']],
        ['clients', ['--prefix','clients','ci','--ignore-scripts','--no-fund','--no-audit']],
        ['web', webCommand(vueCandidate)],
      ]) runNode([chain.npm,...args], { out: join(logs,label+'.out'), err: join(logs,label+'.err'), phase: 'web-'+label })
      record.web = webFiles(source,vueCandidate)
    } else {
      for (const folder of ['node_modules','clients/node_modules',vueCandidate ? 'clients/apps/desktop/dist' : 'clients/apps/desktop/dist/web']) {
        requireFact(!existsSync(join(source,folder)), 'frontend-before-node')
      }
    }
    console.log('Building ' + stage + ' from ' + provenance.commit)
    const dir = join(root, stage)
    mkdirSync(dir)
    const flags = stage === 'node' ? '-Ctarget-feature=+crt-static' : null
    const scoped = { ...env, CARGO_TARGET_DIR: dir }
    if (flags) scoped.CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = flags
    const platform = stage === 'control' ? [] : ['--target', target]
    const args = ['build','--locked','--release',...platform,'-p',pkg,'--bin',bin,
      '--message-format=json-render-diagnostics','-vv']
    cargo(['tree','--locked',...platform,'-p',pkg,'-e','normal,features'], {
      env: scoped, out: join(logs,stage+'.tree'), err: join(logs,stage+'.tree.err'), phase: 'tree-'+stage,
    })
    const buildEnv = { ...scoped, ...desktopConfig(stage,vueCandidate) }
    cargo(args, { env: buildEnv, out: join(logs, stage+'.jsonl'), err: join(logs, stage+'.log'), phase: 'build-'+stage })
    const receipt = cargoProof(root, stage, record.product, vueCandidate, record.web)
    const path = join(root,receipt.file)
    if (stage === 'control') {
      const library = invoke(chain.dumpbin, ['/nologo','/dependents',path])
      record.control = { ...receipt, args, flags, ...measure(path),
        dynamicRuntime: /\bvcruntime\d+[^\s.]*\.dll/i.test(library) }
      continue
    }
    const image = inspectImage(path, role, chain)
    if (gui) {
      equal(ps('toolchain.ps1',['-VersionOf',path]), record.product+'.0', 'pe-version')
    } else {
      // 仅在构建分支执行已核对本次 cargo 产出的节点。读包和反例不经过此处。
      equal(invoke(path,['--version'], { cwd: dir, env, phase:'node-version' }), 'auri '+record.product, 'node-version')
    }
    equal(measure(path), {bytes:image.bytes,sha256:image.sha256}, 'output-replaced')
    record[stage] = { ...receipt, ...image, args, flags, version:record.product }
    console.log(stage + ' ' + image.sha256)
  }
  record.source = verifySource(root,provenance)
  equal(webFiles(source,vueCandidate),record.web,'web-changed')
  equal(inputs(source),record.locks,'lock-changed')
  store(join(root,'pair.json'),record)
  return record
}
