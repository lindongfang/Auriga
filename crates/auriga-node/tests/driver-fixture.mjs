import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  copyFileSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync,
} from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { localCodex } from '../../plugins/auriga-plugin-codex/examples/daemon-live.mjs';
import { createPiFixture } from '../../plugins/auriga-plugin-pi/host/fixture.mjs';
import { source, testRoot } from './node-fixture.mjs';

export function checkDirectory(dir, parent, pattern) {
  assert.equal(dirname(dir), parent);
  assert.match(basename(dir), pattern);
  assert.equal(realpathSync.native(dir), dir);
}

function prepareWorkspace(cwd, env) {
  const git = (...args) => execFileSync('git', [
    '-c', 'core.hooksPath=NUL', '-c', 'commit.gpgsign=false', ...args,
  ], { cwd, env, windowsHide: true, encoding: 'utf8' });
  git('init', '-q');
  writeFileSync(join(cwd, 'tracked.txt'), 'old\n');
  git('add', 'tracked.txt');
  git('-c', 'user.email=test@example.invalid', '-c', 'user.name=Auriga', 'commit', '-qm', 'baseline');
  return git;
}

export async function withDrivers(run, onRequest) {
  const root = realpathSync.native(process.cwd());
  const agents = join(root, '.agents');
  const target = testRoot();
  mkdirSync(agents, { recursive: true });
  assert.equal(realpathSync.native(agents), agents);
  const existing = new Set(readdirSync(agents));
  const temp = mkdtempSync(join(target, 'auriga-it-'));
  const tempPattern = /^auriga-it-[a-zA-Z0-9]{6}$/;
  const codexPattern = /^cx-[a-zA-Z0-9]{6}$/;
  const stops = new Set();
  const cleanup = [];
  try {
    checkDirectory(temp, target, tempPattern);
    cleanup.push(() => {
      checkDirectory(temp, target, tempPattern);
      rmSync(temp, { recursive: true, maxRetries: 5 });
    });
    const binary = join(temp, 'auriga-node.exe');
    copyFileSync(source, binary);
    const codexFixture = await localCodex();
    const workspace = codexFixture.cwd;
    const cx = dirname(workspace);
    checkDirectory(cx, agents, codexPattern);
    assert.ok(!existing.has(basename(cx)));
    assert.equal(codexFixture.env.CODEX_HOME, join(cx, 'home'));
    assert.equal(workspace, join(cx, 'ws'));
    cleanup.push(async () => {
      checkDirectory(cx, agents, codexPattern);
      await codexFixture.close();
    });

    const piFixture = await createPiFixture({ base: temp, onRequest });
    checkDirectory(piFixture.dir, temp, /^pi-roundtrip-[a-zA-Z0-9]{6}$/);
    cleanup.push(() => {
      checkDirectory(piFixture.dir, temp, /^pi-roundtrip-[a-zA-Z0-9]{6}$/);
      piFixture.close();
    });
    const env = {
      ...codexFixture.env,
      PI_OFFLINE: '1',
      PI_CODING_AGENT_DIR: piFixture.agent,
      PI_CODING_AGENT_SESSION_DIR: '',
      PI_MANAGED_INSTALL_ROOT: piFixture.root,
      AURIGA_PI_TEST_CWD: workspace,
    };
    for (const name of Object.keys(env)) {
      if (/^GIT_/i.test(name)) delete env[name];
    }
    const git = prepareWorkspace(workspace, env);
    await run({ binary, env, workspace, temp, piFixture, stops, git });
  } finally {
    for (const close of [...stops, ...cleanup.reverse()]) {
      try {
        await close();
      } catch (error) {
        console.error('Fixture cleanup failed', error);
        process.exitCode = 1;
      }
    }
  }
}
