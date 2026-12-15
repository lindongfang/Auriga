// Outside the workspace, Cargo cannot unify the consumer with Node's test features.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = realpathSync(fileURLToPath(new URL('../../', import.meta.url)))
const parent = realpathSync(tmpdir())
const temp = mkdtempSync(join(parent, 'auriga-extension-'))
const pathFor = name => JSON.stringify(join(root, name))

function cargo(cwd, args, failure) {
  const result = spawnSync('cargo', [...args, '--offline', '--manifest-path', join(cwd, 'Cargo.toml')], {
    cwd: root, encoding: 'utf8', timeout: 600000, maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, CARGO_TARGET_DIR: join(temp, 'target') },
  })
  if (result.error) throw result.error
  if (!failure) {
    assert.equal(result.status, 0, result.stderr)
    return result.stdout
  }
  assert.equal(result.status, 101, failure.symbol)
  const errors = result.stdout.split(/\r?\n/).filter(Boolean).map(line => JSON.parse(line))
    .filter(row => row.reason === 'compiler-message' && row.message.level === 'error')
  assert.equal(errors.length, 1, failure.symbol)
  const { message: err, target } = errors[0]
  assert.equal(target.name, failure.target)
  assert.equal(err.code?.code, failure.code, err.message)
  assert.ok(err.message.includes(failure.symbol), err.message)
  assert.ok(err.spans.some(s => s.is_primary && s.file_name.replaceAll('\\', '/').endsWith('src/main.rs')))
  console.log(`${target.name} rejected ${failure.symbol} (${err.code.code})`)
}

function consumer(name, dependency, features) {
  const cwd = join(temp, name)
  mkdirSync(join(cwd, 'src'), { recursive: true })
  copyFileSync(join(root, 'Cargo.lock'), join(cwd, 'Cargo.lock'))
  const manifest = `[workspace]
[package]
name = "${name}"
version = "0.0.0"
edition = "2024"
[dependencies]
auriga-${dependency} = { path = ${pathFor('crates/' + dependency)}, features = ${JSON.stringify(features)} }
[patch.crates-io]
dirs-sys = { path = ${pathFor('patches/dirs-sys')} }
`
  writeFileSync(join(cwd, 'Cargo.toml'), manifest)
  const main = join(cwd, 'src/main.rs')
  return {
    example() {
      copyFileSync(join(root, 'crates/extension/examples/subscriber.rs'), main)
      cargo(cwd, ['run', '--quiet'])
      console.log(`${name} subscriber example ran`)
    },
    tree() {
      return cargo(cwd, ['tree', '--locked', '-e', 'normal,build,features'])
    },
    check(src, symbol, code = 'E0599') {
      writeFileSync(main, src + '\n')
      cargo(cwd, ['check', '--locked', '--message-format=json'],
        symbol ? { target: name, symbol, code } : undefined)
    },
    build(src) {
      writeFileSync(main, src + '\n')
      cargo(cwd, ['build'])
      console.log(`${name} valid entry compiled`)
    },
  }
}

try {
  const path = relative(root, realpathSync(temp))
  assert.ok(path.startsWith('..' + sep) || /^[A-Za-z]:/.test(path), 'expected a separate Cargo root')
  const registry = 'use auriga_extension::runtime::Registry; fn main(){ let _ = Registry::default(); }'
  for (const runtime of [false, true]) {
    const name = runtime ? 'extension-runtime' : 'extension-default'
    const ext = consumer(name, 'extension', runtime ? ['runtime'] : [])
    ext.example()
    const tree = ext.tree()
    assert.match(tree, /auriga-extension v/)
    assert.doesNotMatch(tree, /auriga-(?:node|platform|client|harness|protocol|control-store|transcript-store)/)
    if (runtime) {
      assert.match(tree, /tokio-util v/)
      ext.check(registry)
      console.log('runtime registry available')
    } else {
      assert.doesNotMatch(tree, /tokio/)
      ext.check(registry, 'runtime', 'E0432')
      const callback = body => `use auriga_extension::api::Event;
fn receive(event: Event) { ${body} }
fn main(){ let _:fn(Event)=receive; }`
      ext.check(callback('let Event {id,kind}=event; let _:String=id; let _=kind;'))
      for (const method of ['history', 'write_file', 'submit', 'approve', 'control_driver', 'send']) {
        ext.check(callback(`event.${method}();`), method)
      }
    }
    console.log(`${name} dependency tree checked (${tree.split('\n').length - 1} lines)`)
  }
  const node = consumer('production-node', 'node', [])
  node.build('use auriga_node::Node; fn main(){ let _=Node::start; let _=Node::open_in_process_channel; }')
  assert.doesNotMatch(node.tree(), /auriga-[^\n]* feature "test-support"/)
  for (const name of [
    'extension_probe::Probe', 'extension_probe::observe_next_start',
    'harness_adapter::HostHarnessAdapter', 'HeadlessHost', 'TwoTierIdempotencyService',
  ]) {
    // A direct import reports an unresolved import, a deeper one fails path resolution.
    const code = name.includes('::') ? 'E0433' : 'E0432'
    node.check(`use auriga_node::test_support::${name}; fn main(){}`, 'test_support', code)
    console.log(`production-node cannot import ${name}`)
  }
  for (const name of ['register_factory', 'harness_adapter', 'shutdown_registered_backend', 'app', 'observe_test_command']) {
    node.check(`fn main(){let _=auriga_node::Node::${name};}`, name)
  }
  // Verify the actual test entry points with a separate, explicitly opted-in consumer.
  const reference = consumer('test-reference', 'node', ['test-support'])
  reference.build(`use auriga_node::test_support::{
    extension_probe::{Probe, observe_next_start}, harness_adapter::HostHarnessAdapter,
    HeadlessHost, TwoTierIdempotencyService,
  };
  fn inspect(host: &HeadlessHost, _: &dyn Probe, _: &TwoTierIdempotencyService) {
    let _ = observe_next_start;
    let _ = HostHarnessAdapter::register_factory;
    let _ = HostHarnessAdapter::shutdown_registered_backend;
    let _: &HostHarnessAdapter = host.harness_adapter();
    let _ = |events, release| host.app().observe_test_command("case", "sample", events, release);
  }
  fn main() { let _ = inspect; }`)
  console.log('DREG-003 and DREG-014 external consumers passed')
} finally {
  assert.equal(dirname(realpathSync(temp)), parent)
  rmSync(temp, { recursive: true, force: true, maxRetries: 5 })
}
