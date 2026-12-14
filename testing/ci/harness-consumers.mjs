import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../../', import.meta.url))
const temporaryRoot = realpathSync(tmpdir())
const temp = mkdtempSync(join(temporaryRoot, 'auriga-harness-'))
const consumers = [
  ['independent', ['harness-api'], 'harness-api/examples/independent.rs'],
  ['protocol', ['harness-protocol']],
  ['registered', ['harness-api', 'harness-runtime'], 'harness-runtime/examples/registered.rs'],
]

const protocol = `use auriga_harness_protocol::{
    SessionPromptParams, TurnStartParams, SessionSetModeResult, ModelListParams,
};

fn consumer<T: Clone + Eq + std::fmt::Debug>(value: T) {
    let _ = format!("{value:?} {value:#?}");
    assert!(value == value.clone());
}

fn main() {
    consumer(SessionPromptParams {
        session_id: "session".into(), prompt: vec![], extra: Default::default(),
    });
    consumer(TurnStartParams {
        thread_id: "thread".into(), input: vec![], cwd: None, effort: None, model: None,
        approval_policy: None, sandbox_policy: None, extra: Default::default(),
    });
    consumer(SessionSetModeResult::default());
    consumer(ModelListParams::default());
}
`

function cargo(cwd, args) {
  const run = spawnSync('cargo', [...args, '--offline', '--manifest-path', join(cwd, 'Cargo.toml')], {
    cwd: root, encoding: 'utf8', timeout: 600000,
    env: { ...process.env, CARGO_TARGET_DIR: join(temp, 'target') },
  })
  if (run.error) throw run.error
  assert.equal(run.status, 0, run.stderr)
  return run.stdout
}

try {
  for (const [name, dependencies, example] of consumers) {
    const cwd = join(temp, name)
    mkdirSync(join(cwd, 'src'), { recursive: true })
    const main = join(cwd, 'src/main.rs')
    if (example) copyFileSync(join(root, 'crates', example), main)
    else writeFileSync(main, protocol)
    for (const defaults of [true, false]) {
      const paths = dependencies.map(dep => {
        const path = JSON.stringify(join(root, 'crates', dep))
        return `auriga-${dep} = { path = ${path}, default-features = ${defaults} }`
      })
      copyFileSync(join(root, 'Cargo.lock'), join(cwd, 'Cargo.lock'))
      writeFileSync(join(cwd, 'Cargo.toml'), `[workspace]
[package]
name = "probe-${name}"
version = "0.0.0"
edition = "2024"
[dependencies]
${paths.join('\n')}
`)
      cargo(cwd, ['check'])
      const tree = cargo(cwd, ['tree', '-e', 'normal', '--prefix', 'none', '--locked'])
      const actual = new Set([...tree.matchAll(/^auriga-(\S+) /gm)].map(match => match[1]))
      const expected = new Set(dependencies)
      if (name !== 'independent') expected.add('platform')
      if (name === 'registered') expected.add('harness-protocol')
      assert.deepEqual(actual, expected)
      console.log(`harness consumer passed ${name} default-features=${defaults}`)
    }
  }
} finally {
  assert.equal(dirname(realpathSync(temp)), temporaryRoot)
  rmSync(temp, { recursive: true, force: true })
}
